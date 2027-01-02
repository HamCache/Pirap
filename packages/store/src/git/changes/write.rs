use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File};
use std::io::{self, ErrorKind};
use std::os::unix::fs::MetadataExt;
use std::path::Path;
use std::time::Duration;

use gix::bstr::{BStr, BString, ByteSlice};
use gix::index::entry::{Flags, Stage};
use gix::index::{Entry, State};
use gix::{ObjectId, Repository};
use pirap_application::ports::{ChangesError, GitError, NewCommit, PrivateFile, StopSwitch};
use pirap_domain::{IndexId, RawText, WorkspacePath};

use super::index_lock::IndexLock;
use super::our_commit::{Evidence, HeadLog, has_the_same_author};
use super::place::{Place, path_of};
use super::run::Ran;
use super::staged::{Version, differences};
use super::trace::{Culprit, culprit};
use super::workbench::Workbench;
use super::worktree::Reader;
use super::{
    Part, RepositoryChanges, Staged, commit_id, operation, private_files, refs, unreadable,
};

const PATIENCE_WITH_A_LOCK: Duration = Duration::from_secs(1);
const PATIENCE_AFTER_A_COMMIT: Duration = Duration::from_secs(5);

const AFTER_COMMIT: &str = "PIRAP_AFTER_COMMIT";

type Written<T> = Result<T, ChangesError<RawText>>;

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

fn hook_that_waits_for_the_lock() -> String {
    let pirap = std::process::id();
    format!(
        "hook.pirap-index-lock.command=\
         case \"$GIT_TRACE2_PARENT_SID\" in \"\"|*/*) exit 0;; esac; \
         (: > \"${AFTER_COMMIT}\") 2>/dev/null || exit 0; \
         while [ -e \"${AFTER_COMMIT}\" ] && kill -0 {pirap} 2>/dev/null; \
         do /bin/sleep 0.01; done; exit 0"
    )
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
            (AFTER_COMMIT, work.bench.after_commit.as_os_str()),
        ];
        let moved = |place: &Place| {
            let now = refs::head_commit(&place.repository).ok().flatten();
            let now = now.filter(|now| Some(*now) != head)?;
            let is_on_the_branch = refs::branch_of_the_head(&place.repository)
                .is_ok_and(|on_the_way| on_the_way == branch);
            Some((now, is_on_the_branch))
        };
        let log = HeadLog::from_now_on(repository);
        let mut moved_to = None;
        let mut traced = 0;
        let mut look_at_the_head = || {
            let is_git_waiting = work.bench.after_commit.symlink_metadata().is_ok();
            let size = work.bench.trace.metadata().map_or(0, |trace| trace.len());
            let has_news = size != std::mem::replace(&mut traced, size) || is_git_waiting;
            if work.lock.is_held() && has_news {
                moved_to = moved(&work.place);
                if moved_to.is_some() {
                    work.lock.release();
                }
            }
            if is_git_waiting {
                let _ = fs::remove_file(&work.bench.after_commit);
            }
        };
        let hook = hook_that_waits_for_the_lock();
        let arguments = [
            "-c",
            "hook.pirap-index-lock.event=post-commit",
            "-c",
            &hook,
            "commit",
            "--file=-",
        ];
        let ran = self.program.run(
            &work.place.worktree,
            &arguments,
            &variables,
            message.as_bytes().to_vec(),
            stop,
            &mut look_at_the_head,
        );
        let moved_to = moved_to.or_else(|| moved(&work.place));
        work.lock.release();
        let ran = ran?;
        let now = self.expect_place()?;
        let newest = refs::head_commit(&now.repository)?;
        let commits = commits_since(&now.repository, newest, head)?;
        let evidence = Evidence {
            ran: &ran,
            trace: &work.bench.trace,
            log: &log,
            head,
            oldest: commits.last().copied(),
        };
        let is_as_checked = |commit: ObjectId| {
            let (tree, _) = trees_of(&now.repository, commit)?;
            let differences = differences(&now.repository, Some(tree), &to_commit)?;
            Ok::<_, GitError>(differences.is_empty())
        };
        let mut ours = evidence.commit(&now.repository);
        if let Some(oldest) = commits.last()
            && ours.is_none()
            && !evidence.is_a_refusal()
            && is_as_checked(*oldest)?
        {
            ours = Some(*oldest);
        }
        if ours.is_none() && moved_to.is_none() {
            return Err(why_not(&ran, &work.bench.trace));
        }
        let copy = LeftByTheHook {
            before: &to_commit,
            real_before: outside.is_empty().then_some(&index),
        };
        let is_followed = self.follow_the_hook(&work, &copy).unwrap_or(false);
        let made = ours.map(|ours| match log.after_amends(ours) {
            same if same == ours && log.is_not_kept() => {
                let oldest = commits.last().copied();
                let amended =
                    oldest.filter(|oldest| has_the_same_author(&now.repository, ours, *oldest));
                amended.unwrap_or(ours)
            }
            amended => amended,
        });
        let is_on_the_branch = moved_to.is_none_or(|(_, is_on_the_branch)| is_on_the_branch);
        if let Some(made) = made.filter(|made| is_on_the_branch && commits.last() == Some(made)) {
            return Ok(NewCommit {
                id: commit_id(made),
                is_the_checked_index: is_as_checked(made)?,
                index_is_behind: !is_followed,
            });
        }
        let moved_to = moved_to.filter(|_| !evidence.is_a_refusal());
        let commit = ours.or(moved_to.map(|(commit, _)| commit));
        Err(commit.map_or_else(
            || why_not(&ran, &work.bench.trace),
            |commit| ChangesError::HeadMoved {
                commit: commit_id(commit),
                index_is_behind: !is_followed,
            },
        ))
    }

    fn follow_the_hook(&self, commit: &Work, copy: &LeftByTheHook<'_>) -> Written<bool> {
        if commit.bench.index.symlink_metadata().is_err() {
            return Ok(false);
        }
        let after = commit.index_of_the_work()?;
        if has_the_same_entries(copy.before, &after) {
            return Ok(true);
        }
        let stop = StopSwitch::default();
        let work = self.start_work(&stop, PATIENCE_AFTER_A_COMMIT)?;
        let index = work.index_of_the_work()?;
        let is_untouched = |before| has_the_same_entries(before, &index);
        if copy.real_before.is_some_and(is_untouched) {
            fs::rename(&commit.bench.index, &work.bench.index).map_err(unreadable(Part::Index))?;
            self.finish(work, &stop)?;
            return Ok(true);
        }
        let Some(changed) = changed_between(copy.before, &after) else {
            return Ok(false);
        };
        let entry_of = |path: &BString| index.entry_by_path(path.as_bstr()).and_then(Version::of);
        let is_followed = changed.iter().all(|(path, (before, after))| {
            let entry = entry_of(path);
            entry == *before || entry == *after
        });
        let versions = changed
            .iter()
            .filter(|(path, (before, _))| entry_of(path) == *before)
            .map(|(path, (_, after))| (path.clone(), *after))
            .collect();
        self.put_in_the_work(&work, &versions, &stop)?;
        self.finish(work, &stop)?;
        Ok(is_followed)
    }

    fn start_work(&self, stop: &StopSwitch, patience: Duration) -> Written<Work> {
        let place = self.place()?.ok_or(ChangesError::NoRepository)?;
        self.check_the_repository_of_git(&place, stop)?;
        let bench = Workbench::in_folder(place.repository.git_dir());
        let bench = bench.map_err(unreadable(Part::Index))?;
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

struct LeftByTheHook<'a> {
    before: &'a State,
    real_before: Option<&'a State>,
}

