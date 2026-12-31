use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::time::Duration;

use pirap_domain::{
    BranchKey, BranchName, ChangeKind, ChangeList, ChangeSide, ChangedFile, Changes, CommitId,
    CommitInfo, ContentHash, DiffLine, Document, FileDiff, Head, Hunk, IndexId, LineDiff,
    Operation, RawText, SecretValue, Timestamp, WorkspacePath,
};

use super::{MemoryGit, lock};
use crate::ports::{
    ChangesError, CommitContent, CommitSource, CommittedFile, FileContent, GitChanges, GitError,
    GitReader, NewCommit, PrivateFile, StopSwitch,
};

pub struct MemoryChanges {
    git: Arc<MemoryGit>,
    inner: Mutex<Inner>,
    hook: Condvar,
}

#[derive(Default)]
struct Inner {
    files: BTreeMap<WorkspacePath, Versions>,
    documents: BTreeMap<String, Document>,
    diffs: BTreeMap<WorkspacePath, FileDiff>,
    kinds: BTreeMap<WorkspacePath, ChangeKind>,
    staged_outside: usize,
    ahead: Option<usize>,
    operation: Option<Operation>,
    failure: Option<ChangesError<RawText>>,
    unreadable: Option<GitError>,
    is_in_a_long_hook: bool,
    waits_for_the_hook: bool,
    after_next_commit: Option<Hook>,
    leaves_the_index_behind: bool,
    commits: Vec<String>,
    inits: usize,
    switches: Vec<BranchName>,
    reads: usize,
    next_read_hangs: bool,
    is_hanging: bool,
}

type Hook = Box<dyn FnOnce() + Send>;

#[derive(Clone, Default, PartialEq, Eq)]
struct Versions {
    committed: Option<String>,
    staged: Option<String>,
    on_disk: Option<String>,
}

impl Versions {
    fn on(&self, side: ChangeSide) -> (Option<&str>, Option<&str>) {
        let staged = self.staged.as_deref();
        match side {
            ChangeSide::Staged => (self.committed.as_deref(), staged),
            ChangeSide::Unstaged => (staged, self.on_disk.as_deref()),
        }
    }

    fn kind(&self, side: ChangeSide) -> Option<ChangeKind> {
        match self.on(side) {
            (before, after) if before == after => None,
            (None, _) => Some(ChangeKind::Added),
            (_, None) => Some(ChangeKind::Deleted),
            (Some(_), Some(_)) => Some(ChangeKind::Modified),
        }
    }
}

impl MemoryChanges {
    pub fn of(git: Arc<MemoryGit>) -> Self {
        Self {
            git,
            inner: Mutex::default(),
            hook: Condvar::new(),
        }
    }

    pub fn put_committed(&self, path: &str, text: &str) {
        let text = Some(text.to_owned());
        let versions = Versions {
            committed: text.clone(),
            staged: text.clone(),
            on_disk: text,
        };
        lock(&self.inner).files.insert(named(path), versions);
    }

    pub fn put_on_disk(&self, path: &str, text: Option<&str>) {
        let mut inner = lock(&self.inner);
        inner.files.entry(named(path)).or_default().on_disk = text.map(str::to_owned);
    }

    pub fn put_staged(&self, path: &str, text: Option<&str>) {
        let mut inner = lock(&self.inner);
        let versions = inner.files.entry(named(path)).or_default();
        versions.staged = text.map(str::to_owned);
        versions.on_disk.clone_from(&versions.staged);
    }

    pub fn read_as_a_document(&self, text: &str, document: Document) {
        lock(&self.inner)
            .documents
            .insert(text.to_owned(), document);
    }

    pub fn show_as(&self, path: &str, kind: ChangeKind) {
        lock(&self.inner).kinds.insert(named(path), kind);
    }

    pub fn set_diff(&self, path: &str, diff: FileDiff) {
        lock(&self.inner).diffs.insert(named(path), diff);
    }

    pub fn set_staged_outside(&self, files: usize) {
        lock(&self.inner).staged_outside = files;
    }

    pub fn set_ahead(&self, commits: Option<usize>) {
        lock(&self.inner).ahead = commits;
    }

    pub fn set_operation(&self, operation: Option<Operation>) {
        lock(&self.inner).operation = operation;
    }

    pub fn fail_next_write(&self, error: ChangesError<RawText>) {
        lock(&self.inner).failure = Some(error);
    }

    pub fn set_unreadable(&self, error: Option<GitError>) {
        lock(&self.inner).unreadable = error;
    }

    pub fn start_a_long_hook(&self) {
        lock(&self.inner).is_in_a_long_hook = true;
    }

    pub fn leave_the_index_behind(&self) {
        lock(&self.inner).leaves_the_index_behind = true;
    }

    pub fn waits_for_the_hook(&self) -> bool {
        lock(&self.inner).waits_for_the_hook
    }

    pub fn end_the_long_hook(&self) {
        lock(&self.inner).is_in_a_long_hook = false;
        self.hook.notify_all();
    }

    pub fn after_next_commit(&self, hook: impl FnOnce() + Send + 'static) {
        lock(&self.inner).after_next_commit = Some(Box::new(hook));
    }

