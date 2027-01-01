use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

use crate::doc_path::{DocKind, DocPath};
use crate::git::{BranchKey, CommitId};
use crate::kept_body::KeptBodies;
use crate::name::{NameError, VarName};
use crate::redact::{RawText, RedactedText, Redactor};
use crate::secret::SecretSlot;
use crate::text::text_value;
use crate::time::Timestamp;
use crate::variable::ImportKind;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("an entry id is 32 lowercase hex digits")]
pub struct EntryIdError;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct EntryId(u128);

impl EntryId {
    pub const fn new(number: u128) -> Self {
        Self(number)
    }
}

impl fmt::Display for EntryId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:032x}", self.0)
    }
}

impl From<EntryId> for String {
    fn from(id: EntryId) -> Self {
        id.to_string()
    }
}

impl TryFrom<String> for EntryId {
    type Error = EntryIdError;

    fn try_from(raw: String) -> Result<Self, Self::Error> {
        raw.parse()
    }
}

impl FromStr for EntryId {
    type Err = EntryIdError;

    fn from_str(raw: &str) -> Result<Self, Self::Err> {
        let is_hex = raw.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'));
        if raw.len() != 32 || !is_hex {
            return Err(EntryIdError);
        }
        u128::from_str_radix(raw, 16)
            .map(Self)
            .map_err(|_| EntryIdError)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct ClientName(String);

text_value!(ClientName, NameError);

impl ClientName {
    pub const MAX_BYTES: usize = 200;

    pub fn parse(raw: &str) -> Result<Self, NameError> {
        if raw.trim().is_empty() {
            return Err(NameError::Empty);
        }
        if raw.len() > Self::MAX_BYTES {
            return Err(NameError::TooLong {
                limit: Self::MAX_BYTES,
            });
        }
        match raw.chars().find(|c| c.is_control()) {
            Some(character) => Err(NameError::Character(character)),
            None => Ok(Self(raw.to_owned())),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Actor {
    User,
    Mcp {
        client: ClientName,
    },
    Git,
    Pirap,
    #[serde(other)]
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(from = "String", into = "&'static str")]
pub enum HistoryMenu {
    Request,
    Flows,
    Nfts,
    LoadTest,
    Workspace,
}

impl HistoryMenu {
    pub const ALL: [Self; 5] = [
        Self::Request,
        Self::Flows,
        Self::Nfts,
        Self::LoadTest,
        Self::Workspace,
    ];

    pub const fn key(self) -> &'static str {
        match self {
            Self::Request => "request",
            Self::Flows => "flows",
            Self::Nfts => "nfts",
            Self::LoadTest => "load_test",
            Self::Workspace => "workspace",
        }
    }

    pub const fn of(kind: DocKind) -> Self {
        match kind {
            DocKind::Request | DocKind::Collection | DocKind::Folder => Self::Request,
            DocKind::Flow | DocKind::Layout => Self::Flows,
            DocKind::Nft => Self::Nfts,
            DocKind::LoadTest => Self::LoadTest,
            DocKind::Workspace | DocKind::Globals | DocKind::Environment => Self::Workspace,
        }
    }
}

impl From<HistoryMenu> for &'static str {
    fn from(menu: HistoryMenu) -> Self {
        menu.key()
    }
}

impl From<String> for HistoryMenu {
    fn from(raw: String) -> Self {
        Self::ALL
            .into_iter()
            .find(|menu| menu.key() == raw)
            .unwrap_or(Self::Workspace)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Change<T> {
    pub field: T,
    #[serde(default = "none", skip_serializing_if = "Option::is_none")]
    pub from: Option<T>,
    #[serde(default = "none", skip_serializing_if = "Option::is_none")]
    pub to: Option<T>,
}

fn none<T>() -> Option<T> {
    None
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExportFormat {
    Dotenv,
    Json,
    Postman,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SettingName {
    HistoryDays,
    HistoryMegabytes,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HeaderLine<T> {
    pub name: T,
    pub value: T,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SendResult<T> {
    Answered {
        status: u16,
        reason: T,
        headers: Vec<HeaderLine<T>>,
        body_bytes: u64,
    },
    Stopped,
    Failed {
        error: T,
    },
    NotSent {
        because: NotSentBecause<T>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "reason", rename_all = "snake_case")]
pub enum NotSentBecause<T> {
    NobodyAgreed {
        hosts: Vec<T>,
    },
    ScriptFailed {
        script: T,
        line: Option<u32>,
        error: T,
    },
    ScriptSkippedIt {
        script: T,
    },
}

impl<T> NotSentBecause<T> {
    fn map_text<U>(self, text: &mut dyn FnMut(T) -> U) -> NotSentBecause<U> {
        match self {
            Self::NobodyAgreed { hosts } => NotSentBecause::NobodyAgreed {
                hosts: hosts.into_iter().map(text).collect(),
            },
            Self::ScriptFailed {
                script,
                line,
                error,
            } => NotSentBecause::ScriptFailed {
                script: text(script),
                line,
                error: text(error),
            },
            Self::ScriptSkippedIt { script } => NotSentBecause::ScriptSkippedIt {
                script: text(script),
            },
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct TestCount {
    pub passed: u32,
    pub all: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Event<T = RedactedText> {
    RequestSent {
        document: DocPath,
        environment: Option<DocPath>,
        method: T,
        url: T,
        headers: Vec<HeaderLine<T>>,
        body_bytes: u64,
        millis: u64,
        result: SendResult<T>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tests: Option<TestCount>,
    },
    EnvironmentSwitched {
        from: Option<DocPath>,
        to: Option<DocPath>,
        differences: Vec<Change<T>>,
    },
    VariableChanged {
        document: DocPath,
        name: VarName,
        from: Option<T>,
        to: Option<T>,
    },
    SecretViewed {
        document: DocPath,
        slot: SecretSlot,
    },
    SecretCopied {
        document: DocPath,
        slot: SecretSlot,
    },
    BranchSwitched {
        from: BranchKey,
        to: BranchKey,
    },
    Imported {
        source: ImportKind,
        file: T,
        into: DocPath,
        added: u32,
        changed: u32,
    },
    Exported {
        document: DocPath,
        format: ExportFormat,
        with_secrets: bool,
    },
    Saved {
        document: DocPath,
        changes: Vec<Change<T>>,
    },
    Deleted {
        document: DocPath,
    },
    DraftDiscarded {
        document: DocPath,
    },
    SettingChanged {
        setting: SettingName,
        from: T,
        to: T,
    },
    HistoryPruned {
        removed: u64,
        remaining: u64,
        freed_bytes: u64,
    },
}

impl<T> Event<T> {
    pub fn menu(&self) -> HistoryMenu {
        match self {
            Self::EnvironmentSwitched { .. }
            | Self::BranchSwitched { .. }
            | Self::SettingChanged { .. }
            | Self::HistoryPruned { .. } => HistoryMenu::Workspace,
            Self::RequestSent { document, .. }
            | Self::VariableChanged { document, .. }
            | Self::SecretViewed { document, .. }
            | Self::SecretCopied { document, .. }
            | Self::Imported { into: document, .. }
            | Self::Exported { document, .. }
            | Self::Saved { document, .. }
            | Self::Deleted { document }
            | Self::DraftDiscarded { document } => HistoryMenu::of(document.kind()),
        }
    }

    pub fn map_text<U>(self, mut text: impl FnMut(T) -> U) -> Event<U> {
        let changes = |list: Vec<Change<T>>, text: &mut dyn FnMut(T) -> U| {
            list.into_iter()
                .map(|change| Change {
                    field: text(change.field),
                    from: change.from.map(&mut *text),
                    to: change.to.map(&mut *text),
                })
                .collect::<Vec<_>>()
        };
        let lines = |list: Vec<HeaderLine<T>>, text: &mut dyn FnMut(T) -> U| {
            list.into_iter()
                .map(|line| HeaderLine {
                    name: text(line.name),
                    value: text(line.value),
                })
                .collect::<Vec<_>>()
        };
        match self {
            Self::RequestSent {
                document,
                environment,
                method,
                url,
                headers,
                body_bytes,
                millis,
                result,
                tests,
            } => Event::RequestSent {
                document,
                environment,
                method: text(method),
                url: text(url),
                headers: lines(headers, &mut text),
                body_bytes,
                millis,
                result: match result {
                    SendResult::Answered {
                        status,
                        reason,
                        headers,
                        body_bytes,
                    } => SendResult::Answered {
                        status,
                        reason: text(reason),
                        headers: lines(headers, &mut text),
                        body_bytes,
                    },
                    SendResult::Stopped => SendResult::Stopped,
                    SendResult::Failed { error } => SendResult::Failed { error: text(error) },
                    SendResult::NotSent { because } => SendResult::NotSent {
                        because: because.map_text(&mut text),
                    },
                },
                tests,
            },
            Self::EnvironmentSwitched {
                from,
                to,
                differences,
            } => Event::EnvironmentSwitched {
                from,
                to,
                differences: changes(differences, &mut text),
            },
            Self::VariableChanged {
                document,
                name,
                from,
                to,
            } => Event::VariableChanged {
                document,
                name,
                from: from.map(&mut text),
                to: to.map(&mut text),
            },
            Self::SecretViewed { document, slot } => Event::SecretViewed { document, slot },
            Self::SecretCopied { document, slot } => Event::SecretCopied { document, slot },
            Self::BranchSwitched { from, to } => Event::BranchSwitched { from, to },
            Self::Imported {
                source,
                file,
                into,
                added,
                changed,
            } => Event::Imported {
                source,
                file: text(file),
                into,
                added,
                changed,
            },
            Self::Exported {
                document,
                format,
                with_secrets,
            } => Event::Exported {
                document,
                format,
                with_secrets,
            },
            Self::Saved {
                document,
                changes: list,
            } => Event::Saved {
                document,
                changes: changes(list, &mut text),
            },
            Self::Deleted { document } => Event::Deleted { document },
            Self::DraftDiscarded { document } => Event::DraftDiscarded { document },
            Self::SettingChanged { setting, from, to } => Event::SettingChanged {
                setting,
                from: text(from),
                to: text(to),
            },
            Self::HistoryPruned {
                removed,
                remaining,
                freed_bytes,
            } => Event::HistoryPruned {
                removed,
                remaining,
                freed_bytes,
            },
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EventStamp {
    pub id: EntryId,
    pub at: Timestamp,
    pub actor: Actor,
    pub branch: BranchKey,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub commit: Option<CommitId>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(into = "EntryFields")]
pub struct HistoryEntry {
    pub stamp: EventStamp,
    pub event: Event,
    pub bodies: Option<KeptBodies>,
}

#[derive(Serialize)]
struct EntryFields {
    #[serde(flatten)]
    stamp: EventStamp,
    menu: HistoryMenu,
    event: Event,
    #[serde(skip_serializing_if = "Option::is_none")]
    bodies: Option<KeptBodies>,
}

impl From<HistoryEntry> for EntryFields {
    fn from(entry: HistoryEntry) -> Self {
        Self {
            menu: entry.event.menu(),
            stamp: entry.stamp,
            event: entry.event,
            bodies: entry.bodies,
        }
    }
}

impl HistoryEntry {
    pub fn with_text_cut_to(self, limit: usize) -> Self {
        Self {
            stamp: self.stamp,
            event: self.event.map_text(|text| text.cut_to_bytes(limit)),
            bodies: self.bodies,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(untagged)]
pub enum LoggedEvent<T> {
    Known(Event<T>),
    Unknown {
        #[serde(rename = "type")]
        name: T,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct LoggedEntry<T> {
    #[serde(flatten)]
    pub stamp: EventStamp,
    pub menu: HistoryMenu,
    pub event: LoggedEvent<T>,
    #[serde(default = "none")]
    pub cut_from: Option<u64>,
}

pub type StoredEntry = LoggedEntry<RawText>;

impl StoredEntry {
    pub fn redact(self, redactor: &Redactor) -> LoggedEntry<RedactedText> {
        let hide = |text| redactor.redact_raw(text);
        LoggedEntry {
            stamp: self.stamp,
            menu: self.menu,
            cut_from: self.cut_from,
            event: match self.event {
                LoggedEvent::Known(event) => LoggedEvent::Known(event.map_text(hide)),
                LoggedEvent::Unknown { name } => LoggedEvent::Unknown { name: hide(name) },
            },
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ActorFilter {
    User,
    AnyMcp,
    Mcp(ClientName),
    Git,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct HistoryFilter {
    pub since: Option<Timestamp>,
    pub until: Option<Timestamp>,
    pub actor: Option<ActorFilter>,
    pub branch: Option<BranchKey>,
}

impl HistoryFilter {
    pub fn matches(&self, stamp: &EventStamp) -> bool {
        let is_actor = match (&self.actor, &stamp.actor) {
            (None, _)
            | (Some(ActorFilter::User), Actor::User)
            | (Some(ActorFilter::AnyMcp), Actor::Mcp { .. })
            | (Some(ActorFilter::Git), Actor::Git) => true,
            (Some(ActorFilter::Mcp(wanted)), Actor::Mcp { client }) => wanted == client,
            (Some(_), _) => false,
        };
        is_actor
            && self.since.is_none_or(|since| stamp.at >= since)
            && self.until.is_none_or(|until| stamp.at <= until)
            && self
                .branch
                .as_ref()
                .is_none_or(|branch| *branch == stamp.branch)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::secret::SecretValue;

    fn stamp() -> EventStamp {
        EventStamp {
            id: EntryId::new(7),
            at: Timestamp::from_millis(1000),
            actor: Actor::Mcp {
                client: ClientName::parse("Claude Code").unwrap(),
            },
            branch: "branch:main".parse().unwrap(),
            commit: None,
        }
    }

    fn dev() -> DocPath {
        "environments/dev.yaml".parse().unwrap()
    }

    fn text(value: &str) -> RedactedText {
        Redactor::default().redact(value)
    }

    fn all_events() -> Vec<Event> {
        let change = Change {
            field: text("base_url"),
            from: Some(text("a")),
            to: None,
        };
        let slot = SecretSlot::parse("variables/api_token").unwrap();
        let line = || HeaderLine {
            name: text("Accept"),
            value: text("text/html"),
        };
        let sent = |result| Event::RequestSent {
            document: "collections/orders/create.yaml".parse().unwrap(),
            environment: Some(dev()),
            method: text("POST"),
            url: text("http://a.test/"),
            headers: vec![line()],
            body_bytes: 7,
            millis: 84,
            result,
            tests: Some(TestCount { passed: 1, all: 2 }),
        };
        let not_sent = |because| sent(SendResult::NotSent { because });
        vec![
            sent(SendResult::Answered {
                status: 201,
                reason: text("Created"),
                headers: vec![line()],
                body_bytes: 9,
            }),
            sent(SendResult::Stopped),
            not_sent(NotSentBecause::NobodyAgreed {
                hosts: vec![text("a.test:443")],
            }),
            not_sent(NotSentBecause::ScriptFailed {
                script: text("Orders"),
                line: Some(3),
                error: text("TypeError"),
            }),
            not_sent(NotSentBecause::ScriptSkippedIt {
                script: text("Orders"),
            }),
            sent(SendResult::Failed {
                error: text("no address"),
            }),
            Event::EnvironmentSwitched {
                from: None,
                to: Some(dev()),
                differences: vec![change.clone()],
            },
            Event::VariableChanged {
                document: dev(),
                name: VarName::parse("base_url").unwrap(),
                from: Some(text("a")),
                to: None,
            },
            Event::SecretViewed {
                document: dev(),
                slot: slot.clone(),
            },
            Event::SecretCopied {
                document: dev(),
                slot,
            },
            Event::BranchSwitched {
                from: BranchKey::NoGit,
                to: "branch:main".parse().unwrap(),
            },
            Event::Imported {
                source: ImportKind::Dotenv,
                file: text(".env"),
                into: dev(),
                added: 3,
                changed: 0,
            },
            Event::Exported {
                document: dev(),
                format: ExportFormat::Json,
                with_secrets: false,
            },
            Event::Saved {
                document: dev(),
                changes: vec![change],
            },
            Event::Deleted { document: dev() },
            Event::DraftDiscarded { document: dev() },
            Event::SettingChanged {
                setting: SettingName::HistoryDays,
                from: text("90"),
                to: text("30"),
            },
            Event::HistoryPruned {
                removed: 214,
                remaining: 0,
                freed_bytes: 9,
            },
        ]
    }

    #[test]
    fn every_event_reads_back_as_it_was_written() {
        for event in all_events() {
            let entry = HistoryEntry {
                stamp: stamp(),
                event: event.clone(),
                bodies: None,
            };
            let line = serde_json::to_string(&entry).unwrap();
            let read: StoredEntry = serde_json::from_str(&line).unwrap();
            let read = read.redact(&Redactor::default());
            assert_eq!(read.stamp, entry.stamp);
            assert_eq!(read.menu, event.menu());
            assert_eq!(read.event, LoggedEvent::Known(event), "{line}");
        }
    }

    #[test]
    fn an_entry_of_a_newer_app_loads_as_unknown() {
        let line = format!(
            r#"{{"id":"{}","at":5,"actor":{{"kind":"robot","arm":1}},"branch":"none","menu":"grpc","event":{{"type":"rocket_launched","payload":[1]}},"new":1}}"#,
            EntryId::new(1)
        );
        let read: StoredEntry = serde_json::from_str(&line).unwrap();
        let read = read.redact(&Redactor::default());
        assert_eq!(read.stamp.actor, Actor::Unknown);
        assert_eq!(read.menu, HistoryMenu::Workspace);
        assert_eq!(
            read.event,
            LoggedEvent::Unknown {
                name: text("rocket_launched")
            }
        );
    }

    #[test]
    fn a_known_event_with_a_new_shape_loads_as_unknown() {
        let line = format!(
            r#"{{"id":"{}","at":5,"actor":{{"kind":"git"}},"branch":"none","menu":"flows","event":{{"type":"saved","document":"grpc/a.yaml","changes":[]}}}}"#,
            EntryId::new(1)
        );
        let read: StoredEntry = serde_json::from_str(&line).unwrap();
        assert_eq!(read.menu, HistoryMenu::Flows);
        assert!(matches!(read.event, LoggedEvent::Unknown { .. }));
    }

    #[test]
    fn a_value_labelled_secret_later_is_hidden_when_read() {
        let entry = HistoryEntry {
            stamp: stamp(),
            event: Event::VariableChanged {
                document: dev(),
                name: VarName::parse("key").unwrap(),
                from: Some(text("old hunter2")),
                to: None,
            },
            bodies: None,
        };
        let line = serde_json::to_string(&entry).unwrap();
        let stored: StoredEntry = serde_json::from_str(&line).unwrap();
        assert!(!format!("{stored:?}").contains("hunter2"));
        let shown = stored.redact(&Redactor::new([&SecretValue::new("hunter2")]));
        assert!(format!("{shown:?}").contains("old ***"));
    }

    #[test]
    fn cutting_an_entry_reaches_every_text() {
        for event in all_events() {
            let entry = HistoryEntry {
                stamp: stamp(),
                event,
                bodies: None,
            };
            let _ = entry.with_text_cut_to(0).event.map_text(|text| {
                assert_eq!(text.as_str(), "");
            });
        }
    }

    #[test]
    fn a_filter_needs_every_part_to_match() {
        let stamp = stamp();
        let is_match = |filter: HistoryFilter| filter.matches(&stamp);
        let at = |millis| Some(Timestamp::from_millis(millis));
        let actor = |actor| HistoryFilter {
            actor: Some(actor),
            ..HistoryFilter::default()
        };
        assert!(is_match(HistoryFilter::default()));
        assert!(is_match(actor(ActorFilter::AnyMcp)));
        assert!(is_match(actor(ActorFilter::Mcp(
            ClientName::parse("Claude Code").unwrap()
        ))));
        assert!(!is_match(actor(ActorFilter::Mcp(
            ClientName::parse("Codex").unwrap()
        ))));
        assert!(!is_match(actor(ActorFilter::User)));
        assert!(!is_match(actor(ActorFilter::Git)));
        assert!(is_match(HistoryFilter {
            since: at(1000),
            until: at(1000),
            branch: Some("branch:main".parse().unwrap()),
            actor: None,
        }));
        assert!(!is_match(HistoryFilter {
            since: at(1001),
            ..HistoryFilter::default()
        }));
        assert!(!is_match(HistoryFilter {
            until: at(999),
            ..HistoryFilter::default()
        }));
        assert!(!is_match(HistoryFilter {
            branch: Some(BranchKey::NoGit),
            ..HistoryFilter::default()
        }));
    }

    #[test]
    fn an_entry_id_sorts_as_text_like_it_sorts_as_a_number() {
        let small = EntryId::new(9);
        let large = EntryId::new(16);
        assert!(small < large && small.to_string() < large.to_string());
        assert_eq!(large.to_string().parse(), Ok(large));
        assert_eq!("10".parse::<EntryId>(), Err(EntryIdError));
    }
}
