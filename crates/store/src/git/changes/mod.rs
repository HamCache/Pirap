mod content;
mod filters;
mod index_lock;
mod init;
mod lines;
mod our_commit;
mod place;
mod program;
mod renames;
mod run;
mod staged;
mod switch;
mod trace;
mod user_config;
mod workbench;
mod worktree;
mod write;

use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use gix::ObjectId;
use gix::bstr::{BString, ByteSlice};
use gix::index::entry::Mode;
use pirap_application::ports::{
    ChangesError, CommitContent, CommitSource, CommittedFile, GitChanges, GitError, NewCommit,
    PrivateFile, StopSwitch,
};
use pirap_domain::{
    BranchName, CannotConvert, ChangeKind, ChangeList, ChangeSide, ChangedFile, Changes,
    ContentHasher, FileDiff, IndexId, Operation, RawText, WorkspacePath, WorkspaceRoot,
};

pub(crate) use index_lock::is_a_lock_of_pirap;
pub use program::{GitProgram, GitSurroundings, SearchPath};
pub use user_config::UserConfig;

use super::{Part, commit_id, head_info, refs, repository, unreadable};
use crate::folder::without_links;
use crate::format::Formats;
use crate::regular_file::{self, Links};
use crate::stamp::Stamp;
use content::Blob;
use filters::{Filters, ForGit};
use place::Place;
use renames::renames;
use staged::{Difference, Version, differences};
use worktree::{Reader, is_a_repository, target_of};

pub struct RepositoryChanges {
    root: PathBuf,
    program: Arc<GitProgram>,
    formats: Formats,
    own_index: Arc<OwnIndex>,
}

#[derive(Debug, Default)]
pub struct OwnIndex(Mutex<Option<Stamp>>);

impl OwnIndex {
    fn record(&self, index: &Path, write: impl FnOnce() -> io::Result<()>) -> io::Result<()> {
        let mut last = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        write()?;
        *last = Stamp::at(index);
        Ok(())
    }

    pub(crate) fn wrote(&self, stamp: Option<&Stamp>) -> bool {
        let last = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        stamp.is_some() && last.as_ref() == stamp
    }
}

struct Staged {
    in_workspace: Vec<(WorkspacePath, Difference)>,
    outside: Vec<Difference>,
    renamed: BTreeMap<BString, BString>,
    sources: BTreeSet<BString>,
}

impl Staged {
    fn of(place: &Place, found: Vec<Difference>) -> Self {
        let mut in_workspace = Vec::new();
        let mut outside = Vec::new();
        for difference in found {
            match place.in_workspace(difference.path.as_bstr()) {
                Some(path) => in_workspace.push((path, difference)),
                None => outside.push(difference),
            }
        }
        let inside: Vec<Difference> = in_workspace.iter().map(|(_, d)| d.clone()).collect();
        let renamed = renames(&place.repository, &inside);
        Self {
            sources: renamed.iter().map(|r| r.from.clone()).collect(),
            renamed: renamed.into_iter().map(|r| (r.to, r.from)).collect(),
            in_workspace,
            outside,
        }
    }

    fn source_of(&self, path: &BString) -> Option<&BString> {
        self.renamed.get(path)
    }

    fn find(&self, path: &BString) -> Option<&Difference> {
        let all = &self.in_workspace;
        let at = all.binary_search_by(|(_, difference)| difference.path.cmp(path));
        at.ok().map(|at| &all[at].1)
    }

    fn rows(&self) -> impl Iterator<Item = &(WorkspacePath, Difference)> {
        self.in_workspace.iter().filter(|(_, difference)| {
            !difference.is_conflicted && !self.sources.contains(&difference.path)
        })
    }

    fn conflicted(&self) -> Vec<WorkspacePath> {
        let conflicted = self.in_workspace.iter().filter(|(_, d)| d.is_conflicted);
        conflicted.map(|(path, _)| path.clone()).collect()
    }

