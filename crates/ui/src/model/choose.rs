use std::path::PathBuf;

use pirap_application::ports::Inspection;
use pirap_domain::{BranchKey, FormatVersion, WorkspaceRoot};

use crate::text::Msg;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Recent {
    pub root: WorkspaceRoot,
    pub branch: Option<BranchKey>,
    pub opened: Msg,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TroubleReason {
    NotFound,
    NoPermission,
    NewerFormat(FormatVersion),
    NotAFolder,
    Unreadable,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Trouble {
    pub path: PathBuf,
    pub reason: TroubleReason,
}

#[derive(Debug, Clone, Default)]
pub struct Chooser {
    pub recent: Vec<Recent>,
    pub chosen: Option<Inspection>,
    pub trouble: Option<Trouble>,
    pub is_busy: bool,
}
