use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};

use super::documents::{Content, KnownDocuments};

pub(super) type SharedDocuments = Arc<Mutex<KnownDocuments>>;

#[derive(Default)]
pub struct OwnWrites {
    followers: Mutex<Vec<Weak<Mutex<KnownDocuments>>>>,
}

impl OwnWrites {
    pub fn record<T, E>(
        &self,
        file: &str,
        content: Option<&[u8]>,
        write: impl FnOnce() -> Result<T, E>,
    ) -> Result<T, E> {
        let mut followers = lock(&self.followers);
        followers.retain(|follower| follower.strong_count() > 0);
        let live: Vec<SharedDocuments> = followers.iter().filter_map(Weak::upgrade).collect();
        let mut known: Vec<_> = live.iter().map(|documents| lock(documents)).collect();
        let written = write()?;
        let content = content.map(Content::of);
        for documents in &mut known {
            documents.expect(file, content);
        }
        Ok(written)
    }

    pub(super) fn follow<E>(
        &self,
        documents: SharedDocuments,
        read_first_state: impl FnOnce() -> Result<(), E>,
    ) -> Result<(), E> {
        let mut followers = lock(&self.followers);
        read_first_state()?;
        followers.push(Arc::downgrade(&documents));
        Ok(())
    }
}

pub(super) fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}
