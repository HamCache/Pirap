use std::sync::Mutex;
use std::sync::atomic::{AtomicI64, AtomicU64, Ordering};

use pirap_domain::{EntryId, SecretValue, Timestamp, WorkspaceRoot};

use super::lock;
use crate::ports::{
    BrowserError, BrowserOpener, Clock, EditorError, EditorOpener, IdSource, SecretClipboard,
};

pub struct ManualClock(AtomicI64);

impl ManualClock {
    pub fn at(now: Timestamp) -> Self {
        Self(AtomicI64::new(now.as_millis()))
    }

    pub fn advance_millis(&self, millis: i64) {
        self.0.fetch_add(millis, Ordering::SeqCst);
    }
}

impl Clock for ManualClock {
    fn now(&self) -> Timestamp {
        Timestamp::from_millis(self.0.load(Ordering::SeqCst))
    }
}

#[derive(Default)]
pub struct CountingIds(AtomicU64);

impl IdSource for CountingIds {
    fn next_id(&self, _now: Timestamp) -> EntryId {
        EntryId::new(u128::from(self.0.fetch_add(1, Ordering::SeqCst)) + 1)
    }
}

#[derive(Default)]
pub struct RecordingEditor {
    opened: Mutex<Vec<WorkspaceRoot>>,
    failure: Option<EditorError>,
}

impl RecordingEditor {
    pub fn that_fails(error: EditorError) -> Self {
        Self {
            opened: Mutex::default(),
            failure: Some(error),
        }
    }

    pub fn opened(&self) -> Vec<WorkspaceRoot> {
        lock(&self.opened).clone()
    }
}

impl EditorOpener for RecordingEditor {
    fn open_folder(&self, root: &WorkspaceRoot) -> Result<(), EditorError> {
        match &self.failure {
            Some(error) => Err(error.clone()),
            None => {
                lock(&self.opened).push(root.clone());
                Ok(())
            }
        }
    }
}

#[derive(Default)]
pub struct RecordingBrowser {
    opened: Mutex<Vec<String>>,
    failure: Mutex<Option<BrowserError>>,
}

impl RecordingBrowser {
    pub fn that_fails(error: BrowserError) -> Self {
        Self {
            opened: Mutex::default(),
            failure: Mutex::new(Some(error)),
        }
    }

    pub fn refuse(&self, error: Option<BrowserError>) {
        *lock(&self.failure) = error;
    }

    pub fn opened(&self) -> Vec<String> {
        lock(&self.opened).clone()
    }
}

impl BrowserOpener for RecordingBrowser {
    fn open_page(&self, address: &str) -> Result<(), BrowserError> {
        lock(&self.opened).push(address.to_owned());
        lock(&self.failure).clone().map_or(Ok(()), Err)
    }
}

#[derive(Default)]
pub struct RecordingClipboard(Mutex<Vec<SecretValue>>);

impl RecordingClipboard {
    pub fn copied(&self) -> Vec<SecretValue> {
        lock(&self.0).clone()
    }
}

impl SecretClipboard for RecordingClipboard {
    fn put(&self, secret: &SecretValue) -> bool {
        lock(&self.0).push(secret.clone());
        true
    }
}
