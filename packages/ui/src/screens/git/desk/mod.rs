mod trouble;

use std::collections::VecDeque;
use std::sync::Arc;
use std::time::Duration;

use gpui_kit::{AppContext as _, Context, Window};
use pirap_application::ports::{ChangesError, GitError, StopSwitch};
use pirap_application::session::{CommitOutcome, WorkspaceSession};
use pirap_components::Toast;
use pirap_domain::{
    BranchKey, BranchName, CannotConvert, ChangeKind as GitChangeKind, ChangeList, ChangeSide,
    Changes, CommitInfo, DiffLine, FileDiff, IndexId, LineDiff, Operation, WorkspacePath,
    WorkspaceRoot,
};
use pirap_text::{Msg, digits};

use crate::desk::Desk;
use crate::desk::running::Running;
use crate::desk::session::Open;
use crate::screens::git::model::{
    ChangeKind, ChangedFile, ChangedFiles, ChangesView, CommitTrouble, Diff, DiffRow, FileChoice,
    FilePath, GitModel, GitPlace, GitProblem, GitWork, LastCommit, Lines, OpenedFile, Side,
    SwitchTrouble,
};
use crate::screens::{GitTab, branch_name};
use crate::shared::Menu;
use trouble::{
    after_a_hook, busy, environment_of, of_a_switch, of_an_init, of_git, question, title,
    unfinished,
};

const SLOW_AFTER: Duration = Duration::from_secs(1);
const LATE_AFTER: Duration = Duration::from_secs(10);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Reading {
    #[default]
    Nothing,
    Now(u64),
    Late(u64),
}

struct Seen {
    branch: BranchKey,
    files: ChangedFiles,
    last_commit: Option<CommitInfo>,
    ahead: Option<usize>,
    operation: Option<Operation>,
    left_out: usize,
}

type Read = Result<Option<Seen>, GitError>;

struct Job {
    place: GitPlace,
    kind: JobKind,
}

impl Job {
    fn is_a_commit(&self) -> bool {
        matches!(self.kind, JobKind::Commit { .. })
    }

    fn is_a_move(&self) -> bool {
        matches!(self.kind, JobKind::Move { .. })
    }
}

enum JobKind {
    Move {
        from: Side,
        files: Vec<WorkspacePath>,
    },
    Commit {
        message: String,
        confirmed: Option<IndexId>,
    },
    Init,
    Switch(BranchName),
}

