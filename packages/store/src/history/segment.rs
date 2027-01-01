use std::collections::HashMap;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::os::unix::fs::{FileExt, MetadataExt};
use std::path::{Path, PathBuf};

use pirap_application::ports::HistoryCursor;
use pirap_domain::{
    Actor, BranchKey, EntryId, EventStamp, HistoryFilter, HistoryMenu, StoredBodies, StoredEntry,
    Timestamp,
};
use serde::{Deserialize, Serialize};

use super::line::{bodies_in, length_of_the_head};
use crate::disk::if_present;
use crate::regular_file::{self, Links};

const DATA: &str = "jsonl";
const INDEX: &str = "index";
const DAY_MS: i64 = 24 * 60 * 60 * 1000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(super) struct SegmentNumber(u64);

impl SegmentNumber {
    pub(super) fn after(last: Option<Self>) -> io::Result<Self> {
        last.map_or(Some(1), |number| number.0.checked_add(1))
            .map(Self)
            .ok_or(io::ErrorKind::InvalidFilename.into())
    }

    pub(super) fn data_file(self, folder: &Path) -> PathBuf {
        folder.join(format!("{:08}.{DATA}", self.0))
    }

    pub(super) fn index_file(self, folder: &Path) -> PathBuf {
        folder.join(format!("{:08}.{INDEX}", self.0))
    }

    fn of_file(path: &Path) -> Option<Self> {
        let number = path.file_stem()?.to_str()?.parse().ok().map(Self)?;
        let folder = path.parent()?;
        [number.data_file(folder), number.index_file(folder)]
            .iter()
            .any(|file| file == path)
            .then_some(number)
    }
}

#[derive(Debug, Default)]
pub(super) struct Listing {
    pub(super) numbers: Vec<SegmentNumber>,
    pub(super) last_taken: Option<SegmentNumber>,
}

