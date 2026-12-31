use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::ErrorKind;
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};
use std::thread;

use gix::Repository;
use gix::bstr::{BStr, BString, ByteSlice, ByteVec};
use gix::index::entry::{Flags, Mode, Stage, Stat, stat};
use gix::index::{Entry, fs::Metadata};
use gix::worktree::stack::state::ignore::Source;
use pirap_application::ports::GitError;
use pirap_domain::ChangeKind;
use unicode_normalization::UnicodeNormalization;

use super::filters::{Filters, ForGit};
use super::place::Place;
use super::{Part, unreadable};
use crate::git::privacy::spelling;
use crate::regular_file::{self, Links};

const FEWEST_FOR_A_THREAD: usize = 64;
const MOST_THREADS: usize = 8;
const SURELY_CHANGED_WITH_ITS_SIZE: u64 = 64 * 1024 * 1024;

pub(super) fn as_git_spells(repository: &Repository, path: &BStr) -> BString {
    let config = repository.config_snapshot();
    let composes = config.boolean("core.precomposeUnicode") == Some(true);
    match path.to_str() {
        Ok(text) if composes && !text.is_ascii() => text.nfc().collect::<String>().into(),
        Ok(_) | Err(_) => path.to_owned(),
    }
}

pub(super) fn is_a_repository(folder: &Path) -> bool {
    folder.join(".git").symlink_metadata().is_ok()
}

enum Seen {
    Same,
    Changed(ChangeKind),
    NeedsALook,
}

pub(super) fn changed(
    place: &Place,
    index: &gix::index::File,
) -> Result<Vec<(BString, ChangeKind)>, GitError> {
    let mut reader = Reader::of(place, index)?;
    let mut changed = Vec::new();
    let mut to_look_at = Vec::new();
    let mut tracked = HashSet::new();
    for entry in reader.entries() {
        let path = entry.path(index);
        let is_first = tracked.insert(reader.spelled(path));
        if entry.stage() != Stage::Unconflicted {
            if is_first {
                changed.push((path.to_owned(), ChangeKind::Conflicted));
            }
            continue;
        }
        match reader.look(entry, path)? {
            Seen::Same => {}
            Seen::Changed(kind) => changed.push((path.to_owned(), kind)),
            Seen::NeedsALook => to_look_at.push(entry),
        }
    }
    changed.extend(reader.compare_content(&to_look_at)?);
    reader.find_new(&tracked, &mut changed)?;
    Ok(changed)
}

pub(super) struct Reader<'a> {
    place: &'a Place,
    index: &'a gix::index::File,
    stat_options: stat::Options,
    trusts_the_mode: bool,
    ignores_case: bool,
    real_folders: HashMap<PathBuf, bool>,
}

impl<'a> Reader<'a> {
    pub(super) fn of(place: &'a Place, index: &'a gix::index::File) -> Result<Self, GitError> {
        let config = place.repository.config_snapshot();
        Ok(Self {
            stat_options: place
                .repository
                .stat_options()
                .map_err(unreadable(Part::Repository))?,
            trusts_the_mode: config.boolean("core.fileMode").unwrap_or(true),
            ignores_case: config.boolean("core.ignoreCase").unwrap_or(false),
            place,
            index,
            real_folders: HashMap::new(),
        })
    }

    fn entries(&self) -> impl Iterator<Item = &'a Entry> + use<'a> {
        let index = self.index;
        let ignore_file = self.place.under(b".gitignore");
        let folder = self.place.under(b"pirap/");
        let at_the_top = index.entry_range(ignore_file.as_bstr());
        let below = index.prefixed_entries_range(folder.as_bstr());
        [at_the_top, below]
            .into_iter()
            .flatten()
            .flat_map(|range| &index.entries()[range])
    }

    fn spelled(&self, path: &BStr) -> BString {
        if self.ignores_case {
            spelling(path).into()
        } else {
            path.to_owned()
        }
    }