    fn list(&self, place: &Place) -> ChangeList {
        let files = self.rows().map(|(path, difference)| {
            let from = self.source_of(&difference.path);
            let from = from.and_then(|from| place.in_workspace(from.as_bstr()));
            let kind = match (from, difference.before, difference.now) {
                (Some(from), _, _) => ChangeKind::Renamed { from },
                (None, None, _) => ChangeKind::Added,
                (None, _, None) => ChangeKind::Deleted,
                (None, Some(before), Some(now)) if is_another_type(before, now) => {
                    ChangeKind::TypeChanged
                }
                (None, Some(_), Some(_)) => ChangeKind::Modified,
            };
            ChangedFile {
                path: path.clone(),
                kind,
            }
        });
        ChangeList::of(files.collect())
    }

    fn to_put_back(
        &self,
        place: &Place,
        index: &gix::index::State,
    ) -> BTreeMap<BString, Option<Version>> {
        let outside = self.outside.iter();
        outside
            .filter(|change| !change.gives_way_to_the_workspace(place, index))
            .map(|change| (change.path.clone(), change.before))
            .collect()
    }

    fn count(&self, place: &Place, index: &gix::index::State) -> usize {
        let outside = self.outside.iter();
        let given_way = outside.filter(|change| change.gives_way_to_the_workspace(place, index));
        self.rows().count() + given_way.count()
    }

    fn id(&self, place: &Place, private: &[PrivateFile]) -> Result<IndexId, GitError> {
        let mut hasher = ContentHasher::default();
        let branch = refs::branch_of_the_head(&place.repository)?;
        hasher.add(branch.as_ref().map_or(b"", |name| name.as_bstr()));
        let commit = refs::head_commit(&place.repository)?;
        hasher.add(commit.as_ref().map_or(b"", |commit| commit.as_bytes()));
        for (_, difference) in &self.in_workspace {
            hasher.add(&[0, 1]);
            hasher.add(&difference.path);
            if let Some(now) = difference.now {
                hasher.add(&[0]);
                hasher.add(&now.mode.bits().to_be_bytes());
                hasher.add(now.id.as_bytes());
            }
            hasher.add(&[u8::from(difference.is_conflicted)]);
        }
        for file in private {
            hasher.add(&[0, 2]);
            hasher.add(file.path.as_bytes());
        }
        Ok(IndexId::new(hasher.finish()))
    }
}

impl Difference {
    fn gives_way_to_the_workspace(&self, place: &Place, index: &gix::index::State) -> bool {
        let below: BString = [self.path.as_slice(), b"/"].concat().into();
        self.now.is_none()
            && [&b"pirap/"[..], b".gitignore"].iter().any(|inside| {
                let inside = place.under(inside);
                inside.starts_with(&below)
                    && index.prefixed_entries_range(inside.as_bstr()).is_some()
            })
    }
}

fn is_another_type(before: Version, now: Version) -> bool {
    before.is_a_file() != now.is_a_file()
        || (before.mode == Mode::SYMLINK) != (now.mode == Mode::SYMLINK)
}

fn private_files(place: &Place, index: &gix::index::State, staged: &Staged) -> Vec<PrivateFile> {
    let folder = place.under(b"pirap/");
    let range = index
        .prefixed_entries_range(folder.as_bstr())
        .unwrap_or(0..0);
    let mut files: Vec<PrivateFile> = index.entries()[range]
        .iter()
        .filter_map(|entry| place.in_workspace(entry.path(index)))
        .filter(WorkspacePath::is_private)
        .map(|path| {
            let changed = staged.find(&place.full(&path));
            PrivateFile {
                is_in_last_commit: changed.is_none_or(|changed| changed.before.is_some()),
                path,
            }
        })
        .collect();
    files.dedup_by(|a, b| a.path == b.path);
    files
}

fn operation(repository: &gix::Repository) -> Option<Operation> {
    use gix::state::InProgress;
    Some(match repository.state()? {
        InProgress::Merge => Operation::Merge,
        InProgress::ApplyMailbox
        | InProgress::ApplyMailboxRebase
        | InProgress::Rebase
        | InProgress::RebaseInteractive => Operation::Rebase,
        InProgress::CherryPick | InProgress::CherryPickSequence => Operation::CherryPick,
        InProgress::Revert | InProgress::RevertSequence => Operation::Revert,
        InProgress::Bisect => Operation::Bisect,
    })
}

