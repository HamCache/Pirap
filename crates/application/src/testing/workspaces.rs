use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use pirap_domain::WorkspaceRoot;

use super::{ManualWatcher, MemoryChanges, MemoryDocuments, MemoryGit, MemoryHistory, lock};
use crate::ports::{FoundFile, GitReader, Inspection, OpenWorkspace, StoreError, Workspaces};

#[derive(Clone)]
pub struct MemoryWorkspace {
    pub documents: Arc<MemoryDocuments>,
    pub history: Arc<MemoryHistory>,
    pub git: Arc<MemoryGit>,
    pub changes: Arc<MemoryChanges>,
    pub watcher: Arc<ManualWatcher>,
    pub is_pirap_workspace: bool,
    pub found: Vec<FoundFile>,
}

impl MemoryWorkspace {
    pub fn new(documents: MemoryDocuments, git: MemoryGit) -> Self {
        let git = Arc::new(git);
        Self {
            documents: Arc::new(documents),
            history: Arc::default(),
            changes: Arc::new(MemoryChanges::of(git.clone())),
            git,
            watcher: Arc::default(),
            is_pirap_workspace: true,
            found: Vec::new(),
        }
    }
}

#[derive(Default)]
pub struct MemoryWorkspaces {
    folders: Mutex<BTreeMap<WorkspaceRoot, MemoryWorkspace>>,
}

impl MemoryWorkspaces {
    pub fn add(&self, root: WorkspaceRoot, workspace: MemoryWorkspace) {
        lock(&self.folders).insert(root, workspace);
    }

    pub fn remove(&self, root: &WorkspaceRoot) {
        lock(&self.folders).remove(root);
    }

    fn find(&self, root: &WorkspaceRoot) -> Result<MemoryWorkspace, StoreError> {
        lock(&self.folders)
            .get(root)
            .cloned()
            .ok_or_else(|| StoreError::NotFound(root.as_path().to_owned()))
    }
}

impl Workspaces for MemoryWorkspaces {
    fn folder_without_links(&self, root: &WorkspaceRoot) -> PathBuf {
        root.as_path().to_owned()
    }

    fn inspect(&self, root: &WorkspaceRoot) -> Result<Inspection, StoreError> {
        let workspace = self.find(root)?;
        let head = workspace
            .git
            .head()
            .map_err(|_| StoreError::NotFound(root.as_path().to_owned()))?;
        Ok(Inspection {
            root: root.clone(),
            is_pirap_workspace: workspace.is_pirap_workspace,
            branch: head.branch,
            found: workspace.found,
        })
    }

    fn open(&self, root: &WorkspaceRoot) -> Result<OpenWorkspace, StoreError> {
        let workspace = self.find(root)?;
        Ok(OpenWorkspace {
            root: root.clone(),
            documents: workspace.documents,
            history: workspace.history,
            git: workspace.git,
            changes: workspace.changes,
            watcher: workspace.watcher,
        })
    }
}