    fn look(&mut self, entry: &Entry, path: &BStr) -> Result<Seen, GitError> {
        let is_left_alone = Flags::SKIP_WORKTREE | Flags::ASSUME_VALID;
        if entry.flags.intersects(is_left_alone) || entry.mode.is_sparse() {
            return Ok(Seen::Same);
        }
        let file = self.place.on_disk(path);
        let metadata = match Metadata::from_path_no_follow(&file) {
            Ok(metadata) if self.is_in_real_folders(&file) => metadata,
            Ok(_) => return Ok(Seen::Changed(ChangeKind::Deleted)),
            Err(error)
                if matches!(error.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory) =>
            {
                return Ok(Seen::Changed(ChangeKind::Deleted));
            }
            Err(error) if error.kind() == ErrorKind::PermissionDenied => return Ok(Seen::Same),
            Err(_) => return Err(Part::Worktree.into()),
        };
        if entry.flags.contains(Flags::INTENT_TO_ADD) {
            return Ok(Seen::Changed(ChangeKind::Added));
        }
        if metadata.is_dir() {
            return Ok(if entry.mode.is_submodule() {
                look_at_a_repository(&file, entry)
            } else {
                Seen::Changed(ChangeKind::Deleted)
            });
        }
        let is_link = entry.mode == Mode::SYMLINK;
        let is_a_file = metadata.is_file() || metadata.is_symlink();
        if !is_a_file || entry.mode.is_submodule() || is_link != metadata.is_symlink() {
            return Ok(Seen::Changed(ChangeKind::TypeChanged));
        }
        let was_executable = entry.mode == Mode::FILE_EXECUTABLE;
        if !is_link && self.trusts_the_mode && was_executable != metadata.is_executable() {
            return Ok(Seen::Changed(ChangeKind::Modified));
        }
        let stat = Stat::from_fs(&metadata).map_err(unreadable(Part::Worktree))?;
        let is_same = entry.stat.matches(&stat, self.stat_options)
            && !entry
                .stat
                .is_racy(self.index.timestamp(), self.stat_options);
        Ok(if is_same {
            Seen::Same
        } else {
            Seen::NeedsALook
        })
    }

    pub(super) fn is_hidden_by_another_kind(&mut self, path: &BStr) -> bool {
        let entry = self.index.entry_by_path(path);
        if entry.is_some_and(|entry| entry.mode.is_submodule()) {
            return false;
        }
        let file = self.place.on_disk(path);
        file.symlink_metadata().is_ok_and(|metadata| {
            let is_plain_folder = metadata.is_dir() && !is_a_repository(&file);
            is_plain_folder || !self.is_in_real_folders(&file)
        })
    }

    pub(super) fn is_in_real_folders(&mut self, file: &Path) -> bool {
        let Some(folder) = file.parent() else {
            return true;
        };
        if folder == self.place.worktree || !folder.starts_with(&self.place.worktree) {
            return true;
        }
        if let Some(known) = self.real_folders.get(folder) {
            return *known;
        }
        let is_real = folder
            .symlink_metadata()
            .is_ok_and(|metadata| metadata.is_dir())
            && self.is_in_real_folders(folder);
        self.real_folders.insert(folder.to_owned(), is_real);
        is_real
    }

    fn compare_content(&self, entries: &[&Entry]) -> Result<Vec<(BString, ChangeKind)>, GitError> {
        let threads = (entries.len() / FEWEST_FOR_A_THREAD)
            .clamp(1, MOST_THREADS)
            .min(thread::available_parallelism().map_or(1, usize::from));
        if entries.is_empty() {
            return Ok(Vec::new());
        }
        if threads == 1 {
            return compare(self.place, self.index, entries);
        }
        let (find_place, index) = (self.place.for_another_thread(), self.index);
        let compare = |entries: &[&Entry]| compare(&find_place()?, index, entries);
        thread::scope(|scope| {
            let parts = entries.chunks(entries.len().div_ceil(threads));
            let running: Vec<_> = parts.map(|part| scope.spawn(|| compare(part))).collect();
            let mut changed = Vec::new();
            for thread in running {
                changed.extend(thread.join().unwrap_or(Err(Part::Worktree.into()))?);
            }
            Ok(changed)
        })
    }