enum Side {
    Nothing,
    Text { bytes: Vec<u8>, version: Mode },
    TooLarge(u64),
    NeedsFilter(String),
    CannotConvert(CannotConvert),
    Repository,
}

impl Side {
    fn of(place: &Place, version: Option<Version>) -> Result<Self, GitError> {
        let mode = version.map_or(Mode::FILE, |version| version.mode);
        Ok(
            match content::blob(&place.repository, version, FileDiff::MOST_BYTES)? {
                Blob::Nothing => Self::Nothing,
                Blob::Bytes(bytes) => Self::Text {
                    bytes,
                    version: mode,
                },
                Blob::TooLarge(bytes) => Self::TooLarge(bytes),
                Blob::Repository => Self::Repository,
            },
        )
    }

    fn on_disk(
        place: &Place,
        index: &gix::index::File,
        path: &BString,
        before: Option<Version>,
    ) -> Result<Self, GitError> {
        let file = place.on_disk(path.as_bstr());
        let Ok(metadata) = file.symlink_metadata() else {
            return Ok(Self::Nothing);
        };
        if !Reader::of(place, index)?.is_in_real_folders(&file) {
            return Ok(Self::Nothing);
        }
        if metadata.is_dir() {
            return Ok(if is_a_repository(&file) {
                Self::Repository
            } else {
                Self::Nothing
            });
        }
        if metadata.is_symlink() {
            let bytes = target_of(&file).ok_or(Part::Worktree)?;
            let version = Mode::SYMLINK;
            return Ok(Self::Text { bytes, version });
        }
        if !metadata.is_file() {
            return Ok(Self::Nothing);
        }
        if metadata.len() > FileDiff::MOST_BYTES {
            return Ok(Self::TooLarge(metadata.len()));
        }
        let bytes = regular_file::read(&file, Links::Refuse);
        let bytes = bytes.map_err(unreadable(Part::Worktree))?;
        let mut filters = Filters::of(&place.repository, index, &place.drivers)?;
        let config = place.repository.config_snapshot();
        let trusts_the_mode = config.boolean("core.fileMode").unwrap_or(true);
        let version = if trusts_the_mode || before.is_none() {
            use std::os::unix::fs::PermissionsExt;
            let is_executable = metadata.permissions().mode() & 0o100 != 0;
            if is_executable {
                Mode::FILE_EXECUTABLE
            } else {
                Mode::FILE
            }
        } else {
            before.map_or(Mode::FILE, |before| before.mode)
        };
        Ok(match filters.for_git(path.as_bstr(), bytes)? {
            ForGit::Bytes(bytes) => Self::Text { bytes, version },
            ForGit::NeedsFilter(filter) => Self::NeedsFilter(filter),
            ForGit::CannotConvert(reason) => Self::CannotConvert(reason),
        })
    }

    fn against(self, now: Self) -> FileDiff {
        let (before, now) = match (self, now) {
            (Self::Repository, _) | (_, Self::Repository) => return FileDiff::Repository,
            (Self::NeedsFilter(filter), _) | (_, Self::NeedsFilter(filter)) => {
                return FileDiff::NeedsFilter { filter };
            }
            (Self::CannotConvert(reason), _) | (_, Self::CannotConvert(reason)) => {
                return FileDiff::CannotConvert { reason };
            }
            (Self::TooLarge(a), Self::TooLarge(b)) => {
                return FileDiff::TooLarge { bytes: a.max(b) };
            }
            (Self::TooLarge(bytes), _) | (_, Self::TooLarge(bytes)) => {
                return FileDiff::TooLarge { bytes };
            }
            (Self::Nothing, Self::Nothing) => return FileDiff::Same,
            (before, now) => (before.text(), now.text()),
        };
        let executable = match (before.1, now.1) {
            (Some(Mode::FILE), Some(Mode::FILE_EXECUTABLE)) => Some(true),
            (Some(Mode::FILE_EXECUTABLE), Some(Mode::FILE)) => Some(false),
            _ => None,
        };
        let is_same = before.0 == now.0 && before.1.is_some() == now.1.is_some();
        if is_same && executable.is_none() && before.1 == now.1 {
            return FileDiff::Same;
        }
        if is_binary(&before.0) || is_binary(&now.0) {
            return FileDiff::Binary;
        }
        let lines = |text: &[u8]| text.iter().filter(|byte| **byte == b'\n').count();
        if lines(&before.0) + lines(&now.0) > FileDiff::MOST_LINES {
            let bytes = u64::try_from(before.0.len().max(now.0.len())).unwrap_or(u64::MAX);
            return FileDiff::TooLarge { bytes };
        }
        FileDiff::Lines(lines::line_diff(&before.0, &now.0, executable))
    }

