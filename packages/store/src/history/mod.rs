mod line;
mod prune;
mod segment;

use std::cmp::Reverse;
use std::collections::hash_map::Entry;
use std::collections::{HashMap, VecDeque};
use std::fs::{self, File, OpenOptions};
use std::io::{self, ErrorKind};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};

use pirap_application::ports::{
    Appended, HistoryCursor, HistoryError, HistoryPage, HistoryQuery, HistoryStore, MenuCounts,
    PruneReport, PruneRule, StoreError, TextSearch,
};
use pirap_domain::{
    EventStamp, HistoryEntry, HistoryFilter, HistoryMenu, StoredBodies, StoredEntry, Timestamp,
};

use crate::disk::{history_error, if_present, is_full};
use crate::folder::{HISTORY, LockName, WorkspaceFolder};
use crate::regular_file::{self, Links, is_a_link};
use line::{Line, line_of};
use segment::{
    Listing, Origins, Row, RowFilter, Segment, SegmentNumber, day_of, index_line, length_of,
    read_bodies, read_row,
};

#[derive(Debug)]
pub struct FileHistory {
    folder: WorkspaceFolder,
    segment_bytes: u64,
    inner: Mutex<Inner>,
}

#[derive(Debug, Default)]
struct Inner {
    segments: Vec<Segment>,
    last_taken: Option<SegmentNumber>,
    origins: Origins,
    waiting: VecDeque<WaitingLine>,
    dropped: u64,
}

#[derive(Debug)]
struct WaitingLine {
    stamp: EventStamp,
    menu: HistoryMenu,
    text: String,
    head: usize,
}

impl WaitingLine {
    fn of(mut entry: HistoryEntry, path: &Path) -> Result<Self, HistoryError> {
        let Line { text, head } =
            line_of(&mut entry).map_err(|_| history_error(path, ErrorKind::InvalidData))?;
        Ok(Self {
            menu: entry.event.menu(),
            stamp: entry.stamp,
            text,
            head,
        })
    }

    fn length(&self) -> u64 {
        length_of(self.text.as_bytes())
    }
}

fn from_store(error: StoreError) -> HistoryError {
    match error {
        StoreError::Permission(path) | StoreError::Symlink(path) => HistoryError::Permission(path),
        StoreError::NotPrivate { file, reason } => HistoryError::NotPrivate { file, reason },
        StoreError::NotFound(path) => history_error(&path, ErrorKind::NotFound),
        StoreError::Io { path, kind } => history_error(&path, kind),
        StoreError::DiskFull => history_error(Path::new(HISTORY), ErrorKind::StorageFull),
        StoreError::Conflict { .. }
        | StoreError::NewerFormat { .. }
        | StoreError::Parse { .. }
        | StoreError::UnsupportedKind(_) => {
            history_error(Path::new(HISTORY), ErrorKind::InvalidData)
        }
    }
}

trait InHistory<T> {
    fn within(self, folder: &Path) -> Result<T, HistoryError>;
}

impl<T> InHistory<T> for io::Result<T> {
    fn within(self, folder: &Path) -> Result<T, HistoryError> {
        self.map_err(|error| {
            if is_a_link(&error) {
                HistoryError::Permission(folder.to_owned())
            } else {
                history_error(folder, error.kind())
            }
        })
    }
}

impl FileHistory {
    pub(crate) const SEGMENT_BYTES: u64 = 4_000_000;
    pub const MOST_WAITING: usize = 10_000;
    pub const MOST_WAITING_BYTES: usize = 50_000_000;

    pub(crate) fn new(folder: WorkspaceFolder, segment_bytes: u64) -> Self {
        Self {
            folder,
            segment_bytes,
            inner: Mutex::default(),
        }
    }

