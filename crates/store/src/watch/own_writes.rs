use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};

use pirap_domain::ContentHash;

use super::documents::KnownDocuments;

pub(super) type SharedDocuments = Arc<Mutex<KnownDocuments>>;

#[derive(Default)]
pub struct OwnWrites {
    followers: Mutex<Vec<Weak<Mutex<KnownDocuments>>>>,
}

impl OwnWrites {
    /// Runs `write`, which puts `content` in `file` or deletes it when `content` is `None`, so that
    /// no watch reports it. `file` is relative to `pirap/`, as `DocPath::as_str` and `secret_file` are.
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
        let hash = content.map(ContentHash::of);
        for documents in &mut known {
            documents.expect(file, hash);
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