    fn find_new(
        &self,
        tracked: &HashSet<BString>,
        changed: &mut Vec<(BString, ChangeKind)>,
    ) -> Result<(), GitError> {
        let mut ignored = self
            .place
            .repository
            .excludes(self.index, None, Source::WorktreeThenIdMappingIfNotSkipped)
            .map_err(unreadable(Part::Index))?;
        let mut is_ignored = |path: &BStr, mode: Mode| {
            let at_path = ignored
                .at_entry(path, Some(mode))
                .map_err(unreadable(Part::IgnoreFile))?;
            Ok::<_, GitError>(at_path.is_excluded())
        };
        let ignore_file = self.place.under(b".gitignore");
        let is_there = self
            .place
            .on_disk(ignore_file.as_bstr())
            .symlink_metadata()
            .is_ok_and(|metadata| !metadata.is_dir());
        if is_there
            && !tracked.contains(&self.spelled(ignore_file.as_bstr()))
            && !is_ignored(ignore_file.as_bstr(), Mode::FILE)?
        {
            changed.push((ignore_file, ChangeKind::Added));
        }
        let mut folders = vec![self.place.under(b"pirap")];
        while let Some(folder) = folders.pop() {
            let on_disk = self.place.on_disk(folder.as_bstr());
            let is_folder = on_disk
                .symlink_metadata()
                .is_ok_and(|metadata| metadata.is_dir());
            if !is_folder || is_ignored(folder.as_bstr(), Mode::DIR)? {
                continue;
            }
            let Ok(names) = fs::read_dir(&on_disk) else {
                continue;
            };
            for name in names.filter_map(Result::ok) {
                let Ok(kind) = name.file_type() else {
                    continue;
                };
                let mut path = folder.clone();
                path.push_byte(b'/');
                let on_disk = name.file_name();
                let on_disk = on_disk.as_bytes().as_bstr();
                path.push_str(as_git_spells(&self.place.repository, on_disk));
                if on_disk.eq_ignore_ascii_case(b".git") {
                    continue;
                }
                if kind.is_dir() {
                    if !is_a_repository(&name.path()) {
                        folders.push(path);
                        continue;
                    }
                } else if !kind.is_file() && !kind.is_symlink() {
                    continue;
                }
                let mode = if kind.is_dir() { Mode::DIR } else { Mode::FILE };
                if !tracked.contains(&self.spelled(path.as_bstr()))
                    && !is_ignored(path.as_bstr(), mode)?
                {
                    changed.push((path, ChangeKind::Added));
                }
            }
        }
        Ok(())
    }
}

fn look_at_a_repository(folder: &Path, entry: &Entry) -> Seen {
    if !is_a_repository(folder) {
        return Seen::Same;
    }
    let head = gix::open_opts(folder.join(".git"), gix::open::Options::isolated())
        .ok()
        .and_then(|repository| Some(repository.head_id().ok()?.detach()));
    if head == Some(entry.id) {
        Seen::Same
    } else {
        Seen::Changed(ChangeKind::Modified)
    }
}

pub(super) fn target_of(link: &Path) -> Option<Vec<u8>> {
    let target = fs::read_link(link).ok()?;
    Some(target.into_os_string().into_vec())
}

fn compare(
    place: &Place,
    index: &gix::index::File,
    entries: &[&Entry],
) -> Result<Vec<(BString, ChangeKind)>, GitError> {
    let mut filters = Filters::of(&place.repository, index, &place.drivers)?;
    let mut changed = Vec::new();
    for entry in entries {
        let path = entry.path(index);
        if let Some(kind) = compare_one(place, &mut filters, entry, path)? {
            changed.push((path.to_owned(), kind));
        }
    }
    Ok(changed)
}

fn compare_one(
    place: &Place,
    filters: &mut Filters<'_>,
    entry: &Entry,
    path: &BStr,
) -> Result<Option<ChangeKind>, GitError> {
    let modified = Ok(Some(ChangeKind::Modified));
    let file = place.on_disk(path);
    let content = if entry.mode == Mode::SYMLINK {
        match target_of(&file) {
            Some(target) => target,
            None => return modified,
        }
    } else {
        if let Some(filter) = filters.filter_of(path)? {
            return Ok(Some(ChangeKind::MaybeModified { filter }));
        }
        let size = file.metadata().map_or(0, |metadata| metadata.len());
        if size > SURELY_CHANGED_WITH_ITS_SIZE {
            let before = place.repository.find_header(entry.id);
            if before.is_ok_and(|before| before.size() != size) {
                return modified;
            }
        }
        let Ok(bytes) = regular_file::read(&file, Links::Refuse) else {
            return modified;
        };
        match filters.for_git(path, bytes)? {
            ForGit::Bytes(bytes) => bytes,
            ForGit::NeedsFilter(filter) => {
                return Ok(Some(ChangeKind::MaybeModified { filter }));
            }
            ForGit::CannotConvert(_) => return modified,
        }
    };
    let kind = gix::objs::Kind::Blob;
    let id = gix::objs::compute_hash(place.repository.object_hash(), kind, &content)
        .map_err(unreadable(Part::Worktree))?;
    Ok((id != entry.id).then_some(ChangeKind::Modified))
}