fn has_the_same_entries(a: &State, b: &State) -> bool {
    let kept = Flags::INTENT_TO_ADD | Flags::SKIP_WORKTREE | Flags::ASSUME_VALID;
    let is_same = |(one, other): (&Entry, &Entry)| {
        one.path(a) == other.path(b)
            && (one.mode, one.id, one.stage()) == (other.mode, other.id, other.stage())
            && one.flags & kept == other.flags & kept
    };
    a.entries().len() == b.entries().len() && a.entries().iter().zip(b.entries()).all(is_same)
}

fn changed_between(before: &State, after: &State) -> Option<Changed> {
    let (before, after) = (versions_in(before)?, versions_in(after)?);
    let paths: BTreeSet<&BStr> = before.keys().chain(after.keys()).copied().collect();
    let mut changed = Changed::new();
    for path in paths {
        let versions = (before.get(path).copied(), after.get(path).copied());
        let is_a_folder = |version: Option<Version>| version.is_some_and(|v| v.mode.is_sparse());
        if versions.0 == versions.1 {
            continue;
        }
        if is_a_folder(versions.0) || is_a_folder(versions.1) {
            return None;
        }
        changed.insert(path.to_owned(), versions);
    }
    Some(changed)
}

fn versions_in(index: &State) -> Option<BTreeMap<&BStr, Version>> {
    let entries = index.entries();
    let has_no_conflict = entries
        .iter()
        .all(|entry| entry.stage() == Stage::Unconflicted);
    has_no_conflict.then(|| {
        let versions = entries.iter();
        versions
            .filter_map(|entry| Some((entry.path(index), Version::of(entry)?)))
            .collect()
    })
}

fn copy_with_its_time(from: &Path, to: &Path) -> io::Result<()> {
    let written = from.metadata()?.modified()?;
    fs::copy(from, to)?;
    File::options().write(true).open(to)?.set_modified(written)
}

fn commits_since(
    repository: &Repository,
    newest: Option<ObjectId>,
    before: Option<ObjectId>,
) -> Result<Vec<ObjectId>, GitError> {
    const MOST_COMMITS_OF_A_HOOK: usize = 100;

    let mut commits = Vec::new();
    let mut next = newest;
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
