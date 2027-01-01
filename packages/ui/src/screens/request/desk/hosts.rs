use pirap_application::session::WorkspaceSession;
use pirap_domain::{Carried, Delivery, DocKind, DocPath, SecretSlot, Timestamp};

use crate::screens::request::model::{Home, Leaving, Part, Source};

const TO_READ: i64 = 300;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum Shown {
    #[default]
    Nothing,
    AnotherQuestion,
    TheSaveGuard,
    TheSend(u64),
    ThePage(u64),
}

#[derive(Default)]
pub(super) struct HostQuestions {
    shown: Shown,
    shown_since: Option<Timestamp>,
}

fn is_within(millis: i64, since: Option<Timestamp>, now: Timestamp) -> bool {
    since.is_some_and(|since| (0..millis).contains(&(now.as_millis() - since.as_millis())))
}

impl HostQuestions {
    pub fn show(&mut self, now_shown: Shown, now: Timestamp) {
        if self.shown == now_shown {
            return;
        }
        self.shown = now_shown;
        self.shown_since = Some(now);
    }

    pub fn is_about_a_page(&self) -> bool {
        matches!(self.shown, Shown::ThePage(_))
    }

    pub fn can_be_approved(&self, now: Timestamp) -> bool {
        !is_within(TO_READ, self.shown_since, now)
    }
}

pub(super) fn leaving(
    session: &WorkspaceSession,
    request: &DocPath,
    deliveries: &[Delivery],
) -> Vec<Leaving> {
    let with_its_source = |delivery: &Delivery| Leaving {
        source: source_of(session, request, &delivery.what),
        delivery: delivery.clone(),
    };
    deliveries.iter().map(with_its_source).collect()
}

fn source_of(session: &WorkspaceSession, request: &DocPath, what: &Carried) -> Option<Source> {
    match what {
        Carried::Secret { document, slot } => Some(Source::Document {
            part: part_of(slot),
            home: home_of(session, request, document),
        }),
        Carried::Certificate { written, .. } | Carried::Attached { written, .. } => {
            Some(Source::File(written.clone()))
        }
        Carried::Script { .. } | Carried::Cookies => None,
    }
}

fn part_of(slot: &SecretSlot) -> Option<Part> {
    if slot.is_of_a_token() {
        return Some(Part::Auth);
    }
    let (area, _) = slot.as_str().split_once('/')?;
    match area {
        "auth" => Some(Part::Auth),
        "proxy" => Some(Part::Proxy),
        "certificate" => Some(Part::Certificate),
        _ => None,
    }
}

pub(super) fn home_of(session: &WorkspaceSession, request: &DocPath, document: &DocPath) -> Home {
    let title = || session.title_of(document);
    match document.kind() {
        DocKind::Request if document == request => Home::ThisRequest,
        DocKind::Globals => Home::Globals,
        DocKind::Environment => Home::Environment(title()),
        DocKind::Collection => Home::Collection(title()),
        DocKind::Folder => {
            let mut titles = session.titles_above(document);
            titles.push(title());
            Home::Folder(titles.join(" / "))
        }
        DocKind::Workspace
        | DocKind::Request
        | DocKind::Flow
        | DocKind::Layout
        | DocKind::Nft
        | DocKind::LoadTest => Home::Other(title()),
    }
}
