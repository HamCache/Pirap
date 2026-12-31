use pirap_domain::{EntryId, SecretValue, Timestamp, WorkspaceRoot};

pub trait Clock: Send + Sync {
    fn now(&self) -> Timestamp;
}

pub trait IdSource: Send + Sync {
    fn next_id(&self, now: Timestamp) -> EntryId;
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum EditorError {
    #[error("the editor is not installed")]
    NotInstalled,
    #[error("the editor did not start: {0}")]
    DidNotStart(std::io::ErrorKind),
}

pub trait SecretClipboard: Send + Sync {
    fn put(&self, secret: &SecretValue) -> bool;
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("the browser did not open: {0}")]
pub struct BrowserError(pub std::io::ErrorKind);

pub trait BrowserOpener: Send + Sync {
    fn open_page(&self, address: &str) -> Result<(), BrowserError>;
}

pub trait EditorOpener: Send + Sync {
    fn open_folder(&self, root: &WorkspaceRoot) -> Result<(), EditorError>;
}