    fn text(self) -> (Vec<u8>, Option<Mode>) {
        match self {
            Self::Text { bytes, version } => (bytes, Some(version)),
            Self::Nothing
            | Self::TooLarge(_)
            | Self::NeedsFilter(_)
            | Self::CannotConvert(_)
            | Self::Repository => (Vec::new(), None),
        }
    }
}

fn is_binary(text: &[u8]) -> bool {
    text.iter().take(8_000).any(|byte| *byte == 0)
}

impl RepositoryChanges {
    pub fn new(
        root: &WorkspaceRoot,
        program: Arc<GitProgram>,
        formats: Formats,
        own_index: Arc<OwnIndex>,
    ) -> Self {
        Self {
            root: root.as_path().to_owned(),
            program,
            formats,
            own_index,
        }
    }

    fn place(&self) -> Result<Option<Place>, GitError> {
        Place::find(&self.root, self.program.user())
    }

    fn expect_place(&self) -> Result<Place, ChangesError<RawText>> {
        self.place()?.ok_or(ChangesError::NoRepository)
    }

    fn visit(
        &self,
        place: &Place,
        staged: &Staged,
        visit: &mut dyn FnMut(CommittedFile),
    ) -> Result<(), GitError> {
        for (path, difference) in staged.rows() {
            let Some(now) = difference.now else {
                continue;
            };
            let from = staged.source_of(&difference.path);
            let source = from.and_then(|from| staged.find(from));
            let before = source.map_or(difference.before, |source| source.before);
            let content =
                |version| content::to_search(&place.repository, &self.formats, path, version);
            visit(CommittedFile {
                path: path.clone(),
                now: content(Some(now))?,
                before: content(before)?,
            });
        }
        Ok(())
    }
}

impl GitChanges for RepositoryChanges {
    fn read(&self) -> Result<Option<Changes>, GitError> {
        let Some(place) = self.place()? else {
            return Ok(None);
        };
        let repository = &place.repository;
        let index = repository
            .index_or_empty()
            .map_err(unreadable(Part::Index))?;
        let found = differences(repository, place.head_tree()?, &index)?;
        let staged = Staged::of(&place, found);
        let unstaged = worktree::changed(&place, &index)?;
        let unstaged = unstaged.into_iter().filter_map(|(path, kind)| {
            let path = place.in_workspace(path.as_bstr())?;
            (!path.is_private()).then_some(ChangedFile { path, kind })
        });
        Ok(Some(Changes {
            head: refs::head(repository)?,
            last_commit: head_info(repository)?,
            ahead: refs::ahead(repository)?,
            operation: operation(repository),
            staged: staged.list(&place),
            staged_outside: (staged.outside.iter())
                .filter(|difference| !difference.is_conflicted)
                .count(),
            unstaged: ChangeList::of(unstaged.collect()),
        }))
    }

