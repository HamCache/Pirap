use std::path::PathBuf;
use std::sync::Mutex;

use pirap_domain::{
    Event, EventStamp, HistoryEntry, HistoryFilter, LoggedEvent, RawText, StoredBodies,
    StoredEntry, Timestamp,
};

use super::lock;
use crate::ports::{
    Appended, HistoryCursor, HistoryError, HistoryPage, HistoryQuery, HistoryStore, MenuCounts,
    PruneReport, PruneRule, TextSearch,
};

pub const BYTES_OF_AN_ENTRY: u64 = 1_000;

#[derive(Default)]
pub struct MemoryHistory {
    inner: Mutex<Inner>,
}

#[derive(Default)]
struct Inner {
    written: Vec<HistoryEntry>,
    waiting: Vec<HistoryEntry>,
    is_disk_full: bool,
    refusal: Option<HistoryError>,
    refusal_to_read: Option<HistoryError>,
}

impl MemoryHistory {
    pub fn set_disk_full(&self, is_full: bool) {
        lock(&self.inner).is_disk_full = is_full;
    }

    pub fn refuse(&self, refusal: Option<HistoryError>) {
        lock(&self.inner).refusal = refusal;
    }

    pub fn refuse_reads(&self, refusal: Option<HistoryError>) {
        lock(&self.inner).refusal_to_read = refusal;
    }

    pub fn written(&self) -> Vec<HistoryEntry> {
        lock(&self.inner).written.clone()
    }
}

impl Inner {
    fn check(&self) -> Result<(), HistoryError> {
        self.refusal.clone().map_or(Ok(()), Err)
    }

    fn check_reads(&self) -> Result<(), HistoryError> {
        self.refusal_to_read.clone().map_or(Ok(()), Err)
    }

    fn write_waiting(&mut self) -> Appended {
        if !self.is_disk_full {
            self.written.append(&mut self.waiting);
        }
        self.waiting
            .first()
            .map_or(Appended::Written, |first| Appended::WaitingForSpace {
                entries: self.waiting.len(),
                since: first.stamp.at,
                dropped: 0,
            })
    }

    fn page(&self, query: &HistoryQuery, is_wanted: impl Fn(&HistoryEntry) -> bool) -> HistoryPage {
        let mut found: Vec<&HistoryEntry> = self
            .written
            .iter()
            .filter(|entry| entry.event.menu() == query.menu)
            .filter(|entry| query.filter.matches(&entry.stamp))
            .filter(|entry| {
                query
                    .older_than
                    .is_none_or(|older_than| cursor(&entry.stamp) < older_than)
            })
            .filter(|entry| is_wanted(entry))
            .collect();
        found.sort_by_key(|entry| std::cmp::Reverse(cursor(&entry.stamp)));
        let has_more = found.len() > query.limit.get();
        found.truncate(query.limit.get());
        HistoryPage {
            next: found
                .last()
                .filter(|_| has_more)
                .map(|entry| cursor(&entry.stamp)),
            newest_first: found.into_iter().map(stored).collect(),
        }
    }

    fn counts(
        &self,
        filter: &HistoryFilter,
        is_wanted: impl Fn(&HistoryEntry) -> bool,
    ) -> MenuCounts {
        let mut counts = MenuCounts::default();
        for entry in &self.written {
            if filter.matches(&entry.stamp) && is_wanted(entry) {
                counts.add_one(entry.event.menu());
            }
        }
        counts
    }

    fn remove(&mut self, rule: PruneRule, now: Timestamp) -> PruneReport {
        let before = self.written.len();
        let oldest = rule.oldest_kept(now);
        self.written.sort_by_key(|entry| cursor(&entry.stamp));
        self.written
            .retain(|entry| oldest.is_some_and(|oldest| entry.stamp.at >= oldest));
        let room = usize::try_from(rule.max_bytes() / BYTES_OF_AN_ENTRY).unwrap_or(usize::MAX);
        let excess = self.written.len().saturating_sub(room);
        self.written.drain(..excess);
        let removed = count(before - self.written.len());
        PruneReport {
            removed,
            remaining: count(self.written.len()),
            freed_bytes: removed * BYTES_OF_AN_ENTRY,
        }
    }
}

