use std::collections::BTreeMap;
use std::fs;
use std::io::{self, ErrorKind};
use std::path::Path;

use pirap_application::ports::{FileReaders, HistoryError, PruneReport, PruneRule};
use pirap_domain::{Event, EventStamp, HistoryEntry, Timestamp};

use super::segment::{Row, Segment, SegmentNumber, index_line, length_of, without_rows};
use super::{FileHistory, InHistory, Inner, WaitingLine, from_store};
use crate::disk::{if_present, is_full};
use crate::folder::{HISTORY, LockName};
use crate::regular_file::{self, Links};

const ROOM_FOR_THE_RECORD: u64 = 1_000;

pub(super) fn size_of(directory: &Path) -> io::Result<u64> {
    let Some(entries) = if_present(fs::read_dir(directory))? else {
        return Ok(0);
    };
    let mut size = 0;
    for entry in entries {
        size += if_present(entry?.metadata())?.map_or(0, |metadata| metadata.len());
    }
    Ok(size)
}

pub(super) struct Plan {
    removed: BTreeMap<SegmentNumber, Vec<Row>>,
    report: PruneReport,
}

impl Plan {
    pub(super) fn new(inner: &Inner, rule: PruneRule, now: Timestamp) -> io::Result<Self> {
        let mut rows = Vec::new();
        let cannot_go: u64 = inner
            .segments
            .iter()
            .map(Segment::bytes_no_entry_uses)
            .sum();
        let mut size = cannot_go;
        for segment in &inner.segments {
            for row in &segment.rows {
                let index = index_line(row, &inner.origins)?;
                let cost = row.length + length_of(index.as_bytes());
                size += cost;
                rows.push((segment.number, *row, cost));
            }
        }
        rows.sort_unstable_by_key(|(_, row, _)| row.cursor);

        let oldest_kept = rule.oldest_kept(now);
        let is_young = |at: Timestamp| oldest_kept.is_some_and(|oldest| at >= oldest);
        let most = if size > rule.max_bytes() {
            rule.max_bytes().saturating_sub(ROOM_FOR_THE_RECORD)
        } else {
            rule.max_bytes()
        };
        let can_fit = cannot_go <= most;
        let mut plan = Self {
            removed: BTreeMap::new(),
            report: PruneReport::default(),
        };
        for (number, row, cost) in rows {
            if is_young(row.cursor.at) && (size <= most || !can_fit) {
                plan.report.remaining += 1;
                continue;
            }
            size -= cost;
            plan.report.removed += 1;
            plan.report.freed_bytes += cost;
            plan.removed.entry(number).or_default().push(row);
        }
        for rows in plan.removed.values_mut() {
            rows.sort_unstable_by_key(|row| row.offset);
        }
        Ok(plan)
    }

    pub(super) fn report(&self) -> PruneReport {
        self.report
    }
}

impl FileHistory {
    pub(super) fn prune_now(
        &self,
        rule: PruneRule,
        record_as: EventStamp,
    ) -> Result<PruneReport, HistoryError> {
        let mut inner = self.inner();
        let inner = &mut *inner;
        let _alone = self.folder.lock(LockName::History).map_err(from_store)?;
        let directory = self.folder.private_directory(HISTORY).map_err(from_store)?;
        inner.refresh(&directory).within(&directory)?;
        let plan = Plan::new(inner, rule, record_as.at).within(&directory)?;
        let report = plan.report();
        if report.removed == 0 {
            return Ok(report);
        }
        for number in plan.removed.keys() {
            self.check_private(&directory, *number)?;
        }
        let record = HistoryEntry {
            stamp: record_as,
            event: Event::HistoryPruned {
                removed: report.removed,
                remaining: report.remaining,
                freed_bytes: report.freed_bytes,
            },
            bodies: None,
        };
        inner
            .waiting
            .push_back(WaitingLine::of(record, &directory)?);
        if let Err(error) = self.write_what_fits(inner, &directory) {
            inner.waiting.pop_back();
            return Err(error);
        }
        self.remove_planned(inner, &directory, plan)?;
        self.write_what_fits(inner, &directory)?;
        Ok(report)
    }

    fn write_what_fits(&self, inner: &mut Inner, directory: &Path) -> Result<(), HistoryError> {
        match self.write_lines(inner, directory) {
            Err(HistoryError::Io { kind, .. }) if is_full(kind) => Ok(()),
            written => written,
        }
    }

    fn remove_planned(
        &self,
        inner: &mut Inner,
        directory: &Path,
        plan: Plan,
    ) -> Result<(), HistoryError> {
        let is_whole = |number: SegmentNumber, removed: &[Row]| {
            inner.segments.iter().any(|segment| {
                segment.number == number
                    && segment.rows.len() == removed.len()
                    && segment.bytes_no_entry_uses() == 0
                    && !segment.has_unread_end()
            })
        };
        let (whole, partial): (Vec<_>, Vec<_>) = plan
            .removed
            .into_iter()
            .partition(|(number, removed)| is_whole(*number, removed));
        for (number, _) in whole {
            remove_file(&number.index_file(directory)).within(directory)?;
            remove_file(&number.data_file(directory)).within(directory)?;
        }
        for (number, removed) in partial {
            let path = number.data_file(directory);
            let bytes = regular_file::read(&path, Links::Refuse).within(directory)?;
            let kept = without_rows(&bytes, &removed);
            let index = number.index_file(directory);
            if !index.is_symlink() {
                remove_file(&index).within(directory)?;
            }
            let name = path
                .file_name()
                .and_then(|name| name.to_str())
                .ok_or(ErrorKind::InvalidFilename.into())
                .within(directory)?;
            self.folder
                .replace(
                    &format!("{HISTORY}/{name}"),
                    &kept,
                    FileReaders::OnlyTheOwner,
                )
                .map_err(from_store)?;
            inner.refresh(directory).within(directory)?;
            self.write_whole_index(inner, directory, number)
                .within(directory)?;
        }
        inner.refresh(directory).within(directory)
    }
}

fn remove_file(path: &Path) -> io::Result<()> {
    if_present(fs::remove_file(path)).map(|_| ())
}
