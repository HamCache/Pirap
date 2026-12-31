use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use pirap_application::ports::{
    DocumentStore, GitReader, Inspection, OpenWorkspace, StoreError, Workspaces,
};
use pirap_domain::WorkspaceRoot;

use crate::disk::{Disk, RealDisk};
use crate::documents::FileDocuments;
use crate::export_folder;
use crate::folder::{WorkspaceFolder, without_links};
use crate::format::Formats;
use crate::found::found_in;
use crate::git::{GitProgram, OwnIndex, RepositoryChanges, RepositoryReader, kind_of_failure};
use crate::history::FileHistory;
use crate::ignore_rules::RepositoryRules;
use crate::watch::{OwnWrites, WorkspaceWatcher};

#[derive(Debug, Clone)]
pub struct FileOptions {
    pub disk: Arc<dyn Disk>,
    pub formats: Formats,
    pub history_segment_bytes: u64,
    pub git: Arc<GitProgram>,
}

impl Default for FileOptions {
    fn default() -> Self {
        Self {
            disk: Arc::new(RealDisk),
            formats: Formats::default(),
            history_segment_bytes: FileHistory::SEGMENT_BYTES,
            git: Arc::default(),
        }
    }
}

pub struct WorkspaceFiles {
    pub documents: FileDocuments,
    pub history: FileHistory,
    pub git: RepositoryReader,
    pub changes: RepositoryChanges,
    pub watcher: WorkspaceWatcher,
}

impl WorkspaceFiles {
    pub fn open(root: &WorkspaceRoot, options: FileOptions) -> Result<Self, StoreError> {
        let own_writes = Arc::new(OwnWrites::default());
        let own_index = Arc::new(OwnIndex::default());
        let folder = WorkspaceFolder::at(root, options.disk, own_writes.clone())?;
        match folder.protect() {
            Err(StoreError::DiskFull | StoreError::Permission(_)) => {}
            protected => {
                protected?;
                let _ = folder.protect_repository();
                let _ = folder.remove_leftovers();
                export_folder::remove_leftovers(folder.root());
            }
        }
        let top = folder.root().to_owned();
        Ok(Self {
            git: RepositoryReader::new(root, move || ignore_lines(&top)),
            changes: RepositoryChanges::new(
                root,
                options.git,
                options.formats.clone(),
                Arc::clone(&own_index),
            ),
            watcher: WorkspaceWatcher::new(root, own_writes).that_knows(own_index),
            documents: FileDocuments::new(folder.clone(), options.formats),
            history: FileHistory::new(folder, options.history_segment_bytes),
        })
    }
}

fn ignore_lines(root: &Path) -> BTreeSet<String> {
    RepositoryRules::for_workspace(root).map_or_else(BTreeSet::new, |rules| {
        rules
            .lines
            .iter()
            .map(|line| String::from_utf8_lossy(line).into_owned())
            .collect()
    })
}

#[derive(Debug, Clone, Default)]
pub struct FolderWorkspaces {
    options: FileOptions,
}

impl FolderWorkspaces {
    pub fn new(options: FileOptions) -> Self {
        Self { options }
    }
}

impl Workspaces for FolderWorkspaces {
    fn folder_without_links(&self, root: &WorkspaceRoot) -> PathBuf {
        without_links(root.as_path())
    }

    fn inspect(&self, root: &WorkspaceRoot) -> Result<Inspection, StoreError> {
        let folder = WorkspaceFolder::at(root, self.options.disk.clone(), Arc::default())?;
        let head = RepositoryReader::new(root, BTreeSet::new)
            .head()
            .map_err(|error| StoreError::Io {
                path: root.as_path().join(".git"),
                kind: kind_of_failure(&error),
            })?;
        let found = found_in(folder.root())?;
        let listing = FileDocuments::new(folder, self.options.formats.clone()).list()?;
        Ok(Inspection {
            root: root.clone(),
            is_pirap_workspace: !listing.documents.is_empty(),
            branch: head.branch,
            found,
        })
    }

    fn open(&self, root: &WorkspaceRoot) -> Result<OpenWorkspace, StoreError> {
        let files = WorkspaceFiles::open(root, self.options.clone())?;
        Ok(OpenWorkspace {
            root: root.clone(),
            documents: Arc::new(files.documents),
            history: Arc::new(files.history),
            git: Arc::new(files.git),
            changes: Arc::new(files.changes),
            watcher: Arc::new(files.watcher),
        })
    }
}
