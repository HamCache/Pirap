use std::sync::Arc;

use gpui_kit::SharedString;
use pirap_domain::graph::GraphRow;
use pirap_domain::{BranchKey, BranchName, CommitId, CommitInfo, Timestamp};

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
    pub drafts_here: usize,
    pub view: GitView,
    pub must_commit_ignore_line: bool,
}

impl Default for BranchModel {
    fn default() -> Self {
        Self {
            current: BranchKey::NoGit,
            drafts_here: 0,
            view: GitView::Loading,
            must_commit_ignore_line: false,
        }
    }
}
