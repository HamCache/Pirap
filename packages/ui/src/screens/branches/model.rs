use std::sync::Arc;

use gpui_kit::SharedString;
use pirap_domain::graph::GraphRow;
use pirap_domain::{BranchKey, BranchName, CommitId, CommitInfo, Timestamp, WorkspaceRoot};

use crate::screens::git::model::{GitProblem, GitWork, SwitchTrouble};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BranchRow {
    pub name: BranchName,
    pub tip: CommitId,
    pub tip_at: Option<Timestamp>,
    pub drafts: usize,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub enum GitView {
    #[default]
    Loading,
    NoRepository,
    Unreadable(SharedString),
    Ready {
        branches: Vec<BranchRow>,
        commits: Vec<Arc<CommitInfo>>,
        graph: Vec<Arc<GraphRow>>,
        has_more: bool,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub struct BranchModel {
    pub current: BranchKey,
    pub view: GitView,
    pub must_commit_ignore_line: bool,
    pub not_committed: usize,
    pub root: Option<WorkspaceRoot>,
    pub work: Option<GitWork>,
    pub init_trouble: Option<GitProblem>,
    pub switch_trouble: Option<SwitchTrouble>,
}

impl Default for BranchModel {
    fn default() -> Self {
        Self {
            current: BranchKey::NoGit,
            view: GitView::Loading,
            must_commit_ignore_line: false,
            not_committed: 0,
            root: None,
            work: None,
            init_trouble: None,
            switch_trouble: None,
        }
    }
}

pub fn head_of(current: &BranchKey, branches: &[BranchRow]) -> Option<CommitId> {
    match current {
        BranchKey::Named(name) => tip_of(name, branches),
        BranchKey::Detached(commit) => Some(commit.clone()),
        BranchKey::NoGit => None,
    }
}

pub fn tip_of(name: &BranchName, branches: &[BranchRow]) -> Option<CommitId> {
    let found = branches.iter().find(|row| row.name == *name);
    found.map(|row| row.tip.clone())
}
