use pirap_domain::{
    Actor, Event, EventStamp, HistoryEntry, HistoryFilter, KeptBodies, LoggedEntry, RedactedText,
    Redactor, StoredEntry, Timestamp,
};

use super::{Notice, SessionError, WorkspaceSession};
use crate::ports::{
    Appended, HistoryCursor, HistoryQuery, MenuCounts, PruneReport, PruneRule, TextSearch,
};
use crate::privacy::Privacy;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HistoryWaiting {
    pub entries: usize,
    pub since: Timestamp,
    pub dropped: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HistoryView {
    pub newest_first: Vec<LoggedEntry<RedactedText>>,
    pub next: Option<HistoryCursor>,
}

const DAY_IN_MILLIS: i64 = 24 * 60 * 60 * 1000;

impl WorkspaceSession {
    pub(crate) fn record(&self, actor: &Actor, event: impl FnOnce(&Privacy) -> Event) {
        self.work_on_private_files(|notices| self.record_now(actor, event, notices));
    }

    pub(super) fn record_now(
        &self,
        actor: &Actor,
        event: impl FnOnce(&Privacy) -> Event,
        notices: &mut Vec<Notice>,
    ) {
        let privacy = self.privacy();
        let entry = HistoryEntry {
            event: event(&privacy),
            stamp: self.stamp(actor.clone()),
            bodies: None,
        };
        self.append_now(entry, notices);
    }

    pub(super) fn append_now(&self, entry: HistoryEntry, notices: &mut Vec<Notice>) {
        match self.history.append(entry) {
            Ok(appended) => {
                notices.push(Notice::HistoryAdded);
                self.note_waiting(appended, notices);
            }
            Err(error) => notices.push(Notice::Trouble(error.into())),
        }
    }

    pub(super) fn stamp(&self, actor: Actor) -> EventStamp {
        let at = self.app.clock.now();
        let head = self.state().head.clone();
        EventStamp {
            id: self.app.ids.next_id(at),
            at,
            actor,
            branch: head.branch,
            commit: head.commit,
        }
    }

    fn note_waiting(&self, appended: Appended, notices: &mut Vec<Notice>) {
        let waiting = match appended {
            Appended::Written => None,
            Appended::WaitingForSpace {
                entries,
                since,
                dropped,
            } => Some(HistoryWaiting {
                entries,
                since,
                dropped,
            }),
        };
        let mut state = self.state();
        if state.history_waiting != waiting {
            state.history_waiting = waiting;
            notices.push(Notice::HistoryWaiting(waiting));
        }
    }

    pub fn history(&self, query: &HistoryQuery, text: &str) -> Result<HistoryView, SessionError> {
        let known = self.privacy().known;
        let page = if text.is_empty() {
            self.history.query(query)
        } else {
            let search = TextSearch::new(text, Redactor::clone(&known));
            self.history.search(query, &search)
        }?;
        let hide = |entry: StoredEntry| entry.redact(&known);
        Ok(HistoryView {
            newest_first: page.newest_first.into_iter().map(hide).collect(),
            next: page.next,
        })
    }

    pub fn history_bodies(&self, of: HistoryCursor) -> Result<Option<KeptBodies>, SessionError> {
        let stored = self.history.bodies(of)?;
        let known = self.privacy().known;
        Ok(stored.map(|stored| stored.redact(&known)))
    }

    pub fn history_counts(
        &self,
        filter: &HistoryFilter,
        text: &str,
    ) -> Result<MenuCounts, SessionError> {
        if text.is_empty() {
            return Ok(self.history.counts(filter)?);
        }
        let known = self.privacy().known;
        let search = TextSearch::new(text, Redactor::clone(&known));
        Ok(self.history.search_counts(filter, &search)?)
    }

    pub fn history_size_in_bytes(&self) -> Result<u64, SessionError> {
        Ok(self.history.size_in_bytes()?)
    }

    pub fn retry_history(&self) -> Result<(), SessionError> {
        self.work_on_private_files(|notices| {
            let appended = self.history.write_waiting()?;
            self.note_waiting(appended, notices);
            Ok(())
        })
    }

    pub fn preview_removal(&self, rule: PruneRule) -> Result<PruneReport, SessionError> {
        let now = self.app.clock.now();
        Ok(self.history.preview_prune(rule, now)?)
    }

    pub fn remove_history(&self, rule: PruneRule) -> Result<PruneReport, SessionError> {
        self.work_on_private_files(|notices| self.prune(rule, Actor::User, notices))
    }

    pub(crate) fn apply_limits(&self) -> Result<PruneReport, SessionError> {
        self.work_on_private_files(|notices| self.prune_to_limits(Actor::User, notices))
    }

    fn prune_to_limits(
        &self,
        actor: Actor,
        notices: &mut Vec<Notice>,
    ) -> Result<PruneReport, SessionError> {
        self.settings.read_again();
        let Some(limits) = self.settings.history_limits() else {
            return Ok(PruneReport::default());
        };
        let report = self.prune(PruneRule::KeepWithin(limits), actor, notices)?;
        self.state().last_prune = Some(self.app.clock.now());
        Ok(report)
    }

    fn prune(
        &self,
        rule: PruneRule,
        actor: Actor,
        notices: &mut Vec<Notice>,
    ) -> Result<PruneReport, SessionError> {
        let report = self.history.prune(rule, self.stamp(actor))?;
        if report.removed > 0 {
            notices.push(Notice::HistoryAdded);
        }
        Ok(report)
    }

    pub(super) fn prune_when_due(&self, notices: &mut Vec<Notice>) {
        let last = self.state().last_prune;
        let now = self.app.clock.now().as_millis();
        let is_due = last.is_none_or(|last| now - last.as_millis() >= DAY_IN_MILLIS);
        if is_due && let Err(error) = self.prune_to_limits(Actor::Pirap, notices) {
            notices.push(Notice::Trouble(error));
        }
    }

    pub fn do_regular_work(&self) -> Result<(), SessionError> {
        let retried = self.retry_history();
        let written = self.work_on_private_files(|notices| {
            self.prune_when_due(notices);
            self.write_what_waits(notices)
        });
        retried.and(written)
    }
}
