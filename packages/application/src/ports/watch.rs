use std::path::PathBuf;
use std::sync::Arc;

use pirap_domain::{DocPath, Head};

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum WatchError {
    #[error("{0} cannot be watched")]
    Unwatchable(PathBuf),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WatchEvent {
    DocumentsChanged(Vec<DocPath>),
    HeadMoved(Head),
    RefsChanged,
    WorktreeChanged,
    IgnoreRulesChanged,
    SourceFileChanged(PathBuf),
    EventsWereLost,
}

pub type WatchSink = Arc<dyn Fn(WatchEvent) + Send + Sync>;

pub trait Watcher: Send + Sync {
    fn start(&self, sink: WatchSink) -> Result<Box<dyn WatchHandle>, WatchError>;
}

#[must_use]
pub trait WatchHandle: Send + Sync {
    fn watch_source_files(&self, files: &[PathBuf]) -> Result<(), WatchError>;
}
