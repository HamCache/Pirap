use gpui_kit::SharedString;
use pirap_domain::BranchKey;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Loss {
    DiskFull,
    NotWritten,
    NoName {
        environment: SharedString,
    },
    UnreadText {
        name: SharedString,
    },
    UnusedName(SharedString),
    UnsavedValue(SharedString),
    RunningCommit,
    CommitMessage {
        workspace: SharedString,
        branch: BranchKey,
        messages: usize,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Leaving {
    pub workspace: Option<SharedString>,
    pub loses: Loss,
}
