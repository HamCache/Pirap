use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File};
use std::io::{self, ErrorKind};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime};

use gix::bstr::{BString, ByteSlice};
use gix::{ObjectId, Repository};
use pirap_application::ports::{ChangesError, GitError, NewCommit, PrivateFile, StopSwitch};
use pirap_domain::{IndexId, RawText, WorkspacePath};

use super::index_lock::IndexLock;
use super::place::{Place, path_of};
use super::run::Ran;
use super::staged::{Version, differences};
use super::trace::{Culprit, culprit};
use super::worktree::Reader;
use super::{
    Part, RepositoryChanges, Staged, commit_id, operation, private_files, refs, unreadable,
};

const PATIENCE_WITH_A_LOCK: Duration = Duration::from_secs(1);
const PATIENCE_AFTER_A_COMMIT: Duration = Duration::from_secs(5);
const OF_A_COMMIT: &str = "pirap-commit-";
const OLD: Duration = Duration::from_secs(24 * 60 * 60);

type Written<T> = Result<T, ChangesError<RawText>>;

struct Workbench {
    index: PathBuf,
    trace: PathBuf,
}

impl Workbench {
    fn in_folder(folder: &Path) -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        remove_what_a_crash_left(folder);
        let number = NEXT.fetch_add(1, Ordering::Relaxed);
        let name = format!("{OF_A_COMMIT}{}-{number}", std::process::id());
        Self {
            index: folder.join(format!("{name}.index")),
            trace: folder.join(format!("{name}.trace")),
        }
    }
}

impl Drop for Workbench {
    fn drop(&mut self) {
        let lock = self.index.with_extension("index.lock");
        for file in [&self.index, &self.trace, &lock] {
            let _ = fs::remove_file(file);
        }
    }
}

fn remove_what_a_crash_left(folder: &Path) {
    let Ok(files) = fs::read_dir(folder) else {
        return;
    };
    for file in files.filter_map(Result::ok) {
        let name = file.file_name();
        let is_ours = name.as_encoded_bytes().starts_with(OF_A_COMMIT.as_bytes());
        let is_old = || {
            let written = file.metadata().and_then(|metadata| metadata.modified());
            let age = written.map(|written| SystemTime::now().duration_since(written));
            age.is_ok_and(|age| age.is_ok_and(|age| age > OLD))
        };
        if is_ours && is_old() {
            let _ = fs::remove_file(file.path());
        }
    }
}

pub(super) fn trees_of(
    repository: &Repository,
    commit: ObjectId,
) -> Result<(ObjectId, Option<ObjectId>), GitError> {
    let find = |id| {
        repository
            .find_commit(id)
            .map_err(unreadable(Part::Commits))
    };
    let commit = find(commit)?;
    let tree = |commit: &gix::Commit<'_>| {
        let tree = commit.tree_id().map_err(unreadable(Part::Commits))?;
        Ok::<_, GitError>(tree.detach())
    };
    let parent = commit.parent_ids().next().map(gix::Id::detach);
    let parent = parent.map(|parent| tree(&find(parent)?)).transpose()?;
    Ok((tree(&commit)?, parent))
}

fn index_lines(versions: &BTreeMap<BString, Option<Version>>, zero: ObjectId) -> Vec<u8> {
    let mut lines = Vec::new();
    let mut add = |path: &BString, mode: u32, id: ObjectId| {
        lines.extend(format!("{mode:06o} {id} 0\t").into_bytes());
        lines.extend(path.as_slice());
        lines.push(0);
    };
    for (path, version) in versions {
        if version.is_none() {
            add(path, 0, zero);
        }
    }
    for (path, version) in versions {
        if let Some(version) = version {
            add(path, version.mode.bits(), version.id);
        }
    }
    lines
}

fn failure(ran: &Ran) -> ChangesError<RawText> {
    if ran.was_stopped {
        ChangesError::Stopped
    } else {
        ChangesError::Failed {
            output: RawText::new(ran.readable()),
        }
    }
}

struct Work {
    place: Place,
    lock: IndexLock,
    bench: Workbench,
}

impl Work {
    fn index_of_the_work(&self) -> Result<gix::index::File, GitError> {
        let repository = &self.place.repository;
        if self.bench.index.symlink_metadata().is_ok() {
            read_index(repository, &self.bench.index)
        } else {
            let empty = gix::index::State::new(repository.object_hash());
            Ok(gix::index::File::from_state(empty, &self.bench.index))
        }
    }

