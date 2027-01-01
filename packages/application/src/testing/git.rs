use std::collections::BTreeSet;
use std::num::NonZeroUsize;
use std::sync::Mutex;

use pirap_domain::{BranchInfo, BranchKey, CommitInfo, DocPath, Head};

use super::lock;
use crate::ports::{CommitPage, GitError, GitReader};

pub struct MemoryGit {
    inner: Mutex<Inner>,
}

struct Inner {
    head: Head,
    branches: Vec<BranchInfo>,
    commits: Vec<CommitInfo>,
    on_other_branches: BTreeSet<DocPath>,
    in_the_last_commit: BTreeSet<DocPath>,
    has_broken_branches: bool,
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
                on_other_branches: BTreeSet::new(),
                in_the_last_commit: BTreeSet::new(),
                has_broken_branches: false,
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

    pub fn last_commit(&self) -> Option<CommitInfo> {
        let inner = lock(&self.inner);
        let id = inner.head.commit.as_ref()?;
        let mut commits = inner.commits.iter();
        commits.find(|commit| commit.id == *id).cloned()
    }

    pub fn add_commit(&self, commit: CommitInfo) {
        let mut inner = lock(&self.inner);
        inner.head.commit = Some(commit.id.clone());
        if let BranchKey::Detached(id) = &mut inner.head.branch {
            *id = commit.id.clone();
        }
        inner.commits.insert(0, commit);
    }

    pub fn put_on_another_branch(&self, document: DocPath) {
        lock(&self.inner).on_other_branches.insert(document);
    }

    pub fn put_in_the_last_commit(&self, document: DocPath) {
        lock(&self.inner).in_the_last_commit.insert(document);
    }

    pub fn delete_from_other_branches(&self, document: &DocPath) {
        lock(&self.inner).on_other_branches.remove(document);
    }

    pub fn break_the_branches(&self) {
        lock(&self.inner).has_broken_branches = true;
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

    fn is_on_another_branch(&self, document: &DocPath) -> Result<bool, GitError> {
        let inner = lock(&self.inner);
        if inner.has_broken_branches {
            return Err(GitError::Unreadable("a broken branch".to_owned()));
        }
        Ok(inner.on_other_branches.contains(document))
    }

    fn in_the_last_commit(&self, documents: &[DocPath]) -> Result<BTreeSet<DocPath>, GitError> {
        let inner = lock(&self.inner);
        let committed = documents.iter();
        let committed = committed.filter(|path| inner.in_the_last_commit.contains(path));
        Ok(committed.cloned().collect())
    }

    fn has_uncommitted_ignore_line(&self) -> Result<bool, GitError> {
        Ok(lock(&self.inner).has_uncommitted_ignore_line)
    }
}
