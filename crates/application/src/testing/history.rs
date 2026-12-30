use std::sync::Mutex;

use pirap_domain::{
    Event, EventStamp, HistoryEntry, HistoryFilter, HistoryLimits, LoggedEvent, RawText,
    StoredEntry,
};

use super::lock;
use crate::ports::{
    Appended, HistoryCursor, HistoryError, HistoryPage, HistoryQuery, HistoryStore, MenuCounts,
    PruneReport,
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
}

impl MemoryHistory {
    pub fn set_disk_full(&self, is_full: bool) {
        lock(&self.inner).is_disk_full = is_full;
    }

    pub fn written(&self) -> Vec<HistoryEntry> {
        lock(&self.inner).written.clone()
    }
}

impl Inner {
    fn write_waiting(&mut self) -> Appended {
        if !self.is_disk_full {
            self.written.append(&mut self.waiting);
        }
        self.waiting
            .first()
            .map_or(Appended::Written, |first| Appended::WaitingForSpace {
                entries: self.waiting.len(),
                since: first.stamp.at,
            })
    }
}

fn stored(entry: &HistoryEntry) -> StoredEntry {
    StoredEntry {
        stamp: entry.stamp.clone(),
        menu: entry.event.menu(),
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
        inner.waiting.push(entry);
        Ok(inner.write_waiting())
    }

    fn write_waiting(&self) -> Result<Appended, HistoryError> {
        Ok(lock(&self.inner).write_waiting())
    }

    fn query(&self, query: &HistoryQuery) -> Result<HistoryPage, HistoryError> {
        let inner = lock(&self.inner);
        let mut found: Vec<&HistoryEntry> = inner
            .written
            .iter()
            .filter(|entry| entry.event.menu() == query.menu)
            .filter(|entry| query.filter.matches(&entry.stamp))
            .filter(|entry| {
                query
                    .older_than
                    .is_none_or(|older_than| cursor(&entry.stamp) < older_than)
            })
            .collect();
        found.sort_by_key(|entry| std::cmp::Reverse(cursor(&entry.stamp)));
        let has_more = found.len() > query.limit.get();
        found.truncate(query.limit.get());
        Ok(HistoryPage {
            next: found
                .last()
                .filter(|_| has_more)
                .map(|entry| cursor(&entry.stamp)),
            newest_first: found.into_iter().map(stored).collect(),
        })
    }

    fn counts(&self, filter: &HistoryFilter) -> Result<MenuCounts, HistoryError> {
        let mut counts = MenuCounts::default();
        for entry in &lock(&self.inner).written {
            if filter.matches(&entry.stamp) {
                counts.add_one(entry.event.menu());
            }
        }
        Ok(counts)
    }

    fn size_in_bytes(&self) -> Result<u64, HistoryError> {
        Ok(count(lock(&self.inner).written.len()) * BYTES_OF_AN_ENTRY)
    }

    fn prune(
        &self,
        limits: HistoryLimits,
        record_as: EventStamp,
    ) -> Result<PruneReport, HistoryError> {
        let mut inner = lock(&self.inner);
        let before = inner.written.len();
        let oldest = limits.oldest_kept(record_as.at);
        inner.written.sort_by_key(|entry| cursor(&entry.stamp));
        inner.written.retain(|entry| entry.stamp.at >= oldest);
        let room = usize::try_from(limits.max_bytes() / BYTES_OF_AN_ENTRY).unwrap_or(usize::MAX);
        let excess = inner.written.len().saturating_sub(room);
        inner.written.drain(..excess);
        let removed = count(before - inner.written.len());
        let report = PruneReport {
            removed,
            remaining: count(inner.written.len()),
            freed_bytes: removed * BYTES_OF_AN_ENTRY,
        };
        if removed > 0 {
            inner.written.push(HistoryEntry {
                stamp: record_as,
                event: Event::HistoryPruned {
                    removed,
                    remaining: report.remaining,
                    freed_bytes: report.freed_bytes,
                },
            });
        }
        Ok(report)
    }
}
