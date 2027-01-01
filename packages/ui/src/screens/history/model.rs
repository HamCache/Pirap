use std::sync::Arc;

use crate::shared::Leak;
use pirap_application::ports::MenuCounts;
use pirap_application::session::HistoryWaiting;
use pirap_domain::history::ActorFilter;
use pirap_domain::{
    Actor, BranchKey, HistoryLimits, HistoryMenu, LoggedEntry, RedactedText, Timestamp,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Period {
    #[default]
    Today,
    LastWeek,
    Everything,
}

pub type WhoFilter = Option<ActorFilter>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HistoryTrouble {
    DiskFull(HistoryWaiting),
    Unreadable,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Usage {
    pub bytes: u64,
    pub limits: HistoryLimits,
}

#[derive(Debug, Clone)]
pub struct HistoryModel {
    pub menu: HistoryMenu,
    pub period: Period,
    pub who: WhoFilter,
    pub branch: Option<BranchKey>,
    pub current_branch: BranchKey,
    pub branches: Vec<BranchKey>,
    pub counts: MenuCounts,
    pub entries: Vec<Arc<LoggedEntry<RedactedText>>>,
    pub has_more: bool,
    pub is_loading: bool,
    pub is_empty_everywhere: bool,
    pub trouble: Option<HistoryTrouble>,
    pub leak: Option<Leak>,
    pub usage: Option<Usage>,
    pub now: Timestamp,
}

impl HistoryModel {
    pub fn has_filters(&self) -> bool {
        self.period != Period::Everything || self.who.is_some() || self.branch.is_some()
    }

    pub fn who_label(actor: &Actor) -> pirap_text::Msg {
        match actor {
            Actor::User => pirap_text::Msg::HistoryYou,
            Actor::Mcp { client } => pirap_text::Msg::HistoryMcp {
                client: client.to_string(),
            },
            Actor::Git => pirap_text::Msg::HistoryGit,
            Actor::Pirap => pirap_text::Msg::HistoryPirap,
            Actor::Unknown => pirap_text::Msg::HistoryUnknownActor,
        }
    }
}

impl Default for HistoryModel {
    fn default() -> Self {
        Self {
            menu: HistoryMenu::Workspace,
            period: Period::default(),
            who: None,
            branch: None,
            current_branch: BranchKey::NoGit,
            branches: Vec::new(),
            counts: MenuCounts::default(),
            entries: Vec::new(),
            has_more: false,
            is_loading: true,
            is_empty_everywhere: false,
            trouble: None,
            leak: None,
            usage: None,
            now: Timestamp::from_millis(0),
        }
    }
}
