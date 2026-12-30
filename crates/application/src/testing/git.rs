use std::num::NonZeroUsize;
use std::sync::Mutex;

use pirap_domain::{BranchInfo, BranchKey, CommitInfo, Head};

use super::lock;
use crate::ports::{CommitPage, GitError, GitReader};

pub struct MemoryGit {
    inner: Mutex<Inner>,
}

struct Inner {
    head: Head,
    branches: Vec<BranchInfo>,
    commits: Vec<CommitInfo>,
    has_uncommitted_ignore_line: bool,
}

impl MemoryGit {
    pub fn without_repository() -> Self {
        Self::at(Head {
            branch: BranchKey::NoGit,
            commit: None,
        })
    }

    pub fn at(head: Head) -> Self {
        Self {
            inner: Mutex::new(Inner {
                head,
                branches: Vec::new(),
                commits: Vec::new(),
                has_uncommitted_ignore_line: false,
            }),
        }
    }

    pub fn switch_to(&self, head: Head) {
        lock(&self.inner).head = head;
    }

    pub fn set_history(&self, branches: Vec<BranchInfo>, commits: Vec<CommitInfo>) {
        let mut inner = lock(&self.inner);
        inner.branches = branches;
        inner.commits = commits;
    }

    pub fn set_uncommitted_ignore_line(&self, is_uncommitted: bool) {
        lock(&self.inner).has_uncommitted_ignore_line = is_uncommitted;
    }
}

impl GitReader for MemoryGit {
    fn head(&self) -> Result<Head, GitError> {
        Ok(lock(&self.inner).head.clone())
    }

    fn branches(&self) -> Result<Vec<BranchInfo>, GitError> {
        Ok(lock(&self.inner).branches.clone())
    }

    fn commits(&self, skip: usize, limit: NonZeroUsize) -> Result<CommitPage, GitError> {
        let inner = lock(&self.inner);
        let mut rest = inner.commits.iter().skip(skip);
        let commits = rest.by_ref().take(limit.get()).cloned().collect();
        Ok(CommitPage {
            commits,
            has_more: rest.next().is_some(),
        })
    }

    fn has_uncommitted_ignore_line(&self) -> Result<bool, GitError> {
        Ok(lock(&self.inner).has_uncommitted_ignore_line)
    }
}