    fn staged(&self) -> Written<Staged> {
        let index = self.index_of_the_work()?;
        let found = differences(&self.place.repository, self.place.head_tree()?, &index)?;
        Ok(Staged::of(&self.place, found))
    }
}

impl RepositoryChanges {
    pub(super) fn stage_files(&self, files: &[WorkspacePath], stop: &StopSwitch) -> Written<()> {
        let private: Vec<PrivateFile> = files
            .iter()
            .filter(|path| path.is_private())
            .map(|path| PrivateFile {
                path: path.clone(),
                is_in_last_commit: false,
            })
            .collect();
        if !private.is_empty() {
            return Err(ChangesError::PrivateFiles(private));
        }
        let work = self.start_work(stop, PATIENCE_WITH_A_LOCK)?;
        let place = &work.place;
        refuse_conflicts(files, &work.staged()?)?;
        let index = work.index_of_the_work()?;
        let mut disk = Reader::of(place, &index)?;
        let files: BTreeSet<BString> = files.iter().map(|path| place.full(path)).collect();
        let (hidden, files): (Vec<BString>, Vec<BString>) = files
            .into_iter()
            .partition(|path| disk.is_hidden_by_another_kind(path.as_bstr()));
        let gone = hidden.into_iter().map(|path| (path, None)).collect();
        self.put_in_the_work(&work, &gone, stop)?;
        let mut paths = Vec::new();
        for path in files {
            paths.extend(path.as_slice());
            paths.push(0);
        }
        let arguments = [
            "-c",
            "core.fsyncMethod=batch",
            "update-index",
            "--add",
            "--remove",
            "--replace",
            "-z",
            "--stdin",
        ];
        if !paths.is_empty() {
            self.change_the_work(&work, &arguments, paths, stop)?;
        }
        self.finish(work, stop)
    }

    pub(super) fn unstage_files(&self, files: &[WorkspacePath], stop: &StopSwitch) -> Written<()> {
        let work = self.start_work(stop, PATIENCE_WITH_A_LOCK)?;
        let staged = work.staged()?;
        refuse_conflicts(files, &staged)?;
        let mut versions = BTreeMap::new();
        for path in files {
            let path = work.place.full(path);
            let source = staged.source_of(&path).cloned();
            for path in std::iter::once(path).chain(source) {
                if let Some(change) = staged.find(&path) {
                    versions.insert(path, change.before);
                }
            }
        }
        self.put_in_the_work(&work, &versions, stop)?;
        self.finish(work, stop)
    }

    pub(super) fn commit_checked(
        &self,
        message: &str,
        checked: &IndexId,
        stop: &StopSwitch,
    ) -> Written<NewCommit> {
        let mut work = self.start_work(stop, PATIENCE_WITH_A_LOCK)?;
        let repository = &work.place.repository;
        if let Some(operation) = operation(repository) {
            return Err(ChangesError::OperationInProgress(operation));
        }
        let head = refs::head_commit(repository)?;
        let branch = refs::branch_of_the_head(repository)?;
        let index = work.index_of_the_work()?;
        let staged = work.staged()?;
        let private = private_files(&work.place, &index, &staged);
        if staged.id(&work.place, &private)? != *checked {
            return Err(ChangesError::IndexMoved);
        }
        let outside = staged.to_put_back(&work.place, &index);
        self.put_in_the_work(&work, &outside, stop)?;
        let to_commit = work.index_of_the_work()?;

        let index_for_git = work.place.named_for_git(&work.bench.index);
        let variables = [
            ("GIT_INDEX_FILE", index_for_git.as_os_str()),
            ("GIT_TRACE2_EVENT", work.bench.trace.as_os_str()),
        ];
        let moved = |place: &Place| {
            let now = refs::head_commit(&place.repository).ok().flatten();
            let now = now.filter(|now| Some(*now) != head)?;
            let is_on_the_branch = refs::branch_of_the_head(&place.repository)
                .is_ok_and(|on_the_way| on_the_way == branch);
            Some((now, is_on_the_branch))
        };
        let mut moved_to = None;
        let mut traced = 0;
        let mut look_at_the_head = || {
            let size = work.bench.trace.metadata().map_or(0, |trace| trace.len());
            if work.lock.is_held() && size != std::mem::replace(&mut traced, size) {
                moved_to = moved(&work.place);
                if moved_to.is_some() {
                    work.lock.release();
                }
            }
        };
        let ran = self.program.run(
            &work.place.worktree,
            &["commit", "--file=-"],
            &variables,
            message.as_bytes().to_vec(),
            stop,
            &mut look_at_the_head,
        );
        let moved_to = moved_to.or_else(|| moved(&work.place));
        work.lock.release();
        let ran = ran?;
        let Some((moved_to, is_on_the_branch)) = moved_to else {
            return Err(why_not(&ran, &work.bench.trace));
        };
        let now = self.expect_place()?;
        let newest = refs::head_commit(&now.repository)?.unwrap_or(moved_to);
        let commits = commits_since(&now.repository, newest, head)?;
        let told = told_by_git(&ran.readable(), &commits);
        let made = told.or_else(|| commits.last()).unwrap_or(&moved_to);
        if !is_on_the_branch || commits.last() != Some(made) {
            let commit = commit_id(*made);
            return Err(ChangesError::HeadMoved { commit });
        }
        let (tree, _) = trees_of(&now.repository, *made)?;
        let changed: Changed = differences(&now.repository, Some(tree), &to_commit)?
            .into_iter()
            .map(|change| (change.path, (change.now, change.before)))
            .collect();
        let is_followed = changed.is_empty() || self.follow_the_hook(&changed).unwrap_or(false);
        Ok(NewCommit {
            id: commit_id(*made),
            is_the_checked_index: changed.is_empty(),
            index_is_behind: !is_followed,
        })
    }

