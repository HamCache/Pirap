mod app;
mod documents;
mod git;
mod history;
mod system;
mod watch;
mod workspaces;

use std::sync::{Mutex, MutexGuard, PoisonError};

pub use app::MemoryApp;
pub use documents::MemoryDocuments;
pub use git::MemoryGit;
pub use history::MemoryHistory;
pub use system::{CountingIds, ManualClock, RecordingEditor};
pub use watch::ManualWatcher;
pub use workspaces::{MemoryWorkspace, MemoryWorkspaces};

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}