    pub fn commit_messages(&self) -> Vec<String> {
        lock(&self.inner).commits.clone()
    }

    pub fn inits(&self) -> usize {
        lock(&self.inner).inits
    }

    pub fn switches(&self) -> Vec<BranchName> {
        lock(&self.inner).switches.clone()
    }

    pub fn hang_the_next_read(&self) {
        lock(&self.inner).next_read_hangs = true;
    }

    pub fn has_a_read_that_hangs(&self) -> bool {
        lock(&self.inner).is_hanging
    }

    pub fn end_the_read_that_hangs(&self) {
        lock(&self.inner).is_hanging = false;
        self.hook.notify_all();
    }

    pub fn reads(&self) -> usize {
        lock(&self.inner).reads
    }

    fn wait_for_the_hook(&self, stop: &StopSwitch) -> Result<(), ChangesError<RawText>> {
        const POLL: Duration = Duration::from_millis(5);
        let mut inner = lock(&self.inner);
        while inner.is_in_a_long_hook && !stop.is_stopped() {
            inner.waits_for_the_hook = true;
            let waited = self.hook.wait_timeout(inner, POLL);
            inner = waited.unwrap_or_else(PoisonError::into_inner).0;
        }
        inner.waits_for_the_hook = false;
        if let Some(failure) = inner.failure.take() {
            return Err(failure);
        }
        if stop.is_stopped() {
            return Err(ChangesError::Stopped);
        }
        Ok(())
    }

    fn check_repository(&self) -> Result<(), ChangesError<RawText>> {
        if self.git.head()?.branch == BranchKey::NoGit {
            return Err(ChangesError::NoRepository);
        }
        Ok(())
    }
}

fn named(path: &str) -> WorkspacePath {
    path.parse().expect("a test names a file of the workspace")
}

impl Inner {
    fn list(&self, side: ChangeSide) -> ChangeList {
        let files = self.files.iter().filter_map(|(path, versions)| {
            let kind = versions.kind(side)?;
            let is_listed = side == ChangeSide::Staged || !path.is_private();
            is_listed.then(|| ChangedFile {
                path: path.clone(),
                kind: self.kinds.get(path).cloned().unwrap_or(kind),
            })
        });
        ChangeList::of(files.collect())
    }

    fn index_id(&self) -> IndexId {
        let staged: String = self
            .files
            .iter()
            .filter(|(_, versions)| versions.kind(ChangeSide::Staged).is_some())
            .map(|(path, versions)| format!("{path}\0{:?}\0", versions.staged))
            .collect();
        IndexId::new(ContentHash::of(staged.as_bytes()))
    }

    fn content(&self, text: Option<&str>) -> FileContent {
        text.map_or(FileContent::Nothing, |text| FileContent::Text {
            text: SecretValue::new(text),
            document: self.documents.get(text).cloned().map(Box::new),
        })
    }
}

fn diff_of(before: Option<&str>, after: Option<&str>) -> FileDiff {
    if before == after {
        return FileDiff::Same;
    }
    let lines = |text: Option<&str>| -> Vec<String> {
        text.unwrap_or_default()
            .lines()
            .map(str::to_owned)
            .collect()
    };
    let (before, after) = (lines(before), lines(after));
    let (removed, added) = (before.len(), after.len());
    let removed_lines = (1..)
        .zip(before)
        .map(|(old, text)| DiffLine::Removed { old, text });
    let added_lines = (1..)
        .zip(after)
        .map(|(new, text)| DiffLine::Added { new, text });
    FileDiff::Lines(LineDiff {
        hunks: vec![Hunk {
            lines: removed_lines.chain(added_lines).collect(),
        }],
        added,
        removed,
        executable: None,
    })
}

impl GitChanges for MemoryChanges {
    fn read(&self) -> Result<Option<Changes>, GitError> {
        let head = self.git.head()?;
        let mut inner = lock(&self.inner);
        inner.reads += 1;
        if std::mem::take(&mut inner.next_read_hangs) {
            inner.is_hanging = true;
            while inner.is_hanging {
                let waited = self.hook.wait(inner);
                inner = waited.unwrap_or_else(PoisonError::into_inner);
            }
        }
        if let Some(error) = &inner.unreadable {
            return Err(error.clone());
        }
        if head.branch == BranchKey::NoGit {
            return Ok(None);
        }
        Ok(Some(Changes {
            last_commit: self.git.last_commit(),
            head,
            ahead: inner.ahead,
            operation: inner.operation,
            staged: inner.list(ChangeSide::Staged),
            staged_outside: inner.staged_outside,
            unstaged: inner.list(ChangeSide::Unstaged),
        }))
    }

    fn diff(&self, file: &WorkspacePath, side: ChangeSide) -> Result<FileDiff, GitError> {
        let inner = lock(&self.inner);
        if file.is_private() {
            return Ok(FileDiff::Private);
        }
        if let Some(diff) = inner.diffs.get(file) {
            return Ok(diff.clone());
        }
        let versions = inner.files.get(file).cloned().unwrap_or_default();
        let (before, after) = versions.on(side);
        Ok(diff_of(before, after))
    }