    fn follow_the_hook(&self, changed: &Changed) -> Written<bool> {
        let stop = StopSwitch::default();
        let work = self.start_work(&stop, PATIENCE_AFTER_A_COMMIT)?;
        let index = work.index_of_the_work()?;
        let entry_of = |path: &BString| index.entry_by_path(path.as_bstr()).and_then(Version::of);
        let is_followed = changed.iter().all(|(path, (committed_from, committed))| {
            let entry = entry_of(path);
            entry == *committed_from || entry == *committed
        });
        let versions = changed
            .iter()
            .filter(|(path, (committed_from, _))| entry_of(path) == *committed_from)
            .map(|(path, (_, committed))| (path.clone(), *committed))
            .collect();
        self.put_in_the_work(&work, &versions, &stop)?;
        self.finish(work, &stop)?;
        Ok(is_followed)
    }

    fn start_work(&self, stop: &StopSwitch, patience: Duration) -> Written<Work> {
        let place = self.place()?.ok_or(ChangesError::NoRepository)?;
        self.check_the_repository_of_git(&place, stop)?;
        let bench = Workbench::in_folder(place.repository.git_dir());
        let lock = IndexLock::take(&place.repository, stop, patience)?;
        match copy_with_its_time(lock.index(), &bench.index) {
            Err(error) if error.kind() == ErrorKind::NotFound => {}
            copied => copied.map_err(unreadable(Part::Index))?,
        }
        Ok(Work { place, lock, bench })
    }

    fn finish(&self, work: Work, stop: &StopSwitch) -> Written<()> {
        if stop.is_stopped() {
            return Err(ChangesError::Stopped);
        }
        let index = work.place.repository.index_path();
        let rename = || match fs::rename(&work.bench.index, work.lock.index()) {
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
            renamed => renamed,
        };
        let renamed = self.own_index.record(&index, rename);
        Ok(renamed.map_err(unreadable(Part::Index))?)
    }

    fn put_in_the_work(
        &self,
        work: &Work,
        versions: &BTreeMap<BString, Option<Version>>,
        stop: &StopSwitch,
    ) -> Written<()> {
        if versions.is_empty() {
            return Ok(());
        }
        let zero = work.place.repository.object_hash().null();
        let lines = index_lines(versions, zero);
        let arguments = ["update-index", "--replace", "-z", "--index-info"];
        self.change_the_work(work, &arguments, lines, stop)
    }

    fn change_the_work(
        &self,
        work: &Work,
        arguments: &[&str],
        input: Vec<u8>,
        stop: &StopSwitch,
    ) -> Written<()> {
        let index = work.place.named_for_git(&work.bench.index);
        let variables = [("GIT_INDEX_FILE", index.as_os_str())];
        let worktree = &work.place.worktree;
        let ran = self
            .program
            .run(worktree, arguments, &variables, input, stop, &mut || {})?;
        if ran.status.success() && !ran.was_stopped {
            Ok(())
        } else {
            Err(failure(&ran))
        }
    }

