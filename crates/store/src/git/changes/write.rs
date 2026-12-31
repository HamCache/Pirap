use std::collections::{BTreeMap, BTreeSet};
use std::ffi::{OsStr, OsString};
use std::fs;
use std::os::unix::ffi::OsStringExt;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant, SystemTime};

use gix::bstr::{BString, ByteSlice};
use gix::{ObjectId, Repository};
use pirap_application::ports::{ChangesError, GitError, NewCommit, PrivateFile, StopSwitch};
use pirap_domain::{IndexId, RawText, WorkspacePath};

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
const RETRY: Duration = Duration::from_millis(50);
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
    let output = ran.readable();
    if ran.was_stopped {
        ChangesError::Stopped
    } else if is_a_lock(&output) {
        ChangesError::IndexLocked
    } else {
        ChangesError::Failed {
            output: RawText::new(output),
        }
    }
}

fn is_a_lock(output: &str) -> bool {
    output.contains("index.lock") && output.contains("File exists")
}

impl RepositoryChanges {
    pub(super) fn stage_files(&self, files: &[WorkspacePath], stop: &StopSwitch) -> Written<()> {
        let place = self.expect_place()?;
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
        let staged = self.staged(&place)?;
        refuse_conflicts(files, &staged)?;
        let index = place
            .repository
            .index_or_empty()
            .map_err(unreadable(Part::Index))?;
        let mut disk = Reader::of(&place, &index)?;
        let files: BTreeSet<BString> = files.iter().map(|path| place.full(path)).collect();
        let (hidden, files): (Vec<_>, Vec<_>) = files
            .iter()
            .partition(|path| disk.is_hidden_by_another_kind(path.as_bstr()));
        let mut arguments: Vec<OsString> = [
            "-c",
            "core.fsyncMethod=batch",
            "update-index",
            "--add",
            "--remove",
            "--replace",
            "--force-remove",
        ]
        .map(OsString::from)
        .into();
        let replaced: BTreeSet<&BString> = files.iter().copied().collect();
        let is_replaced = |path: &BString| {
            let ends = path.find_iter(b"/");
            ends.into_iter()
                .any(|end| replaced.contains(&BString::from(&path[..end])))
        };
        for path in hidden.into_iter().filter(|path| !is_replaced(path)) {
            let named = [b"./", path.as_slice()].concat();
            arguments.push(OsString::from_vec(named));
        }
        arguments.extend(["--no-force-remove", "-z", "--stdin"].map(OsString::from));
        let mut paths = Vec::new();
        for path in files {
            paths.extend(path.as_slice());
            paths.push(0);
        }
        self.write_index(&place, &arguments, &[], paths, stop, PATIENCE_WITH_A_LOCK)
    }

    pub(super) fn unstage_files(&self, files: &[WorkspacePath], stop: &StopSwitch) -> Written<()> {
        let place = self.expect_place()?;
        let staged = self.staged(&place)?;
        refuse_conflicts(files, &staged)?;
        let mut versions = BTreeMap::new();
        for path in files {
            let path = place.full(path);
            let source = staged.source_of(&path).cloned();
            for path in std::iter::once(path).chain(source) {
                if let Some(change) = staged.find(&path) {
                    versions.insert(path, change.before);
                }
            }
        }
        if versions.is_empty() {
            return Ok(());
        }
        self.put_in_index(&place, &versions, &[], stop, PATIENCE_WITH_A_LOCK)
    }

