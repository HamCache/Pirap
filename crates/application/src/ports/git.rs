use std::num::NonZeroUsize;

use pirap_domain::{BranchInfo, CommitInfo, DocPath, Head};

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum GitError {
    #[error("the git repository cannot be read: {0}")]
    Unreadable(String),
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CommitPage {
    pub commits: Vec<CommitInfo>,
    pub has_more: bool,
}

pub trait GitReader: Send + Sync {
    fn head(&self) -> Result<Head, GitError>;

    fn branches(&self) -> Result<Vec<BranchInfo>, GitError>;

    fn commits(&self, skip: usize, limit: NonZeroUsize) -> Result<CommitPage, GitError>;

    fn is_on_another_branch(&self, document: &DocPath) -> Result<bool, GitError>;

    fn has_uncommitted_ignore_line(&self) -> Result<bool, GitError>;
}