    fn inner(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn directory(&self) -> Result<PathBuf, HistoryError> {
        self.folder.locate(HISTORY).map_err(from_store)
    }

    fn read<T>(
        &self,
        reading: impl Fn(&mut Inner, &Path) -> io::Result<T>,
    ) -> Result<T, HistoryError> {
        let mut inner = self.inner();
        let directory = self.directory()?;
        let _unchanged_while_read = self
            .folder
            .lock_to_read(LockName::History)
            .map_err(from_store)?;
        inner.refresh(&directory).within(&directory)?;
        match reading(&mut inner, &directory) {
            Err(error) if error.kind() == ErrorKind::InvalidData => inner
                .rebuild(&directory)
                .and_then(|()| reading(&mut inner, &directory)),
            read => read,
        }
        .within(&directory)
    }

    fn flush(&self, inner: &mut Inner) -> Result<Appended, HistoryError> {
        if !inner.waiting.is_empty() {
            match self.write_all_waiting(inner) {
                Ok(()) => inner.dropped = 0,
                Err(HistoryError::Io { kind, .. }) if is_full(kind) => {}
                Err(error) => return Err(error),
            }
        }
        Ok(inner.appended())
    }

    fn write_all_waiting(&self, inner: &mut Inner) -> Result<(), HistoryError> {
        let _alone = self.folder.lock(LockName::History).map_err(from_store)?;
        let directory = self.folder.private_directory(HISTORY).map_err(from_store)?;
        inner.refresh(&directory).within(&directory)?;
        self.write_lines(inner, &directory)
    }

    fn write_lines(&self, inner: &mut Inner, directory: &Path) -> Result<(), HistoryError> {
        while let Some(line) = inner.waiting.pop_front() {
            if let Err(error) = self.write_line(inner, directory, &line) {
                inner.waiting.push_front(line);
                return Err(error);
            }
        }
        Ok(())
    }

    fn write_line(
        &self,
        inner: &mut Inner,
        directory: &Path,
        line: &WaitingLine,
    ) -> Result<(), HistoryError> {
        if inner.segments.is_empty() {
            inner.refresh(directory).within(directory)?;
        }
        if let Some(active) = inner.segments.last() {
            self.check_private(directory, active.number)?;
        }
        inner.repair_torn_end(directory).within(directory)?;
        let number = inner
            .segment_for(line, self.segment_bytes)
            .within(directory)?;
        self.check_private(directory, number)?;
        self.write_line_to(number, inner, directory, line)
            .within(directory)
    }

    fn check_private(&self, directory: &Path, number: SegmentNumber) -> Result<(), HistoryError> {
        let check = |file: PathBuf| {
            let checked = self.folder.check_private(&file.to_string_lossy());
            checked.map_err(from_store)
        };
        check(number.data_file(Path::new(HISTORY)))?;
        if number.index_file(directory).is_symlink() {
            return Ok(());
        }
        check(number.index_file(Path::new(HISTORY)))
    }

    fn write_line_to(
        &self,
        number: SegmentNumber,
        inner: &mut Inner,
        directory: &Path,
        line: &WaitingLine,
    ) -> io::Result<()> {
        let path = number.data_file(directory);
        let mut data = open_to_append(&path)?;
        let before = data.metadata()?.len();
        if let Err(error) = self
            .folder
            .disk()
            .write_all(&mut data, line.text.as_bytes())
        {
            data.set_len(before)?;
            return Err(error);
        }
        if self
            .take_in_what_was_written(number, inner, directory, line)
            .is_err()
        {
            inner.segments.clear();
        }
        Ok(())
    }

    fn take_in_what_was_written(
        &self,
        number: SegmentNumber,
        inner: &mut Inner,
        directory: &Path,
        line: &WaitingLine,
    ) -> io::Result<()> {
        let Inner {
            segments, origins, ..
        } = inner;
        if segments.last().map(|segment| segment.number) != Some(number) {
            segments.extend(Segment::load(directory, number, origins)?);
            return self.write_whole_index(inner, directory, number);
        }
        let Some(active) = segments.last_mut() else {
            return Ok(());
        };
        let is_index_complete = active.is_index_complete(directory)?;
        let lengths = [length_of(&line.text.as_bytes()[..line.head]), line.length()];
        active.push(&line.stamp, line.menu, lengths, origins)?;
        if !is_index_complete {
            return self.write_whole_index(inner, directory, number);
        }
        if let Some(row) = active.rows.last() {
            let text = index_line(row, origins)?;
            let _ = self.append_to_index(&number.index_file(directory), text.as_bytes());
        }
        Ok(())
    }

    fn append_to_index(&self, path: &Path, text: &[u8]) -> io::Result<()> {
        let mut index = open_to_append(path)?;
        self.folder.disk().write_all(&mut index, text)
    }

    fn write_whole_index(
        &self,
        inner: &Inner,
        directory: &Path,
        number: SegmentNumber,
    ) -> io::Result<()> {
        if let Some(segment) = inner.segments.iter().find(|s| s.number == number) {
            let path = number.index_file(directory);
            if path.is_symlink() {
                return Ok(());
            }
            let text = segment.index_text(&inner.origins)?;
            if_present(fs::remove_file(&path))?;
            let _ = self.append_to_index(&path, text.as_bytes());
        }
        Ok(())
    }

    fn page(
        &self,
        query: &HistoryQuery,
        is_wanted: impl Fn(&StoredEntry) -> bool,
    ) -> Result<HistoryPage, HistoryError> {
        self.read(|inner, directory| {
            let filter = inner.origins.matching(&query.filter);
            let mut rows = inner.rows_of(&filter, |row| {
                row.menu == query.menu
                    && query
                        .older_than
                        .is_none_or(|older_than| row.cursor < older_than)
            });
            rows.sort_unstable_by_key(|(_, row)| Reverse(row.cursor));
            let mut data = OpenData::new(directory);
            let mut newest_first: Vec<StoredEntry> = Vec::new();
            for (number, row) in rows {
                let entry = data.entry(number, &row)?;
                if !is_wanted(&entry) {
                    continue;
                }
                if newest_first.len() == query.limit.get() {
                    return Ok(HistoryPage {
                        next: newest_first.last().map(|last| cursor_of(&last.stamp)),
                        newest_first,
                    });
                }
                newest_first.push(entry);
            }
            Ok(HistoryPage {
                newest_first,
                next: None,
            })
        })
    }
}

fn open_to_append(path: &Path) -> io::Result<File> {
    let mut options = OpenOptions::new();
    options.append(true).create(true).mode(0o600);
    regular_file::open(path, &mut options, Links::Refuse)
}

fn cursor_of(stamp: &EventStamp) -> HistoryCursor {
    HistoryCursor {
        at: stamp.at,
        id: stamp.id,
    }
}

struct OpenData<'a> {
    directory: &'a Path,
    files: HashMap<SegmentNumber, File>,
}