    fn diff(&self, file: &WorkspacePath, side: ChangeSide) -> Result<FileDiff, GitError> {
        if file.is_private() {
            return Ok(FileDiff::Private);
        }
        let Some(place) = self.place()? else {
            return Ok(FileDiff::Same);
        };
        let index = place
            .repository
            .index_or_empty()
            .map_err(unreadable(Part::Index))?;
        let path = place.full(file);
        let staged = || {
            let found = differences(&place.repository, place.head_tree()?, &index)?;
            Ok::<_, GitError>(Staged::of(&place, found))
        };
        let (before, now) = match side {
            ChangeSide::Staged => {
                let staged = staged()?;
                let Some(difference) = staged.find(&path) else {
                    return Ok(FileDiff::Same);
                };
                let source = staged.source_of(&path).and_then(|from| staged.find(from));
                let before = source.map_or(difference.before, |source| source.before);
                (Side::of(&place, before)?, Side::of(&place, difference.now)?)
            }
            ChangeSide::Unstaged => {
                use gix::index::entry::Stage;
                let entry = [Stage::Unconflicted, Stage::Ours]
                    .into_iter()
                    .find_map(|stage| index.entry_by_path_and_stage(path.as_bstr(), stage));
                let before = entry.and_then(Version::of);
                (
                    Side::of(&place, before)?,
                    Side::on_disk(&place, &index, &path, before)?,
                )
            }
        };
        Ok(before.against(now))
    }

    fn read_content(
        &self,
        source: &CommitSource,
        visit: &mut dyn FnMut(CommittedFile),
    ) -> Result<CommitContent, ChangesError<RawText>> {
        let place = self.expect_place()?;
        let repository = &place.repository;
        match source {
            CommitSource::Index => {
                let index = repository
                    .index_or_empty()
                    .map_err(unreadable(Part::Index))?;
                let found = differences(repository, place.head_tree()?, &index)?;
                let staged = Staged::of(&place, found);
                let private = private_files(&place, &index, &staged);
                let content = CommitContent {
                    index: staged.id(&place, &private)?,
                    files: match staged.rows().count() {
                        0 => 0,
                        _ => staged.count(&place, &index),
                    },
                    private,
                    operation: operation(repository),
                };
                let conflicted = staged.conflicted();
                if content.operation.is_none() && !conflicted.is_empty() {
                    return Err(ChangesError::Conflicted(conflicted));
                }
                if content.operation.is_none() && content.private.is_empty() {
                    self.visit(&place, &staged, visit)?;
                }
                Ok(content)
            }
            CommitSource::Commit(id) => {
                let id = ObjectId::from_hex(id.as_str().as_bytes())
                    .map_err(unreadable(Part::Commits))?;
                let (tree, parent) = write::trees_of(repository, id)?;
                let index = repository
                    .index_from_tree(&tree)
                    .map_err(unreadable(Part::Commits))?;
                let staged = Staged::of(&place, differences(repository, parent, &index)?);
                let private = private_files(&place, &index, &staged);
                self.visit(&place, &staged, visit)?;
                Ok(CommitContent {
                    index: staged.id(&place, &private)?,
                    files: staged.rows().count() + staged.outside.len(),
                    private,
                    operation: None,
                })
            }
        }
    }

    fn worktree(&self) -> Option<PathBuf> {
        repository::worktree_around(&self.root).map(without_links)
    }

    fn init(&self, stop: &StopSwitch) -> Result<(), ChangesError<RawText>> {
        self.init_here(stop)
    }

    fn switch(&self, branch: &BranchName, stop: &StopSwitch) -> Result<(), ChangesError<RawText>> {
        self.switch_to(branch, stop)
    }

    fn stage(
        &self,
        files: &[WorkspacePath],
        stop: &StopSwitch,
    ) -> Result<(), ChangesError<RawText>> {
        self.stage_files(files, stop)
    }

    fn unstage(
        &self,
        files: &[WorkspacePath],
        stop: &StopSwitch,
    ) -> Result<(), ChangesError<RawText>> {
        self.unstage_files(files, stop)
    }

    fn commit(
        &self,
        message: &str,
        checked: &IndexId,
        stop: &StopSwitch,
    ) -> Result<NewCommit, ChangesError<RawText>> {
        self.commit_checked(message, checked, stop)
    }
}