fn stored(entry: &HistoryEntry) -> StoredEntry {
    StoredEntry {
        stamp: entry.stamp.clone(),
        menu: entry.event.menu(),
        cut_from: None,
        event: LoggedEvent::Known(
            entry
                .event
                .clone()
                .map_text(|text| RawText::new(text.as_str())),
        ),
    }
}

fn cursor(stamp: &EventStamp) -> HistoryCursor {
    HistoryCursor {
        at: stamp.at,
        id: stamp.id,
    }
}

fn count(entries: usize) -> u64 {
    u64::try_from(entries).unwrap_or(u64::MAX)
}

impl HistoryStore for MemoryHistory {
    fn append(&self, entry: HistoryEntry) -> Result<Appended, HistoryError> {
        let mut inner = lock(&self.inner);
        inner.check()?;
        inner.waiting.push(entry);
        Ok(inner.write_waiting())
    }

    fn write_waiting(&self) -> Result<Appended, HistoryError> {
        let mut inner = lock(&self.inner);
        inner.check()?;
        Ok(inner.write_waiting())
    }

    fn bodies(&self, of: HistoryCursor) -> Result<Option<StoredBodies>, HistoryError> {
        let inner = lock(&self.inner);
        inner.check_reads()?;
        let mut written = inner.written.iter();
        let found = written.find(|entry| cursor(&entry.stamp) == of);
        let found = found.ok_or_else(|| HistoryError::Io {
            path: PathBuf::new(),
            kind: std::io::ErrorKind::NotFound,
        })?;
        let bodies = found.bodies.clone();
        Ok(bodies.map(|bodies| bodies.map_text(|text| RawText::new(text.as_str()))))
    }

    fn query(&self, query: &HistoryQuery) -> Result<HistoryPage, HistoryError> {
        let inner = lock(&self.inner);
        inner.check_reads()?;
        Ok(inner.page(query, |_| true))
    }

    fn counts(&self, filter: &HistoryFilter) -> Result<MenuCounts, HistoryError> {
        let inner = lock(&self.inner);
        inner.check_reads()?;
        Ok(inner.counts(filter, |_| true))
    }

    fn search(
        &self,
        query: &HistoryQuery,
        search: &TextSearch,
    ) -> Result<HistoryPage, HistoryError> {
        Ok(lock(&self.inner).page(query, |entry| search.matches(&stored(entry))))
    }

    fn search_counts(
        &self,
        filter: &HistoryFilter,
        search: &TextSearch,
    ) -> Result<MenuCounts, HistoryError> {
        Ok(lock(&self.inner).counts(filter, |entry| search.matches(&stored(entry))))
    }

    fn size_in_bytes(&self) -> Result<u64, HistoryError> {
        let inner = lock(&self.inner);
        inner.check_reads()?;
        Ok(count(inner.written.len()) * BYTES_OF_AN_ENTRY)
    }

    fn preview_prune(&self, rule: PruneRule, now: Timestamp) -> Result<PruneReport, HistoryError> {
        let inner = lock(&self.inner);
        inner.check_reads()?;
        let written = inner.written.clone();
        let mut copy = Inner {
            written,
            ..Inner::default()
        };
        Ok(copy.remove(rule, now))
    }

    fn prune(&self, rule: PruneRule, record_as: EventStamp) -> Result<PruneReport, HistoryError> {
        let mut inner = lock(&self.inner);
        let report = inner.remove(rule, record_as.at);
        if report.removed > 0 {
            inner.written.push(HistoryEntry {
                stamp: record_as,
                event: Event::HistoryPruned {
                    removed: report.removed,
                    remaining: report.remaining,
                    freed_bytes: report.freed_bytes,
                },
                bodies: None,
            });
        }
        Ok(report)
    }
}