    pub(super) fn commit_checked(
        &self,
        message: &str,
        checked: &IndexId,
        stop: &StopSwitch,
    ) -> Written<NewCommit> {
        let place = self.expect_place()?;
        let repository = &place.repository;
        if let Some(operation) = operation(repository) {
            return Err(ChangesError::OperationInProgress(operation));
        }
        let index = repository.index_path();
        if index.with_extension("lock").symlink_metadata().is_ok() {
            return Err(ChangesError::IndexLocked);
        }
        let bench = Workbench::in_folder(repository.git_dir());
        fs::copy(&index, &bench.index).map_err(unreadable(Part::Index))?;
        let head = refs::head_commit(repository)?;
        let copy = read_index(repository, &bench.index)?;
        let tree_before = place.head_tree()?;
        let found = differences(repository, tree_before, &copy)?;
        let staged = Staged::of(&place, found);
        let private = private_files(&place, &copy, &staged);
        if staged.id(head.as_ref(), &private) != *checked {
            return Err(ChangesError::IndexMoved);
        }
        let index_for_git = place.named_for_git(&bench.index);
        let own_index = [("GIT_INDEX_FILE", index_for_git.as_os_str())];
        let outside: BTreeMap<_, _> = staged
            .outside
            .iter()
            .map(|change| (change.path.clone(), change.before))
            .collect();
        if !outside.is_empty() {
            self.put_in_index(&place, &outside, &own_index, stop, PATIENCE_WITH_A_LOCK)?;
        }
        let to_commit = read_index(repository, &bench.index)?;

        let variables = [
            ("GIT_INDEX_FILE", index_for_git.as_os_str()),
            ("GIT_TRACE2_EVENT", bench.trace.as_os_str()),
        ];
        self.check_the_repository_of_git(&place, stop)?;
        let ran = self.program.run(
            &place.worktree,
            &["commit", "--quiet", "--file=-"],
            &variables,
            message.as_bytes().to_vec(),
            stop,
        )?;
        let now = self.expect_place()?;
        let made = refs::head_commit(&now.repository)?.filter(|made| Some(made) != head.as_ref());
        let Some(made) = made else {
            return Err(why_not(&ran, &bench.trace));
        };
        let (tree, parent) = trees_of(&now.repository, made)?;
        let by_the_hook = differences(&now.repository, Some(tree), &to_commit)?;
        let is_ours = ran.status.success() || by_the_hook.is_empty();
        if !is_ours || parent != tree_before {
            return Err(why_not(&ran, &bench.trace));
        }
        let changed: BTreeMap<BString, (Option<Version>, Option<Version>)> = by_the_hook
            .into_iter()
            .map(|change| (change.path, (change.now, change.before)))
            .collect();
        Ok(NewCommit {
            id: commit_id(made),
            is_the_checked_index: changed.is_empty(),
            index_is_behind: !self.follow_the_hook(&now, &changed).unwrap_or(false),
        })
    }

    fn follow_the_hook(
        &self,
        place: &Place,
        changed: &BTreeMap<BString, (Option<Version>, Option<Version>)>,
    ) -> Written<bool> {
        if changed.is_empty() {
            return Ok(true);
        }
        let index = read_index(&place.repository, &place.repository.index_path())?;
        let entry_of = |path: &BString| index.entry_by_path(path.as_bstr()).and_then(Version::of);
        let is_followed = changed.iter().all(|(path, (committed_from, committed))| {
            let entry = entry_of(path);
            entry == *committed_from || entry == *committed
        });
        let versions: BTreeMap<BString, Option<Version>> = changed
            .iter()
            .filter(|(path, (committed_from, _))| entry_of(path) == *committed_from)
            .map(|(path, (_, committed))| (path.clone(), *committed))
            .collect();
        if versions.is_empty() {
            return Ok(is_followed);
        }
        let stop = StopSwitch::default();
        self.put_in_index(place, &versions, &[], &stop, PATIENCE_AFTER_A_COMMIT)?;
        Ok(is_followed)
    }

    fn staged(&self, place: &Place) -> Written<Staged> {
        let index = place
            .repository
            .index_or_empty()
            .map_err(unreadable(Part::Index))?;
        let found = differences(&place.repository, place.head_tree()?, &index)?;
        Ok(Staged::of(place, found))
    }

    fn put_in_index(
        &self,
        place: &Place,
        versions: &BTreeMap<BString, Option<Version>>,
        variables: &[(&str, &OsStr)],
        stop: &StopSwitch,
        patience: Duration,
    ) -> Written<()> {
        let zero = place.repository.object_hash().null();
        let lines = index_lines(versions, zero);
        let arguments = ["update-index", "--replace", "-z", "--index-info"];
        self.write_index(place, &arguments, variables, lines, stop, patience)
    }

    fn check_the_repository_of_git(&self, place: &Place, stop: &StopSwitch) -> Written<()> {
        let arguments = ["rev-parse", "--absolute-git-dir"];
        let ran = self
            .program
            .run(&place.worktree, &arguments, &[], Vec::new(), stop)?;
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

    fn write_index(
        &self,
        place: &Place,
        arguments: &[impl AsRef<OsStr>],
        variables: &[(&str, &OsStr)],
        input: Vec<u8>,
        stop: &StopSwitch,
        patience: Duration,
    ) -> Written<()> {
        self.check_the_repository_of_git(place, stop)?;
        let started = Instant::now();
        loop {
            let input = input.clone();
            let ran = self
                .program
                .run(&place.worktree, arguments, variables, input, stop)?;
            if ran.status.success() {
                if variables.is_empty() {
                    self.own_index.record(&place.repository.index_path());
                }
                return Ok(());
            }
            let error = failure(&ran);
            let is_worth_waiting = matches!(error, ChangesError::IndexLocked)
                && started.elapsed() < patience
                && !stop.is_stopped();
            if !is_worth_waiting {
                return Err(error);
            }
            std::thread::sleep(RETRY);
        }
    }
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
    let error = failure(ran);
    let ChangesError::Failed { output } = error else {
        return error;
    };
    let text = ran.readable();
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
