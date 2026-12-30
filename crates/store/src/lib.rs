#![forbid(unsafe_code)]

mod app;
mod disk;
mod documents;
mod drafts;
mod folder;
mod format;
mod found;
mod history;
mod ignore_rules;
mod lock;
mod replace;
mod sidecar;
mod state;
mod workspaces;
mod yaml;

pub mod git;
pub mod watch;

pub use app::AppFolder;
pub use disk::{Disk, RealDisk};
pub use documents::FileDocuments;
pub use format::{Formats, Upgrade};
pub use history::FileHistory;
pub use workspaces::{FileOptions, FolderWorkspaces, WorkspaceFiles};
