use std::num::NonZeroUsize;
use std::path::PathBuf;

use pirap_domain::{
    EntryId, EventStamp, HistoryEntry, HistoryFilter, HistoryLimits, HistoryMenu, StoredEntry,
    Timestamp,
};

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum HistoryError {
    #[error("no permission for {0}")]
    Permission(PathBuf),
    #[error("{path}: {kind}")]
    Io {
        path: PathBuf,
        kind: std::io::ErrorKind,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[must_use]
pub enum Appended {
    Written,
    WaitingForSpace { entries: usize, since: Timestamp },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct HistoryCursor {
    pub at: Timestamp,
    pub id: EntryId,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HistoryQuery {
    pub menu: HistoryMenu,
    pub filter: HistoryFilter,
    pub older_than: Option<HistoryCursor>,
    pub limit: NonZeroUsize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HistoryPage {
    pub newest_first: Vec<StoredEntry>,
    pub next: Option<HistoryCursor>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct MenuCounts {
    pub request: usize,
    pub flows: usize,
    pub nfts: usize,
    pub load_test: usize,
    pub workspace: usize,
}

impl MenuCounts {
    pub fn of(&self, menu: HistoryMenu) -> usize {
        match menu {
            HistoryMenu::Request => self.request,
            HistoryMenu::Flows => self.flows,
            HistoryMenu::Nfts => self.nfts,
            HistoryMenu::LoadTest => self.load_test,
            HistoryMenu::Workspace => self.workspace,
        }
    }

    pub fn add_one(&mut self, menu: HistoryMenu) {
        *match menu {
            HistoryMenu::Request => &mut self.request,
            HistoryMenu::Flows => &mut self.flows,
            HistoryMenu::Nfts => &mut self.nfts,
            HistoryMenu::LoadTest => &mut self.load_test,
            HistoryMenu::Workspace => &mut self.workspace,
        } += 1;
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PruneReport {
    pub removed: u64,
    pub remaining: u64,
    pub freed_bytes: u64,
}

pub trait HistoryStore: Send + Sync {
    fn append(&self, entry: HistoryEntry) -> Result<Appended, HistoryError>;

    fn write_waiting(&self) -> Result<Appended, HistoryError>;

    fn query(&self, query: &HistoryQuery) -> Result<HistoryPage, HistoryError>;

    fn counts(&self, filter: &HistoryFilter) -> Result<MenuCounts, HistoryError>;

    fn size_in_bytes(&self) -> Result<u64, HistoryError>;

    fn prune(
        &self,
        limits: HistoryLimits,
        record_as: EventStamp,
    ) -> Result<PruneReport, HistoryError>;
}