impl<'a> OpenData<'a> {
    fn new(directory: &'a Path) -> Self {
        Self {
            directory,
            files: HashMap::new(),
        }
    }

    fn file(&mut self, number: SegmentNumber) -> io::Result<&File> {
        Ok(match self.files.entry(number) {
            Entry::Occupied(open) => open.into_mut(),
            Entry::Vacant(free) => free.insert(regular_file::open_to_read(
                &number.data_file(self.directory),
                Links::Refuse,
            )?),
        })
    }

    fn entry(&mut self, number: SegmentNumber, row: &Row) -> io::Result<StoredEntry> {
        read_row(self.file(number)?, row)?.ok_or(ErrorKind::InvalidData.into())
    }
}

impl Drop for FileHistory {
    fn drop(&mut self) {
        let _ = self.write_waiting();
    }
}

impl Inner {
    fn appended(&self) -> Appended {
        let first = self.waiting.front();
        first.map_or(Appended::Written, |first| Appended::WaitingForSpace {
            entries: self.waiting.len(),
            since: first.stamp.at,
            dropped: self.dropped,
        })
    }

    fn waits_for_too_much(&self) -> bool {
        let bytes: usize = self.waiting.iter().map(|line| line.text.len()).sum();
        self.waiting.len() > FileHistory::MOST_WAITING || bytes > FileHistory::MOST_WAITING_BYTES
    }

    fn refresh(&mut self, directory: &Path) -> io::Result<()> {
        let mut before: HashMap<_, _> = std::mem::take(&mut self.segments)
            .into_iter()
            .map(|segment| (segment.number, segment))
            .collect();
        let Listing {
            numbers,
            last_taken,
        } = Listing::of(directory)?;
        self.last_taken = last_taken;
        for number in numbers {
            let known = match before.remove(&number) {
                Some(segment) if segment.is_current(directory)? => Some(segment),
                Some(mut segment) => segment
                    .catch_up(directory, &mut self.origins)?
                    .then_some(segment),
                None => None,
            };
            let segment = match known {
                Some(segment) => Some(segment),
                None => Segment::load(directory, number, &mut self.origins)?,
            };
            self.segments.extend(segment);
        }
        Ok(())
    }

    fn rebuild(&mut self, directory: &Path) -> io::Result<()> {
        for segment in self.segments.drain(..) {
            if_present(fs::remove_file(segment.number.index_file(directory)))?;
        }
        self.refresh(directory)
    }

