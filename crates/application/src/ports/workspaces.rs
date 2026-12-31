use std::path::PathBuf;
use std::sync::Arc;

use pirap_domain::{BranchKey, ImportKind, WorkspaceRoot};

use super::{DocumentStore, GitChanges, GitReader, HistoryStore, StoreError, Watcher};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FoundFile {
    OpenApi(PathBuf),
    Variables { kind: ImportKind, path: PathBuf },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Inspection {
    pub root: WorkspaceRoot,
    pub is_pirap_workspace: bool,
    pub branch: BranchKey,
    pub found: Vec<FoundFile>,
}

#[derive(Clone)]
pub struct OpenWorkspace {
    pub root: WorkspaceRoot,
    pub documents: Arc<dyn DocumentStore>,
    pub history: Arc<dyn HistoryStore>,
    pub git: Arc<dyn GitReader>,
    pub changes: Arc<dyn GitChanges>,
    pub watcher: Arc<dyn Watcher>,
}

pub trait Workspaces: Send + Sync {
    fn inspect(&self, root: &WorkspaceRoot) -> Result<Inspection, StoreError>;

    fn open(&self, root: &WorkspaceRoot) -> Result<OpenWorkspace, StoreError>;

    fn folder_without_links(&self, root: &WorkspaceRoot) -> PathBuf;
}