enum Done {
    Moved(Result<(), ChangesError>),
    Committed {
        outcome: Result<CommitOutcome, ChangesError>,
        now_at: BranchKey,
    },
    BranchMoved(BranchKey),
    Initialized(Result<(), ChangesError>),
    Switched(BranchName, Result<(), ChangesError>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CommitEnd {
    Made,
    MadeWithTrouble,
    NotMade,
}

struct Work {
    number: u64,
    kind: GitWork,
    run: Running,
}

#[derive(Default)]
pub(crate) struct GitDesk {
    seen: Option<Read>,
    reading: Reading,
    reads: u64,
    needs_reading: bool,
    opened: Option<FileChoice>,
    diff: Diff,
    asked: u64,
    work: Option<Work>,
    works: u64,
    waiting: VecDeque<Job>,
    trouble: Option<CommitTrouble>,
    holds_the_trouble: bool,
    question: Option<IndexId>,
    pub switch_trouble: Option<SwitchTrouble>,
}

fn side_of(side: Side) -> ChangeSide {
    match side {
        Side::Staged => ChangeSide::Staged,
        Side::Unstaged => ChangeSide::Unstaged,
    }
}

fn changed_files(list: &ChangeList) -> Vec<ChangedFile> {
    let file = |file: &pirap_domain::ChangedFile| {
        let (kind, renamed_from) = match &file.kind {
            GitChangeKind::Modified => (ChangeKind::Modified, None),
            GitChangeKind::Added => (ChangeKind::Added, None),
            GitChangeKind::Deleted => (ChangeKind::Deleted, None),
            GitChangeKind::Renamed { from } => (ChangeKind::Renamed, Some(from.into())),
            GitChangeKind::TypeChanged => (ChangeKind::TypeChanged, None),
            GitChangeKind::Conflicted => (ChangeKind::Conflicted, None),
            GitChangeKind::MaybeModified { .. } => (ChangeKind::MaybeModified, None),
        };
        ChangedFile {
            path: FilePath::from(&file.path),
            kind,
            renamed_from,
        }
    };
    list.files.iter().map(file).collect()
}

impl From<Changes> for Seen {
    fn from(changes: Changes) -> Self {
        let more = |list: &ChangeList| list.total.saturating_sub(list.files.len());
        let files = ChangedFiles::new(
            changed_files(&changes.staged),
            changed_files(&changes.unstaged),
        );
        Self {
            files: files.with_more(more(&changes.staged), more(&changes.unstaged)),
            branch: changes.head.branch,
            last_commit: changes.last_commit,
            ahead: changes.ahead,
            operation: changes.operation,
            left_out: changes.staged_outside,
        }
    }
}

fn rows_of(diff: LineDiff) -> Lines {
    let mut rows = Vec::new();
    let (mut old_before, mut new_before) = (0, 0);
    for hunk in diff.hunks {
        for (index, line) in hunk.lines.into_iter().enumerate() {
            let skipped = match &line {
                DiffLine::Context { old, .. } | DiffLine::Removed { old, .. } => {
                    old.saturating_sub(old_before + 1)
                }
                DiffLine::Added { new, .. } => new.saturating_sub(new_before + 1),
                DiffLine::NoNewlineAtEnd => 0,
            };
            if index == 0 && skipped > 0 {
                rows.push(DiffRow::Skipped { lines: skipped });
                old_before += skipped;
                new_before += skipped;
            }
            rows.push(match line {
                DiffLine::Context { old, new, text } => {
                    (old_before, new_before) = (old, new);
                    let text = text.into();
                    DiffRow::Same { old, new, text }
                }
                DiffLine::Removed { old, text } => {
                    old_before = old;
                    let text = text.into();
                    DiffRow::Removed { old, text }
                }
                DiffLine::Added { new, text } => {
                    new_before = new;
                    let text = text.into();
                    DiffRow::Added { new, text }
                }
                DiffLine::NoNewlineAtEnd => DiffRow::NoLineEnd,
            });
        }
    }
    Lines {
        added: diff.added,
        removed: diff.removed,
        executable: diff.executable,
        rows: rows.into(),
    }
}

fn read_diff(session: &WorkspaceSession, choice: &FileChoice) -> Diff {
    let Some(path) = choice.path.in_the_workspace() else {
        return Diff::Unreadable;
    };
    match session.diff(&path, side_of(choice.side)) {
        Ok(FileDiff::Lines(lines)) => Diff::Lines(rows_of(lines)),
        Ok(FileDiff::Same) => Diff::Lines(Lines::new(Vec::new())),
        Ok(FileDiff::Binary) => Diff::Binary,
        Ok(FileDiff::TooLarge { .. }) => Diff::TooLarge,
        Ok(FileDiff::NeedsFilter { filter }) => Diff::NeedsFilter(filter.into()),
        Ok(FileDiff::CannotConvert { reason }) => match reason {
            CannotConvert::LineEnds => Diff::CannotConvertLineEnds,
            CannotConvert::Encoding(encoding) => Diff::CannotConvertEncoding(encoding.into()),
        },
        Ok(FileDiff::Repository) => Diff::Repository,
        Ok(FileDiff::Private) => Diff::Private,
        Err(_) => Diff::Unreadable,
    }
}

fn run(session: &WorkspaceSession, job: &Job, stop: &StopSwitch) -> Done {
    match &job.kind {
        JobKind::Move { from, files } => Done::Moved(match from {
            Side::Staged => session.unstage(files, stop),
            Side::Unstaged => session.stage(files, stop),
        }),
        JobKind::Commit { message, confirmed } => {
            if let Ok(Some(changes)) = session.changes()
                && changes.head.branch != job.place.branch
            {
                return Done::BranchMoved(changes.head.branch);
            }
            Done::Committed {
                outcome: session.commit(message, confirmed.as_ref(), stop),
                now_at: session.current_branch(),
            }
        }
        JobKind::Init => Done::Initialized(session.init_git(stop)),
        JobKind::Switch(branch) => Done::Switched(branch.clone(), session.switch_to(branch, stop)),
    }
}

impl GitDesk {
    fn seen(&self) -> Option<&Seen> {
        match &self.seen {
            Some(Ok(seen)) => seen.as_ref(),
            Some(Err(_)) | None => None,
        }
    }

    pub fn not_committed(&self) -> usize {
        self.seen().map_or(0, |seen| seen.files.count())
    }

    pub fn work(&self) -> Option<GitWork> {
        let running = self.work.as_ref().map(|work| work.kind);
        match running {
            Some(GitWork::Moving) if self.is_committing() => {
                Some(GitWork::Committing { is_slow: false })
            }
            running => running,
        }
    }

    pub fn first_problem(&self) -> Option<GitProblem> {
        match &self.trouble {
            Some(CommitTrouble::Problems(problems)) => problems.first().cloned(),
            _ => None,
        }
    }

    fn is_moving_the_head(&self) -> bool {
        matches!(
            self.work(),
            Some(GitWork::Starting { .. } | GitWork::Switching { .. })
        )
    }

    pub fn stop_the_switch(&self) {
        let is_switching = |work: &&Work| matches!(work.kind, GitWork::Switching { .. });
        if let Some(work) = self.work.as_ref().filter(is_switching) {
            work.run.stop.stop();
        }
    }

    fn is_committing(&self) -> bool {
        self.waiting.iter().any(Job::is_a_commit)
            || (self.work.as_ref())
                .is_some_and(|work| matches!(work.kind, GitWork::Committing { .. }))
    }

    fn leave_the_place(&mut self) {
        self.opened = None;
        self.diff = Diff::Loading;
        self.asked += 1;
        let is_about_the_place =
            |trouble: &mut CommitTrouble| !matches!(trouble, CommitTrouble::HeadMoved { .. });
        self.trouble.take_if(is_about_the_place);
        self.question = None;
        self.waiting.retain(Job::is_a_commit);
    }

    pub fn follow(&mut self, branch: &BranchKey) {
        if self.seen().is_some_and(|seen| seen.branch != *branch) {
            self.seen = None;
            self.reading = Reading::Nothing;
            self.leave_the_place();
        }
    }

    fn see(&mut self, read: Read) {
        let staged = |desk: &Self| desk.seen().map(|seen| seen.files.paths(Side::Staged));
        let staged_before = staged(self);
        self.seen = Some(read);
        if self.question.is_some() && staged(self) != staged_before {
            self.question = None;
            self.trouble = None;
        }
        let is_there = |choice: &mut FileChoice| {
            let files = self.seen.as_ref().and_then(|read| read.as_ref().ok());
            let files = files.and_then(|seen| seen.as_ref()).map(|seen| &seen.files);
            files.is_some_and(|files| {
                let sides = [choice.side, choice.side.other()];
                (sides.iter()).any(|side| files.find(*side, &choice.path).is_some())
            })
        };
        if self.opened.take_if(|choice| !is_there(choice)).is_some() {
            self.diff = Diff::Loading;
            self.asked += 1;
        }
    }
}

impl Open {
    fn git_place(&self) -> GitPlace {
        let seen = self.git.seen().map(|seen| seen.branch.clone());
        GitPlace {
            root: self.session.root().clone(),
            branch: seen.unwrap_or_else(|| self.branch.clone()),
        }
    }

    fn git_model(&self) -> GitModel {
        let git = &self.git;
        let seen = git.seen();
        let view = match &git.seen {
            None => ChangesView::Loading,
            Some(Ok(None)) => ChangesView::NoRepository,
            Some(Ok(Some(_))) => ChangesView::Ready,
            Some(Err(_)) => ChangesView::Unreadable,
        };
        let last_commit = seen.and_then(|seen| seen.last_commit.as_ref());
        GitModel {
            place: Some(self.git_place()),
            view,
            files: seen.map(|seen| seen.files.clone()).unwrap_or_default(),
            drafts: self.environment.drafts().count(),
            left_out: seen.map_or(0, |seen| seen.left_out),
            opened: git.opened.clone().map(|choice| OpenedFile {
                choice,
                diff: git.diff.clone(),
            }),
            unfinished: seen.and_then(|seen| seen.operation).map(unfinished),
            trouble: git.trouble.clone(),
            last_commit: last_commit.map(|commit| LastCommit {
                id: commit.id.clone(),
                summary: commit.summary.clone().into(),
            }),
            not_pushed: seen.and_then(|seen| seen.ahead).unwrap_or(0),
            work: git.work(),
            is_late: matches!(git.reading, Reading::Late(_)),
        }
    }
}

impl Desk {
    fn is_showing_changes(&self, cx: &Context<Self>) -> bool {
        let shell = self.shell.read(cx);
        shell.menu() == Menu::Git || shell.branches.read(cx).is_open()
    }

    pub(crate) fn read_changes_again(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(open) = &mut self.open
            && let Reading::Late(_) = open.git.reading
        {
            open.git.reading = Reading::Nothing;
        }
        self.read_changes(window, cx);
        self.show_git(window, cx);
    }

    pub(crate) fn read_changes(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let is_wanted = self.is_showing_changes(cx);
        let Some(open) = &mut self.open else {
            return;
        };
        let git = &mut open.git;
        git.needs_reading = true;
        if git.reading != Reading::Nothing || !is_wanted {
            return;
        }
        git.needs_reading = false;
        git.reads += 1;
        let number = git.reads;
        git.reading = Reading::Now(number);
        git.asked += 1;
        let (asked, opened) = (git.asked, git.opened.clone());
        self.in_background(
            window,
            cx,
            move |session| {
                let read = session.changes().map(|changes| changes.map(Seen::from));
                (read, opened.map(|choice| read_diff(session, &choice)))
            },
            move |desk, (read, diff), window, cx| {
                let Some(open) = &mut desk.open else {
                    return;
                };
                if ![Reading::Now(number), Reading::Late(number)].contains(&open.git.reading) {
                    return;
                }
                let (place, count) = (open.git_place(), open.git.not_committed());
                let git = &mut open.git;
                git.reading = Reading::Nothing;
                if let Some(diff) = diff.filter(|_| git.asked == asked) {
                    git.diff = diff;
                }
                git.see(read);
                let needs_reading = git.needs_reading;
                if open.git_place() != place {
                    open.git.leave_the_place();
                }
                let has_another_count = open.git.not_committed() != count;
                desk.show_git(window, cx);
                if has_another_count {
                    desk.show_branches(cx);
                }
                if needs_reading {
                    desk.read_changes(window, cx);
                }
            },
        );
        self.watch_a_late_read(number, window, cx);
    }

    fn watch_a_late_read(&self, number: u64, window: &mut Window, cx: &mut Context<Self>) {
        self.after(LATE_AFTER, window, cx, move |desk, window, cx| {
            let git = desk.open.as_mut().map(|open| &mut open.git);
            if let Some(git) = git.filter(|git| git.reading == Reading::Now(number)) {
                git.reading = Reading::Late(number);
                desk.show_git(window, cx);
            }
        });
    }

    fn after(
        &self,
        time: Duration,
        window: &mut Window,
        cx: &mut Context<Self>,
        then: impl FnOnce(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) {
        let session = self.open.as_ref().map(|open| open.session.clone());
        cx.spawn_in(window, async move |desk, cx| {
            cx.background_executor().timer(time).await;
            let _ = desk.update_in(cx, |desk, window, cx| {
                let now = desk.open.as_ref().map(|open| &open.session);
                let is_same = now.zip(session.as_ref());
                if is_same.is_some_and(|(now, before)| Arc::ptr_eq(now, before)) {
                    then(desk, window, cx);
                }
            });
        })
        .detach();
    }

    pub(crate) fn show_git(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(open) = &self.open else {
            return;
        };
        let model = open.git_model();
        let screen = self.shell.read(cx).git.clone();
        screen.update(cx, |screen, cx| screen.set(model, window, cx));
    }

    fn git_at(&mut self, place: &GitPlace) -> Option<&mut GitDesk> {
        let open = self.open.as_mut()?;
        (open.git_place() == *place).then_some(&mut open.git)
    }

    pub(crate) fn show_change(
        &mut self,
        place: &GitPlace,
        choice: FileChoice,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(git) = self.git_at(place) else {
            return;
        };
        git.asked += 1;
        git.opened = Some(choice.clone());
        git.diff = Diff::Loading;
        let asked = git.asked;
        self.show_git(window, cx);
        self.in_background(
            window,
            cx,
            move |session| read_diff(session, &choice),
            move |desk, diff, window, cx| {
                let Some(open) = &mut desk.open else {
                    return;
                };
                if open.git.asked == asked {
                    open.git.diff = diff;
                    desk.show_git(window, cx);
                }
            },
        );
    }

    pub(crate) fn move_files(
        &mut self,
        place: GitPlace,
        from: Side,
        files: &[FilePath],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(git) = self.git_at(&place) else {
            return;
        };
        if git.is_committing() || git.is_moving_the_head() {
            git.trouble = Some(busy());
            self.show_git(window, cx);
            return;
        }
        let files = files.iter().filter_map(FilePath::in_the_workspace);
        let files = files.collect();
        let kind = JobKind::Move { from, files };
        git.waiting.push_back(Job { place, kind });
        self.work_on_git(window, cx);
    }

    pub(crate) fn commit(
        &mut self,
        place: GitPlace,
        message: String,
        is_confirmed: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(git) = self.git_at(&place) else {
            return;
        };
        if git.is_committing() {
            return;
        }
        if git.is_moving_the_head() {
            git.trouble = Some(busy());
            self.show_git(window, cx);
            return;
        }
        let confirmed = git.question.take().filter(|_| is_confirmed);
        let kind = JobKind::Commit { message, confirmed };
        git.waiting.push_back(Job { place, kind });
        self.work_on_git(window, cx);
        self.show_git(window, cx);
    }

    pub(crate) fn init_git(
        &mut self,
        root: &WorkspaceRoot,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.keep_the_last_edit(cx);
        let open = self.open.as_mut();
        let Some(open) = open.filter(|open| open.session.root() == root) else {
            return;
        };
        if open.git.work.is_none() {
            let (place, kind) = (open.git_place(), JobKind::Init);
            open.git.waiting.push_back(Job { place, kind });
            self.work_on_git(window, cx);
        }
    }

    pub(crate) fn switch_git(
        &mut self,
        root: &WorkspaceRoot,
        branch: BranchName,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.keep_the_last_edit(cx);
        let open = self.open.as_mut();
        let Some(open) = open.filter(|open| open.session.root() == root) else {
            return;
        };
        if open.git.is_moving_the_head() {
            return;
        }
        if open.git.work.is_some() {
            let problem = of_a_switch(&branch, ChangesError::Busy, cx);
            open.git.switch_trouble = Some(SwitchTrouble { branch, problem });
            self.show_branches(cx);
            return;
        }
        let (place, kind) = (open.git_place(), JobKind::Switch(branch));
        open.git.waiting.push_back(Job { place, kind });
        self.work_on_git(window, cx);
    }

    pub(crate) fn leave_switch_trouble(&mut self, cx: &mut Context<Self>) {
        let git = self.open.as_mut().map(|open| &mut open.git);
        if git.is_some_and(|git| git.switch_trouble.take().is_some()) {
            self.show_branches(cx);
        }
    }

    pub(crate) fn stop_git(&mut self) {
        let git = self.open.as_ref().map(|open| &open.git);
        if let Some(work) = git.and_then(|git| git.work.as_ref()) {
            work.run.stop.stop();
        }
    }

    fn work_on_git(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(open) = &mut self.open else {
            return;
        };
        if open.git.work.is_some() {
            return;
        }
        let Some(job) = open.git.waiting.pop_front() else {
            return;
        };
        let session = open.session.clone();
        let is_a_commit = job.is_a_commit();
        let running = self.git_runs.add(is_a_commit);
        let git = &mut open.git;
        git.works += 1;
        git.holds_the_trouble &= job.is_a_move();
        if !git.holds_the_trouble {
            git.trouble = None;
        }
        git.question = None;
        git.switch_trouble = None;
        let number = git.works;
        git.work = Some(Work {
            number,
            kind: match &job.kind {
                JobKind::Move { .. } => GitWork::Moving,
                JobKind::Commit { .. } => GitWork::Committing { is_slow: false },
                JobKind::Init => GitWork::Starting { is_slow: false },
                JobKind::Switch(_) => GitWork::Switching { is_slow: false },
            },
            run: running.clone(),
        });
        let asked = session.clone();
        let turn = running.clone();
        let working = cx.background_spawn(async move {
            let done = match turn.begin() {
                Some(_turn) => run(&session, &job, &turn.stop),
                None => Done::Moved(Err(ChangesError::Stopped)),
            };
            (done, job.place)
        });
        cx.spawn_in(window, async move |desk, cx| {
            let (done, place) = working.await;
            let _ = desk.update_in(cx, |desk, window, cx| {
                desk.git_runs.remove(&running);
                let end = desk.git_is_done(&asked, &place, done, window, cx);
                if is_a_commit {
                    desk.leave_after_the_commit(&place, end, window, cx);
                }
            });
        })
        .detach();
        self.watch_slow_work(number, window, cx);
        self.show_git(window, cx);
        self.show_branches(cx);
    }

    fn watch_slow_work(&self, number: u64, window: &mut Window, cx: &mut Context<Self>) {
        self.after(SLOW_AFTER, window, cx, move |desk, window, cx| {
            let work = desk.open.as_mut().and_then(|open| open.git.work.as_mut());
            if let Some(work) = work.filter(|work| work.number == number) {
                match &mut work.kind {
                    GitWork::Committing { is_slow }
                    | GitWork::Starting { is_slow }
                    | GitWork::Switching { is_slow } => *is_slow = true,
                    GitWork::Moving => return,
                }
                desk.show_git(window, cx);
                desk.show_branches(cx);
            }
        });
    }

    pub(crate) fn drop_the_waiting_commit(&mut self) -> Option<GitPlace> {
        let waiting = &mut self.open.as_mut()?.git.waiting;
        let commit = waiting.iter().position(Job::is_a_commit)?;
        waiting.remove(commit).map(|job| job.place)
    }

    pub(crate) fn tell_not_started(&self, place: &GitPlace, cx: &mut Context<Self>) {
        self.tell_of_git(Toast::Problem, Msg::GitNotStarted, place, cx);
    }

    pub(crate) fn is_committing(&self) -> bool {
        let open = self.open.as_ref();
        self.git_runs.has_a_commit() || open.is_some_and(|open| open.git.is_committing())
    }

    fn git_is_done(
        &mut self,
        session: &Arc<WorkspaceSession>,
        place: &GitPlace,
        done: Done,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> CommitEnd {
        let mut question_asked = None;
        let mut asks_about_the_message = false;
        let mut committed = None;
        let is_made = matches!(
            done,
            Done::Committed {
                outcome: Ok(CommitOutcome::Committed { .. }) | Err(ChangesError::HeadMoved { .. }),
                ..
            }
        );
        if is_made {
            let git = self.shell.read(cx).git.clone();
            git.update(cx, |git, cx| git.committed(place, window, cx));
        }
        let place = &self.follow_the_commit(session, place, &done);
        let has_not_moved = matches!(done, Done::Moved(Err(_)));
        let trouble = match done {
            Done::Moved(Ok(())) | Done::Initialized(Ok(())) => None,
            Done::Initialized(Err(error)) => Some(of_an_init(error)),
            Done::Switched(branch, done) => {
                self.switch_is_done(session, place, branch, done, window, cx);
                None
            }
            Done::Moved(Err(error))
            | Done::Committed {
                outcome: Err(error),
                ..
            } => Some(of_git(error)),
            Done::BranchMoved(branch) => {
                let branch = branch_name(&branch, cx).to_string();
                self.tell_of_git(Toast::Problem, Msg::GitBranchMoved { branch }, place, cx);
                self.read_changes(window, cx);
                None
            }
            Done::Committed {
                outcome: Ok(CommitOutcome::NeedsAnswer { index, secrets }),
                ..
            } => {
                question_asked = Some(index);
                asks_about_the_message = secrets.found.is_empty()
                    && secrets.too_large_to_search.is_empty()
                    && !secrets.in_message.is_empty();
                Some(question(&secrets))
            }
            Done::Committed {
                outcome:
                    Ok(CommitOutcome::Committed {
                        commit,
                        files,
                        changed_by_hook,
                    }),
                ..
            } => {
                committed = Some(Msg::GitCommitted {
                    count: digits(files as u64),
                    commit: commit.short().to_owned(),
                });
                changed_by_hook.map(|hook| after_a_hook(&hook, cx))
            }
        };
        let end = match trouble.as_ref().and_then(title) {
            _ if !is_made => CommitEnd::NotMade,
            Some(_) => CommitEnd::MadeWithTrouble,
            None => CommitEnd::Made,
        };
        if let Some(committed) = committed {
            let toast = if self.is_showing_changes_of(place, cx) {
                Toast::Committed
            } else {
                Toast::Done
            };
            self.tell_of_git(toast, committed, place, cx);
        }
        if let Some(title) = trouble.as_ref().and_then(title)
            && !self.is_showing_changes_of(place, cx)
            && !(place.branch == BranchKey::NoGit && self.is_showing_changes(cx))
        {
            self.tell_of_git(Toast::Problem, title, place, cx);
        }
        let open = self.open.as_mut();
        if let Some(open) = open.filter(|open| Arc::ptr_eq(&open.session, session)) {
            let is_here = open.git_place() == *place
                || matches!(trouble, Some(CommitTrouble::HeadMoved { .. }));
            let git = &mut open.git;
            git.work = None;
            if is_here {
                let held = git.trouble.take().filter(|_| git.holds_the_trouble);
                git.trouble = held.or(trouble);
                git.holds_the_trouble |= has_not_moved;
                git.question = question_asked;
            }
            let dropped = has_not_moved.then(|| self.drop_the_waiting_commit());
            if let Some(open) = &mut self.open {
                open.git.holds_the_trouble &= !open.git.waiting.is_empty();
            }
            self.show_git(window, cx);
            self.show_branches(cx);
            self.work_on_git(window, cx);
            if let Some(place) = dropped.flatten() {
                self.leave_after_the_commit(&place, CommitEnd::NotMade, window, cx);
            }
        }
        let shell = self.shell.read(cx);
        if asks_about_the_message
            && self.is_showing_changes_of(place, cx)
            && !shell.has_modal(cx)
            && !shell.is_choosing()
        {
            let git = shell.git.clone();
            git.update(cx, |git, cx| git.focus_the_message(window, cx));
        }
        end
    }

    fn follow_the_commit(
        &mut self,
        session: &Arc<WorkspaceSession>,
        place: &GitPlace,
        done: &Done,
    ) -> GitPlace {
        let open = self.open.as_mut();
        if let Some(open) = open.filter(|open| Arc::ptr_eq(&open.session, session))
            && let Done::Committed { now_at, .. } = done
            && let (BranchKey::Detached(_), BranchKey::Detached(_)) = (&place.branch, now_at)
        {
            let now = open.git_place().branch;
            if now == place.branch || now == *now_at {
                open.git.follow(now_at);
                open.branch = now_at.clone();
                return open.git_place();
            }
        }
        place.clone()
    }

    fn switch_is_done(
        &mut self,
        session: &Arc<WorkspaceSession>,
        place: &GitPlace,
        branch: BranchName,
        done: Result<(), ChangesError>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let panel = self.shell.read(cx).branches.clone();
        let open = self.open.as_mut();
        let open = open.filter(|open| Arc::ptr_eq(&open.session, session));
        match (done, open) {
            (Ok(()), None) => {}
            (Ok(()), Some(_)) => panel.update(cx, |panel, cx| panel.close(window, cx)),
            (Err(error), open) => {
                let problem = of_a_switch(&branch, error, cx);
                match open.filter(|_| panel.read(cx).is_open()) {
                    Some(open) => {
                        open.git.switch_trouble = Some(SwitchTrouble { branch, problem });
                    }
                    None => self.tell_of_git(Toast::Problem, problem.title, place, cx),
                }
            }
        }
    }

    fn is_showing_changes_of(&self, place: &GitPlace, cx: &Context<Self>) -> bool {
        let shell = self.shell.read(cx);
        shell.menu() == Menu::Git
            && shell.git.read(cx).tab() == GitTab::Changes
            && (self.open.as_ref()).is_some_and(|open| open.git_place() == *place)
    }

    fn tell_of_git(
        &self,
        toast: fn(Msg) -> Toast,
        message: Msg,
        place: &GitPlace,
        cx: &mut Context<Self>,
    ) {
        let open = self.open.as_ref();
        let is_here = open.is_some_and(|open| *open.session.root() == place.root);
        let message = if is_here {
            message
        } else {
            Msg::GitInWorkspace {
                name: place.root.folder_name().to_owned(),
                about: message.text(cx).to_string(),
            }
        };
        self.toast(toast(message), cx);
    }

    pub(crate) fn open_draft(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let open = self.open.as_ref();
        if let Some(document) = open.and_then(|open| open.environment.drafts().next()) {
            self.go_to_environment(document, window, cx);
        }
    }

    pub(crate) fn open_changed_environment(
        &mut self,
        file: &FilePath,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let path = file.in_the_workspace();
        if let Some(document) = path.as_ref().and_then(environment_of) {
            self.go_to_environment(document, window, cx);
        }
    }

    fn go_to_environment(
        &mut self,
        document: pirap_domain::DocPath,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.shell
            .update(cx, |shell, cx| shell.show(Menu::Environment, cx));
        self.show_environment(document, window, cx);
    }
}

#[cfg(test)]
mod tests {
    use pirap_domain::Hunk;

    use super::*;

    fn same(old: u32, new: u32) -> DiffLine {
        let text = "same".to_owned();
        DiffLine::Context { old, new, text }
    }

    fn removed(old: u32) -> DiffLine {
        let text = "old".to_owned();
        DiffLine::Removed { old, text }
    }

    fn added(new: u32) -> DiffLine {
        let text = "new".to_owned();
        DiffLine::Added { new, text }
    }

    fn rows(hunks: Vec<Vec<DiffLine>>) -> Vec<String> {
        let hunks = hunks.into_iter().map(|lines| Hunk { lines }).collect();
        let diff = LineDiff {
            hunks,
            ..LineDiff::default()
        };
        let row = |row: &DiffRow| match row {
            DiffRow::Same { old, new, .. } => format!("{old} {new}"),
            DiffRow::Removed { old, .. } => format!("-{old}"),
            DiffRow::Added { new, .. } => format!("+{new}"),
            DiffRow::Skipped { lines } => format!("skip {lines}"),
            DiffRow::NoLineEnd => "no end".to_owned(),
        };
        rows_of(diff).rows.iter().map(row).collect()
    }

    #[test]
    fn the_lines_between_the_parts_of_a_diff_are_counted() {
        let first = vec![same(5, 5), removed(6), added(6), added(7), same(7, 8)];
        let second = vec![same(20, 21), removed(21)];
        let shown = rows(vec![first, second]);
        let expected = [
            "skip 4", "5 5", "-6", "+6", "+7", "7 8", "skip 12", "20 21", "-21",
        ];
        assert_eq!(shown, expected);
    }

    #[test]
    fn a_diff_without_context_still_counts() {
        assert_eq!(rows(vec![vec![added(1)]]), ["+1"]);
        let two = vec![vec![removed(3), added(3)], vec![added(9)]];
        assert_eq!(rows(two), ["skip 2", "-3", "+3", "skip 5", "+9"]);
        let one_side = vec![vec![added(3)], vec![removed(9)], vec![added(20)]];
        let expected = ["skip 2", "+3", "skip 6", "-9", "skip 10", "+20"];
        assert_eq!(rows(one_side), expected);
        let end = vec![vec![removed(1), DiffLine::NoNewlineAtEnd, added(1)]];
        assert_eq!(rows(end), ["-1", "no end", "+1"]);
    }
}