    fn rows_of(
        &self,
        filter: &RowFilter,
        is_wanted: impl Fn(&Row) -> bool,
    ) -> Vec<(SegmentNumber, Row)> {
        self.segments
            .iter()
            .flat_map(|segment| segment.rows.iter().map(|row| (segment.number, *row)))
            .filter(|(_, row)| filter.matches(row) && is_wanted(row))
            .collect()
    }

    fn segment_for(&self, line: &WaitingLine, segment_bytes: u64) -> io::Result<SegmentNumber> {
        let last = self.segments.last();
        let day = day_of(line.stamp.at);
        match last {
            Some(active)
                if active.covered + line.length() <= segment_bytes
                    && active.rows.first().is_none_or(|row| row.day() == day) =>
            {
                Ok(active.number)
            }
            Some(_) | None => {
                SegmentNumber::after(last.map(|segment| segment.number).max(self.last_taken))
            }
        }
    }

    fn repair_torn_end(&mut self, directory: &Path) -> io::Result<()> {
        match self.segments.last_mut() {
            Some(active) if active.has_unread_end() => {
                active.repair_torn_end(directory, &mut self.origins)
            }
            Some(_) | None => Ok(()),
        }
    }
}

impl HistoryStore for FileHistory {
    fn append(&self, entry: HistoryEntry) -> Result<Appended, HistoryError> {
        let line = WaitingLine::of(entry, &self.directory()?)?;
        let mut inner = self.inner();
        inner.waiting.push_back(line);
        let appended = self.flush(&mut inner);
        if appended.is_err() {
            inner.waiting.pop_back();
        } else if inner.waits_for_too_much() {
            inner.waiting.pop_back();
            inner.dropped += 1;
            return Ok(inner.appended());
        }
        appended
    }

    fn write_waiting(&self) -> Result<Appended, HistoryError> {
        self.flush(&mut self.inner())
    }

    fn bodies(&self, of: HistoryCursor) -> Result<Option<StoredBodies>, HistoryError> {
        self.read(|inner, directory| {
            let mut segments = inner.segments.iter();
            let found = segments.find_map(|segment| {
                let row = segment.rows.iter().find(|row| row.cursor == of)?;
                Some((segment.number, row))
            });
            let (number, row) = found.ok_or(ErrorKind::NotFound)?;
            read_bodies(OpenData::new(directory).file(number)?, row)
        })
    }

    fn query(&self, query: &HistoryQuery) -> Result<HistoryPage, HistoryError> {
        self.page(query, |_| true)
    }

    fn counts(&self, filter: &HistoryFilter) -> Result<MenuCounts, HistoryError> {
        self.read(|inner, _| {
            let mut counts = MenuCounts::default();
            for (_, row) in inner.rows_of(&inner.origins.matching(filter), |_| true) {
                counts.add_one(row.menu);
            }
            Ok(counts)
        })
    }

    fn search(
        &self,
        query: &HistoryQuery,
        search: &TextSearch,
    ) -> Result<HistoryPage, HistoryError> {
        self.page(query, |entry| search.matches(entry))
    }

    fn search_counts(
        &self,
        filter: &HistoryFilter,
        search: &TextSearch,
    ) -> Result<MenuCounts, HistoryError> {
        self.read(|inner, directory| {
            let mut counts = MenuCounts::default();
            let mut data = OpenData::new(directory);
            for (number, row) in inner.rows_of(&inner.origins.matching(filter), |_| true) {
                if search.matches(&data.entry(number, &row)?) {
                    counts.add_one(row.menu);
                }
            }
            Ok(counts)
        })
    }

    fn size_in_bytes(&self) -> Result<u64, HistoryError> {
        let directory = self.directory()?;
        prune::size_of(&directory).within(&directory)
    }

    fn preview_prune(&self, rule: PruneRule, now: Timestamp) -> Result<PruneReport, HistoryError> {
        self.read(|inner, _| Ok(prune::Plan::new(inner, rule, now)?.report()))
    }

    fn prune(&self, rule: PruneRule, record_as: EventStamp) -> Result<PruneReport, HistoryError> {
        self.prune_now(rule, record_as)
    }
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::symlink;

    use super::*;

    #[test]
    fn a_link_is_not_followed_when_history_is_written() {
        let folder = tempfile::tempdir().unwrap();
        let folder = folder.path().canonicalize().unwrap();
        symlink(folder.join("made"), folder.join("00000001.index")).unwrap();
        let error = open_to_append(&folder.join("00000001.index")).unwrap_err();
        assert!(is_a_link(&error), "{error:?}");
        assert!(!folder.join("made").exists());
    }
}