    pub(super) fn check_the_repository_of_git(
        &self,
        place: &Place,
        stop: &StopSwitch,
    ) -> Written<()> {
        let arguments = ["rev-parse", "--absolute-git-dir"];
        let worktree = &place.worktree;
        let ran = self
            .program
            .run(worktree, &arguments, &[], Vec::new(), stop, &mut || {})?;
        if ran.was_stopped || !ran.status.success() {
            return Err(failure(&ran));
        }
        let printed = ran.bytes().strip_suffix(b"\n").unwrap_or(ran.bytes());
        let last_line = printed.rsplit(|byte| *byte == b'\n').next();
        let ours = place.repository.git_dir();
        let is_ours = |name: &[u8]| is_the_same_folder(path_of(name.as_bstr()), ours);
        if is_ours(printed) || last_line.is_some_and(is_ours) {
            Ok(())
        } else {
            Err(GitError::from(Part::Repository).into())
        }
    }
}

type Changed = BTreeMap<BString, (Option<Version>, Option<Version>)>;

fn copy_with_its_time(from: &Path, to: &Path) -> io::Result<()> {
    let written = from.metadata()?.modified()?;
    fs::copy(from, to)?;
    File::options().write(true).open(to)?.set_modified(written)
}

fn commits_since(
    repository: &Repository,
    newest: ObjectId,
    before: Option<ObjectId>,
) -> Result<Vec<ObjectId>, GitError> {
    const MOST_COMMITS_OF_A_HOOK: usize = 100;

    let mut commits = Vec::new();
    let mut next = Some(newest);
    while next != before {
        let Some(commit) = next.filter(|_| commits.len() < MOST_COMMITS_OF_A_HOOK) else {
            return Ok(Vec::new());
        };
        commits.push(commit);
        let found = repository
            .find_commit(commit)
            .map_err(unreadable(Part::Commits))?;
        next = found.parent_ids().next().map(gix::Id::detach);
    }
    Ok(commits)
}

fn told_by_git<'a>(output: &str, commits: &'a [ObjectId]) -> Option<&'a ObjectId> {
    let ids = output.lines().filter_map(|line| {
        let (place, _) = line.strip_prefix('[')?.split_once("] ")?;
        place.rsplit(' ').next().filter(|id| id.len() >= 4)
    });
    let mut found = ids.filter_map(|id| {
        let mut commits = commits.iter();
        commits.find(|commit| commit.to_string().starts_with(id))
    });
    found.next_back()
}

fn is_the_same_folder(a: &Path, b: &Path) -> bool {
    let place = |folder: &Path| folder.metadata().map(|m| (m.dev(), m.ino())).ok();
    place(a).is_some_and(|a| place(b) == Some(a))
}

fn read_index(repository: &Repository, file: &Path) -> Result<gix::index::File, GitError> {
    gix::index::File::at(file, repository.object_hash(), true, Default::default())
        .map_err(unreadable(Part::Index))
}

fn refuse_conflicts(files: &[WorkspacePath], staged: &Staged) -> Written<()> {
    let mut conflicted = staged.conflicted();
    if !conflicted.is_empty() {
        let files: BTreeSet<&WorkspacePath> = files.iter().collect();
        conflicted.retain(|path| files.contains(path));
    }
    if conflicted.is_empty() {
        Ok(())
    } else {
        Err(ChangesError::Conflicted(conflicted))
    }
}

fn why_not(ran: &Ran, trace: &Path) -> ChangesError<RawText> {
    if ran.was_stopped {
        return ChangesError::Stopped;
    }
    let text = ran.readable();
    let output = RawText::new(text.clone());
    let says = |parts: &[&str]| parts.iter().any(|part| text.contains(part));
    match culprit(trace) {
        Some(Culprit::Hook(hook)) => ChangesError::HookRefused { hook, output },
        Some(Culprit::Signing) => ChangesError::SigningFailed { output },
        None if says(&["failed to sign", "signingkey", "gpg.ssh"]) => {
            ChangesError::SigningFailed { output }
        }
        None if says(&[
            "Please tell me who you are",
            "empty ident name",
            "email was given",
            "name was given",
            "auto-detect email",
        ]) =>
        {
            ChangesError::NoIdentity
        }
        None if says(&["empty commit message"]) => ChangesError::EmptyMessage,
        None if says(&[
            "nothing to commit",
            "nothing added to commit",
            "no changes added",
        ]) =>
        {
            ChangesError::NothingStaged
        }
        None => ChangesError::Failed { output },
    }
}