    fn read_content(
        &self,
        source: &CommitSource,
        visit: &mut dyn FnMut(CommittedFile),
    ) -> Result<CommitContent, ChangesError<RawText>> {
        self.check_repository()?;
        let inner = lock(&self.inner);
        let mut content = CommitContent {
            index: inner.index_id(),
            files: 0,
            private: Vec::new(),
            operation: inner.operation,
        };
        if matches!(source, CommitSource::Commit(_)) {
            return Ok(content);
        }
        for (path, versions) in &inner.files {
            let (before, now) = versions.on(ChangeSide::Staged);
            if path.is_private() && now.is_some() {
                content.private.push(PrivateFile {
                    path: path.clone(),
                    is_in_last_commit: before.is_some(),
                });
            }
            if before != now {
                content.files += 1;
                visit(CommittedFile {
                    path: path.clone(),
                    now: inner.content(now),
                    before: inner.content(before),
                });
            }
        }
        Ok(content)
    }

    fn worktree(&self) -> Option<PathBuf> {
        None
    }

    fn init(&self, stop: &StopSwitch) -> Result<(), ChangesError<RawText>> {
        lock(&self.inner).inits += 1;
        self.wait_for_the_hook(stop)?;
        if self.git.head()?.branch != BranchKey::NoGit {
            return Err(ChangesError::GitIsThere(".git".into()));
        }
        let main = "main".parse().expect("main is a name");
        self.git.switch_to(Head {
            branch: BranchKey::Named(main),
            commit: None,
        });
        Ok(())
    }

    fn switch(&self, branch: &BranchName, stop: &StopSwitch) -> Result<(), ChangesError<RawText>> {
        lock(&self.inner).switches.push(branch.clone());
        self.check_repository()?;
        self.wait_for_the_hook(stop)?;
        let branches = self.git.branches()?;
        let tip = branches.into_iter().find(|known| known.name == *branch);
        self.git.switch_to(Head {
            branch: BranchKey::Named(branch.clone()),
            commit: tip.map(|known| known.tip),
        });
        Ok(())
    }

    fn stage(
        &self,
        files: &[WorkspacePath],
        stop: &StopSwitch,
    ) -> Result<(), ChangesError<RawText>> {
        self.check_repository()?;
        self.wait_for_the_hook(stop)?;
        let mut inner = lock(&self.inner);
        let private = files.iter().filter(|path| path.is_private());
        let private: Vec<PrivateFile> = private
            .map(|path| PrivateFile {
                path: path.clone(),
                is_in_last_commit: false,
            })
            .collect();
        if !private.is_empty() {
            return Err(ChangesError::PrivateFiles(private));
        }
        let is_conflicted =
            |path: &&WorkspacePath| matches!(inner.kinds.get(*path), Some(ChangeKind::Conflicted));
        let conflicted: Vec<_> = files.iter().filter(is_conflicted).cloned().collect();
        if !conflicted.is_empty() {
            return Err(ChangesError::Conflicted(conflicted));
        }
        for path in files {
            if let Some(versions) = inner.files.get_mut(path) {
                versions.staged.clone_from(&versions.on_disk);
            }
        }
        Ok(())
    }

    fn unstage(
        &self,
        files: &[WorkspacePath],
        stop: &StopSwitch,
    ) -> Result<(), ChangesError<RawText>> {
        self.check_repository()?;
        self.wait_for_the_hook(stop)?;
        let mut inner = lock(&self.inner);
        for path in files {
            if let Some(versions) = inner.files.get_mut(path) {
                versions.staged.clone_from(&versions.committed);
            }
        }
        Ok(())
    }

    fn commit(
        &self,
        message: &str,
        checked: &IndexId,
        stop: &StopSwitch,
    ) -> Result<NewCommit, ChangesError<RawText>> {
        let checked_head = self.git.head()?;
        self.wait_for_the_hook(stop)?;
        let mut inner = lock(&self.inner);
        if inner.index_id() != *checked {
            return Err(ChangesError::IndexMoved);
        }
        for versions in inner.files.values_mut() {
            versions.committed.clone_from(&versions.staged);
        }
        inner.commits.push(message.to_owned());
        let number = inner.commits.len();
        let id = CommitId::parse(&format!("{number:040x}")).expect("40 hex digits are an id");
        inner.ahead = inner.ahead.map(|ahead| ahead + 1);
        let head = self.git.head()?;
        self.git.add_commit(CommitInfo {
            id: id.clone(),
            parents: head.commit.clone().into_iter().collect(),
            author: String::new(),
            committed_at: Timestamp::default(),
            summary: message.lines().next().unwrap_or_default().to_owned(),
            refs: Vec::new(),
        });
        let index_is_behind = inner.leaves_the_index_behind;
        let hook = inner.after_next_commit.take();
        drop(inner);
        if let Some(hook) = hook {
            hook();
        }
        if head != checked_head {
            return Err(ChangesError::HeadMoved {
                commit: id,
                index_is_behind: false,
            });
        }
        Ok(NewCommit {
            id,
            is_the_checked_index: !index_is_behind,
            index_is_behind,
        })
    }
}
