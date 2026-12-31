use std::path::PathBuf;

use pirap_application::ports::{
    ChangesError, CommitContent, CommitSource, CommittedFile, GitChanges, GitError, NewCommit,
    StopSwitch,
};
use pirap_domain::{ChangeSide, Changes, FileDiff, IndexId, RawText, WorkspacePath, WorkspaceRoot};

use super::repository;

pub struct RepositoryChanges {
    root: PathBuf,
}

impl RepositoryChanges {
    pub fn new(root: &WorkspaceRoot) -> Self {
        Self {
            root: root.as_path().to_owned(),
        }
    }
}

fn not_built() -> GitError {
    GitError::Unreadable("changes are not built yet".to_owned())
}

impl GitChanges for RepositoryChanges {
    fn read(&self) -> Result<Option<Changes>, GitError> {
        match repository::open(&self.root)? {
            Some(_) => Err(not_built()),
            None => Ok(None),
        }
    }

    fn diff(&self, _: &WorkspacePath, _: ChangeSide) -> Result<FileDiff, GitError> {
        Err(not_built())
    }

    fn read_content(
        &self,
        _: &CommitSource,
        _: &mut dyn FnMut(CommittedFile),
    ) -> Result<CommitContent, ChangesError<RawText>> {
        Err(not_built().into())
    }

    fn stage(&self, _: &[WorkspacePath], _: &StopSwitch) -> Result<(), ChangesError<RawText>> {
        Err(not_built().into())
    }

    fn unstage(&self, _: &[WorkspacePath], _: &StopSwitch) -> Result<(), ChangesError<RawText>> {
        Err(not_built().into())
    }

    fn commit(
        &self,
        _: &str,
        _: &IndexId,
        _: &StopSwitch,
    ) -> Result<NewCommit, ChangesError<RawText>> {
        Err(not_built().into())
    }
}
