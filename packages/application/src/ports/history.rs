use std::num::{NonZeroU32, NonZeroUsize};
use std::path::PathBuf;

use pirap_domain::{
    EntryId, EventStamp, HistoryEntry, HistoryFilter, HistoryLimits, HistoryMenu, LoggedEvent,
    Redactor, StoredBodies, StoredEntry, Timestamp,
};
use serde_json::Value;

use super::documents::NotPrivate;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum HistoryError {
    #[error("{file} would hold private values, but {reason}")]
    NotPrivate { file: String, reason: NotPrivate },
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
    WaitingForSpace {
        entries: usize,
        since: Timestamp,
        dropped: u64,
    },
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

#[derive(Debug, Clone)]
pub struct TextSearch {
    lowercase: String,
    redactor: Redactor,
}

impl TextSearch {
    pub fn new(text: &str, redactor: Redactor) -> Self {
        Self {
            lowercase: lowercase(text),
            redactor,
        }
    }

    pub fn matches(&self, entry: &StoredEntry) -> bool {
        self.lowercase.is_empty() || self.may_show_in(entry) && self.is_shown(entry, &self.redactor)
    }

    fn may_show_in(&self, entry: &StoredEntry) -> bool {
        self.lowercase.contains('*') || self.is_shown(entry, &Redactor::default())
    }

    fn is_shown(&self, entry: &StoredEntry, redactor: &Redactor) -> bool {
        match entry.clone().redact(redactor).event {
            LoggedEvent::Known(event) => {
                serde_json::to_value(event).is_ok_and(|fields| self.is_in_fields(&fields))
            }
            LoggedEvent::Unknown { name } => self.is_in(name.as_str()),
        }
    }

    fn is_in_fields(&self, fields: &Value) -> bool {
        match fields {
            Value::String(text) => self.is_in(text),
            Value::Array(items) => items.iter().any(|item| self.is_in_fields(item)),
            Value::Object(fields) => fields
                .iter()
                .any(|(key, value)| key != "type" && self.is_in_fields(value)),
            Value::Null | Value::Bool(_) | Value::Number(_) => false,
        }
    }

    fn is_in(&self, text: &str) -> bool {
        lowercase(text).contains(&self.lowercase)
    }
}

fn lowercase(text: &str) -> String {
    text.chars()
        .flat_map(char::to_lowercase)
        .map(|letter| if letter == 'ς' { 'σ' } else { letter })
        .collect()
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

    pub fn total(&self) -> usize {
        HistoryMenu::ALL.iter().map(|menu| self.of(*menu)).sum()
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PruneRule {
    KeepWithin(HistoryLimits),
    OlderThan { days: NonZeroU32 },
    Everything,
}

impl PruneRule {
    pub fn oldest_kept(self, now: Timestamp) -> Option<Timestamp> {
        match self {
            Self::KeepWithin(limits) => Some(limits.oldest_kept(now)),
            Self::OlderThan { days } => Some(now.days_before(days.get())),
            Self::Everything => None,
        }
    }

    pub fn max_bytes(self) -> u64 {
        match self {
            Self::KeepWithin(limits) => limits.max_bytes(),
            Self::OlderThan { .. } | Self::Everything => u64::MAX,
        }
    }
}

pub trait HistoryStore: Send + Sync {
    fn append(&self, entry: HistoryEntry) -> Result<Appended, HistoryError>;

    fn write_waiting(&self) -> Result<Appended, HistoryError>;

    fn bodies(&self, of: HistoryCursor) -> Result<Option<StoredBodies>, HistoryError>;

    fn query(&self, query: &HistoryQuery) -> Result<HistoryPage, HistoryError>;

    fn counts(&self, filter: &HistoryFilter) -> Result<MenuCounts, HistoryError>;

    fn search(
        &self,
        query: &HistoryQuery,
        search: &TextSearch,
    ) -> Result<HistoryPage, HistoryError>;

    fn search_counts(
        &self,
        filter: &HistoryFilter,
        search: &TextSearch,
    ) -> Result<MenuCounts, HistoryError>;

    fn size_in_bytes(&self) -> Result<u64, HistoryError>;

    fn preview_prune(&self, rule: PruneRule, now: Timestamp) -> Result<PruneReport, HistoryError>;

    fn prune(&self, rule: PruneRule, record_as: EventStamp) -> Result<PruneReport, HistoryError>;
}

#[cfg(test)]
mod tests {
    use super::*;
    use pirap_domain::SecretValue;

    fn entry(event: &str) -> StoredEntry {
        let id = EntryId::new(1);
        let line = format!(
            r#"{{"id":"{id}","at":5,"actor":{{"kind":"user"}},"branch":"none","menu":"workspace","event":{event}}}"#
        );
        serde_json::from_str(&line).unwrap()
    }

    #[test]
    fn a_search_sees_what_the_reader_sees() {
        let changed = entry(
            r#"{"type":"variable_changed","document":"environments/dev.yaml","name":"api_token","from":"Old hunter2","to":null}"#,
        );
        let secret = SecretValue::new("hunter2");
        let finds = |text: &str| TextSearch::new(text, Redactor::new([&secret])).matches(&changed);
        for text in ["", "old", "API_TOKEN", "dev.yaml", "***"] {
            assert!(finds(text), "{text}");
        }
        for text in ["hunter2", "hunt", "variable_changed", "staging"] {
            assert!(!finds(text), "{text}");
        }
        let greek = entry(
            r#"{"type":"variable_changed","document":"environments/dev.yaml","name":"a","from":"ΟΔΟΣhunter2","to":null}"#,
        );
        for text in ["οδός", "οδοσ", "οδος***"] {
            let search = TextSearch::new(&text.replace('ό', "ο"), Redactor::new([&secret]));
            assert!(search.matches(&greek), "{text}");
        }
        let unknown = entry(r#"{"type":"rocket_launched","payload":"moon"}"#);
        let search = |text: &str| TextSearch::new(text, Redactor::default()).matches(&unknown);
        assert!(search("rocket"));
        assert!(!search("moon"));
    }
}