impl Listing {
    pub(super) fn of(folder: &Path) -> io::Result<Self> {
        let mut listing = Self::default();
        let Some(entries) = if_present(fs::read_dir(folder))? else {
            return Ok(listing);
        };
        for entry in entries {
            let entry = entry?;
            let path = entry.path();
            let Some(number) = SegmentNumber::of_file(&path) else {
                continue;
            };
            if !entry.file_type()?.is_file() {
                listing.last_taken = listing.last_taken.max(Some(number));
            } else if path.extension().is_some_and(|extension| extension == DATA) {
                listing.numbers.push(number);
            }
        }
        listing.numbers.sort_unstable();
        Ok(listing)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(super) struct OriginNumber(u32);

#[derive(Debug, Default)]
pub(super) struct Origins {
    known: Vec<(Actor, BranchKey)>,
    numbers: HashMap<(Actor, BranchKey), OriginNumber>,
}

impl Origins {
    fn number(&mut self, actor: Actor, branch: BranchKey) -> OriginNumber {
        let origin = (actor, branch);
        if let Some(number) = self.numbers.get(&origin) {
            return *number;
        }
        let next = u32::try_from(self.known.len()).expect("memory ends before the origins do");
        self.known.push(origin.clone());
        self.numbers.insert(origin, OriginNumber(next));
        OriginNumber(next)
    }

    fn get(&self, number: OriginNumber) -> &(Actor, BranchKey) {
        let index = usize::try_from(number.0).expect("a Mac has 64-bit addresses");
        &self.known[index]
    }

    pub(super) fn matching(&self, filter: &HistoryFilter) -> RowFilter {
        let at_any_time = HistoryFilter {
            since: None,
            until: None,
            ..filter.clone()
        };
        RowFilter {
            since: filter.since,
            until: filter.until,
            origins: self
                .known
                .iter()
                .map(|(actor, branch)| {
                    at_any_time.matches(&EventStamp {
                        id: EntryId::new(0),
                        at: Timestamp::default(),
                        actor: actor.clone(),
                        branch: branch.clone(),
                        commit: None,
                    })
                })
                .collect(),
        }
    }
}

pub(super) struct RowFilter {
    since: Option<Timestamp>,
    until: Option<Timestamp>,
    origins: Vec<bool>,
}

impl RowFilter {
    pub(super) fn matches(&self, row: &Row) -> bool {
        self.since.is_none_or(|since| row.cursor.at >= since)
            && self.until.is_none_or(|until| row.cursor.at <= until)
            && usize::try_from(row.origin.0)
                .is_ok_and(|index| self.origins.get(index) == Some(&true))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Row {
    pub(super) cursor: HistoryCursor,
    pub(super) menu: HistoryMenu,
    pub(super) origin: OriginNumber,
    pub(super) offset: u64,
    pub(super) length: u64,
    pub(super) head: u64,
}

impl Row {
    fn end(&self) -> u64 {
        self.offset + self.length
    }

    fn has_bodies(&self) -> bool {
        self.head < self.length
    }

    pub(super) fn day(&self) -> i64 {
        day_of(self.cursor.at)
    }
}

pub(super) fn day_of(at: Timestamp) -> i64 {
    at.as_millis().div_euclid(DAY_MS)
}

#[derive(Serialize, Deserialize)]
struct IndexLine {
    id: EntryId,
    at: Timestamp,
    actor: Actor,
    branch: BranchKey,
    menu: HistoryMenu,
    offset: u64,
    length: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    head: Option<u64>,
}

pub(super) fn index_line(row: &Row, origins: &Origins) -> serde_json::Result<String> {
    let (actor, branch) = origins.get(row.origin);
    let line = serde_json::to_string(&IndexLine {
        id: row.cursor.id,
        at: row.cursor.at,
        actor: actor.clone(),
        branch: branch.clone(),
        menu: row.menu,
        offset: row.offset,
        length: row.length,
        head: row.has_bodies().then_some(row.head),
    })?;
    Ok(line + "\n")
}

#[derive(Debug)]
pub(super) struct Segment {
    pub(super) number: SegmentNumber,
    pub(super) rows: Vec<Row>,
    pub(super) covered: u64,
    index_length: u64,
    inode: u64,
    seen_length: u64,
}

impl Segment {
    pub(super) fn load(
        folder: &Path,
        number: SegmentNumber,
        origins: &mut Origins,
    ) -> io::Result<Option<Self>> {
        let Some(mut data) = open_data(folder, number)? else {
            return Ok(None);
        };
        let metadata = data.metadata()?;
        let index =
            regular_file::read(&number.index_file(folder), Links::Refuse).unwrap_or_default();
        let mut segment = Self {
            number,
            rows: Vec::new(),
            covered: 0,
            index_length: 0,
            inode: metadata.ino(),
            seen_length: metadata.len(),
        };
        segment.read_index(&index, origins);
        segment.read_new_lines(&mut data, origins)?;
        Ok(Some(segment))
    }

    pub(super) fn is_current(&self, folder: &Path) -> io::Result<bool> {
        let metadata = if_present(fs::symlink_metadata(self.number.data_file(folder)))?;
        Ok(metadata.is_some_and(|metadata| {
            metadata.ino() == self.inode && metadata.len() == self.seen_length
        }))
    }

    pub(super) fn catch_up(&mut self, folder: &Path, origins: &mut Origins) -> io::Result<bool> {
        let Some(mut data) = open_data(folder, self.number)? else {
            return Ok(false);
        };
        let metadata = data.metadata()?;
        if metadata.ino() != self.inode || metadata.len() < self.covered {
            return Ok(false);
        }
        self.seen_length = metadata.len();
        self.read_new_lines(&mut data, origins)?;
        Ok(true)
    }

    fn read_index(&mut self, index: &[u8], origins: &mut Origins) {
        for text in index.split_inclusive(|byte| *byte == b'\n') {
            let line = serde_json::from_slice::<IndexLine>(text)
                .ok()
                .filter(|line| {
                    text.ends_with(b"\n")
                        && line.offset == self.covered
                        && line.length <= self.seen_length - self.covered
                        && line.head.is_none_or(|head| head < line.length)
                });
            let Some(line) = line else {
                return;
            };
            self.rows.push(Row {
                cursor: HistoryCursor {
                    at: line.at,
                    id: line.id,
                },
                menu: line.menu,
                origin: origins.number(line.actor, line.branch),
                offset: line.offset,
                length: line.length,
                head: line.head.unwrap_or(line.length),
            });
            self.index_length += length_of(text);
            self.covered += line.length;
        }
    }

    fn read_new_lines(&mut self, data: &mut File, origins: &mut Origins) -> io::Result<()> {
        if !self.has_unread_end() {
            return Ok(());
        }
        data.seek(SeekFrom::Start(self.covered))?;
        let mut bytes = Vec::new();
        data.take(self.seen_length - self.covered)
            .read_to_end(&mut bytes)?;
        for line in bytes.split_inclusive(|byte| *byte == b'\n') {
            if !line.ends_with(b"\n") {
                break;
            }
            let length = length_of(line);
            if let Ok(entry) = serde_json::from_slice::<StoredEntry>(line) {
                let head = length_of(&line[..length_of_the_head(line)]);
                self.push(&entry.stamp, entry.menu, [head, length], origins)?;
            } else {
                self.covered += length;
            }
        }
        Ok(())
    }

    pub(super) fn push(
        &mut self,
        stamp: &EventStamp,
        menu: HistoryMenu,
        [head, length]: [u64; 2],
        origins: &mut Origins,
    ) -> io::Result<()> {
        let row = Row {
            cursor: HistoryCursor {
                at: stamp.at,
                id: stamp.id,
            },
            menu,
            origin: origins.number(stamp.actor.clone(), stamp.branch.clone()),
            offset: self.covered,
            length,
            head,
        };
        self.index_length += length_of(index_line(&row, origins)?.as_bytes());
        self.rows.push(row);
        self.covered += length;
        self.seen_length = self.seen_length.max(self.covered);
        Ok(())
    }

    pub(super) fn is_index_complete(&self, folder: &Path) -> io::Result<bool> {
        let metadata = if_present(fs::symlink_metadata(self.number.index_file(folder)))?;
        Ok(metadata.map_or(0, |metadata| metadata.len()) == self.index_length)
    }

    pub(super) fn index_text(&self, origins: &Origins) -> serde_json::Result<String> {
        self.rows
            .iter()
            .map(|row| index_line(row, origins))
            .collect()
    }

    pub(super) fn bytes_no_entry_uses(&self) -> u64 {
        self.covered - self.rows.iter().map(|row| row.length).sum::<u64>()
    }

    pub(super) fn repair_torn_end(
        &mut self,
        folder: &Path,
        origins: &mut Origins,
    ) -> io::Result<()> {
        let mut data = regular_file::open(
            &self.number.data_file(folder),
            OpenOptions::new().read(true).append(true),
            Links::Refuse,
        )?;
        data.seek(SeekFrom::Start(self.covered))?;
        let mut end = Vec::new();
        data.read_to_end(&mut end)?;
        if serde_json::from_slice::<StoredEntry>(&end).is_ok() {
            data.write_all(b"\n")?;
        } else {
            data.set_len(self.covered)?;
        }
        self.seen_length = data.metadata()?.len();
        self.read_new_lines(&mut data, origins)
    }

    pub(super) fn has_unread_end(&self) -> bool {
        self.seen_length > self.covered
    }
}

fn open_data(folder: &Path, number: SegmentNumber) -> io::Result<Option<File>> {
    if_present(regular_file::open_to_read(
        &number.data_file(folder),
        Links::Refuse,
    ))
}

pub(super) fn length_of(bytes: &[u8]) -> u64 {
    u64::try_from(bytes.len()).expect("a length in memory fits in 64 bits")
}

fn read_start(data: &File, row: &Row, length: u64) -> io::Result<Option<Vec<u8>>> {
    let length = usize::try_from(length).map_err(|_| io::ErrorKind::FileTooLarge)?;
    let mut bytes = vec![0; length];
    match data.read_exact_at(&mut bytes, row.offset) {
        Err(error) if error.kind() == io::ErrorKind::UnexpectedEof => Ok(None),
        read => read.map(|()| Some(bytes)),
    }
}

fn entry_of(row: &Row, line: &[u8]) -> Option<StoredEntry> {
    let entry = serde_json::from_slice::<StoredEntry>(line).ok();
    entry.filter(|entry| entry.stamp.id == row.cursor.id)
}

pub(super) fn read_row(data: &File, row: &Row) -> io::Result<Option<StoredEntry>> {
    let Some(mut line) = read_start(data, row, row.head)? else {
        return Ok(None);
    };
    if row.has_bodies() {
        line.push(b'}');
    }
    Ok(entry_of(row, &line))
}

pub(super) fn read_bodies(data: &File, row: &Row) -> io::Result<Option<StoredBodies>> {
    let line = read_start(data, row, row.length)?;
    let line = line.filter(|line| entry_of(row, line).is_some());
    let line = line.ok_or(io::ErrorKind::InvalidData)?;
    bodies_in(&line).map_err(|_| io::ErrorKind::InvalidData.into())
}

pub(super) fn without_rows(bytes: &[u8], removed: &[Row]) -> Vec<u8> {
    let mut kept = Vec::with_capacity(bytes.len());
    let mut done = 0;
    for row in removed {
        let range = usize::try_from(row.offset)
            .ok()
            .zip(usize::try_from(row.end()).ok());
        if let Some((start, end)) = range
            && let Some(before) = bytes.get(done..start)
        {
            kept.extend(before);
            done = end;
        }
    }
    kept.extend(bytes.get(done..).unwrap_or_default());
    kept
}
