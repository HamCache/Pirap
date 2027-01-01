use std::sync::Arc;

use gpui_kit::{AppContext as _, Context, Window, px, size};
use pirap_application::ports::{FoundFile, StoreError};
use pirap_application::session::{SessionError, WorkspaceSession};

use crate::desk::Desk;
use crate::desk::session::Inbox;
use crate::desk::sight::Sight;
use crate::screens::git::desk::CommitEnd;
use crate::screens::git::model::GitPlace;
use crate::screens::leaving::model::{Leaving, Loss};
use crate::shared::variables::EditsVariables as _;

pub(crate) struct Arrival {
    pub session: Arc<WorkspaceSession>,
    pub sight: Sight,
    pub found: Vec<FoundFile>,
    pub inbox: Inbox,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Quitting {
    AfterTheCommit,
    WithoutTheCommit,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Asked {
    Drafts,
    Commit,
    Messages,
}

pub(crate) enum Leave {
    ForAnotherWorkspace(Box<Arrival>),
    TheApp(Asked),
}

enum Goal {
    Workspace { arrival: Box<Arrival>, choice: u64 },
    Quit,
}

#[derive(Default)]
pub(crate) struct Departure {
    goal: Option<Goal>,
    is_writing: bool,
}

impl Desk {
    pub(crate) fn arrive(&mut self, arrival: Arrival, window: &mut Window, cx: &mut Context<Self>) {
        if matches!(self.departure.goal, Some(Goal::Quit)) {
            Self::close_in_background(arrival.session, cx);
            self.refresh_chooser(cx);
            return;
        }
        self.give_up_the_goal(cx);
        if self.has_written_everything(window, cx) {
            self.move_in_or_ask(Box::new(arrival), None, window, cx);
            return;
        }
        self.chooser.is_busy = true;
        self.refresh_chooser(cx);
        let goal = Goal::Workspace {
            arrival: Box::new(arrival),
            choice: self.choice,
        };
        self.write_and_go(goal, window, cx);
    }

    fn keep_what_was_typed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.keep_the_last_edit(cx);
        let typed = self.shell.read(cx).request.read(cx).typed_and_not_left(cx);
        if let Some((place, change)) = typed {
            self.edit_request(&place, change, window, cx);
        }
    }

    fn has_written_everything(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        self.keep_what_was_typed(window, cx);
        let request = self.shell.read(cx).request.clone();
        let is_saving = request.update(cx, |screen, cx| {
            screen.leave_the_card(window, cx);
            screen.is_saving_from_the_card(cx)
        });
        let open = self.open.as_ref();
        !is_saving && open.is_none_or(|open| open.session.is_at_rest())
    }

    pub(crate) fn go_on_after_the_card(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let request = self.shell.read(cx).request.read(cx);
        if request.is_saving_from_the_card(cx) {
            return;
        }
        if let Some(goal) = self.departure.goal.take() {
            self.write_and_go(goal, window, cx);
        }
    }

    fn give_up_the_goal(&mut self, cx: &mut Context<Self>) {
        if let Some(Goal::Workspace { arrival, choice }) = self.departure.goal.take() {
            Self::close_in_background(arrival.session, cx);
            if choice == self.choice {
                self.chooser.is_busy = false;
                self.refresh_chooser(cx);
            }
        }
    }

    fn write_and_go(&mut self, goal: Goal, window: &mut Window, cx: &mut Context<Self>) {
        self.departure.goal = Some(goal);
        let Some(open) = self.open.as_ref().filter(|_| !self.departure.is_writing) else {
            return;
        };
        self.departure.is_writing = true;
        let session = open.session.clone();
        let left = session.clone();
        let writing = cx.background_spawn(async move { session.flush() });
        cx.spawn_in(window, async move |desk, cx| {
            let written = writing.await;
            let _ = desk.update_in(cx, |desk, window, cx| {
                desk.departure.is_writing = false;
                desk.go_on(&left, written, window, cx);
            });
        })
        .detach();
    }

    fn go_on(
        &mut self,
        left: &Arc<WorkspaceSession>,
        written: Result<(), SessionError>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let is_over = matches!(
            self.departure.goal,
            Some(Goal::Workspace { choice, .. }) if choice != self.choice
        );
        if is_over {
            self.give_up_the_goal(cx);
        }
        if self.waits_for_the_card() {
            return;
        }
        let Some(goal) = self.departure.goal.take() else {
            return;
        };
        self.keep_what_was_typed(window, cx);
        let mut loses = None;
        if let Some(open) = &self.open
            && open.session.has_unwritten_drafts()
        {
            match written {
                Err(error) if Arc::ptr_eq(&open.session, left) => loses = Some(loss_of(&error)),
                _ => return self.write_and_go(goal, window, cx),
            }
        }
        match goal {
            Goal::Workspace { arrival, .. } => {
                self.move_in_or_ask(arrival, loses, window, cx);
            }
            Goal::Quit => {
                if !self.is_waiting_for_the_commit()
                    && self.has_nothing_to_ask(None, loses, None, window, cx)
                {
                    window.remove_window();
                }
            }
        }
    }

    fn move_in_or_ask(
        &mut self,
        arrival: Box<Arrival>,
        unwritten: Option<Loss>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.chooser.is_busy = false;
        self.refresh_chooser(cx);
        match unwritten.or_else(|| self.text_of_the_page(cx)) {
            Some(loses) => {
                self.ask_to_leave(Leave::ForAnotherWorkspace(arrival), loses, window, cx);
            }
            None => self.move_in(*arrival, window, cx),
        }
    }

    pub(crate) fn close_what_was_not_entered(&mut self) {
        let waiting = match self.departure.goal.take() {
            Some(Goal::Workspace { arrival, .. }) => Some(arrival),
            Some(Goal::Quit) | None => None,
        };
        let asked = match self.leave.take() {
            Some(Leave::ForAnotherWorkspace(arrival)) => Some(arrival),
            Some(Leave::TheApp(_)) | None => None,
        };
        for arrival in waiting.into_iter().chain(asked) {
            let _ = arrival.session.close();
        }
    }

    pub(crate) fn leave_the_app(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.may_leave_the_app(window, cx) {
            window.remove_window();
        }
    }

    pub(crate) fn may_leave_the_app(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.is_waiting_for_the_commit() {
            return false;
        }
        self.give_up_the_goal(cx);
        if self.has_written_everything(window, cx) {
            return self.has_nothing_to_ask(None, None, None, window, cx);
        }
        if let Some(open) = &self.open {
            open.git.stop_the_switch();
        }
        self.write_and_go(Goal::Quit, window, cx);
        false
    }

    fn is_waiting_for_the_commit(&self) -> bool {
        self.quitting == Some(Quitting::WithoutTheCommit) && self.is_committing()
    }

    fn has_nothing_to_ask(
        &mut self,
        answered: Option<Asked>,
        unwritten: Option<Loss>,
        given_up: Option<&GitPlace>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let is_open = |asked| answered.is_none_or(|answered| answered < asked);
        let mut question = None;
        if is_open(Asked::Drafts) {
            let loses = unwritten.or_else(|| self.text_outside_the_drafts(cx));
            question = loses.map(|loses| (Asked::Drafts, loses));
        }
        if question.is_none() && is_open(Asked::Commit) && self.is_committing() {
            question = Some((Asked::Commit, Loss::RunningCommit));
        }
        if question.is_none() {
            let loses = self.lost_messages(given_up, cx);
            question = loses
                .filter(|_| is_open(Asked::Messages))
                .map(|loses| (Asked::Messages, loses));
        }
        let Some((asked, loses)) = question else {
            return true;
        };
        self.ask_to_leave(Leave::TheApp(asked), loses, window, cx);
        self.quitting = (asked == Asked::Commit).then_some(Quitting::AfterTheCommit);
        false
    }

    fn text_outside_the_drafts(&self, cx: &Context<Self>) -> Option<Loss> {
        let shell = self.shell.read(cx);
        let screen = shell.environment.read(cx);
        let typed = screen.text_without_a_name();
        let typed = typed.or_else(|| shell.request.read(cx).text_without_a_name());
        let without_a_name = typed.map(|document| Loss::NoName {
            environment: self.name_of(document).into(),
        });
        let unread = || {
            let document = shell.request.read(cx).document_of_a_refused_text(cx)?;
            Some(Loss::UnreadText {
                name: self.name_of(document).into(),
            })
        };
        without_a_name
            .or_else(unread)
            .or_else(|| screen.unused_name(cx).map(Loss::UnusedName))
            .or_else(|| self.text_of_the_page(cx))
    }

    fn text_of_the_page(&self, cx: &Context<Self>) -> Option<Loss> {
        let request = self.shell.read(cx).request.read(cx);
        request
            .name_of_an_unsaved_value(cx)
            .map(Loss::UnsavedValue)
            .or_else(|| request.unused_name(cx).map(Loss::UnusedName))
    }

    fn lost_messages(&self, given_up: Option<&GitPlace>, cx: &Context<Self>) -> Option<Loss> {
        let mut typed = self.shell.read(cx).git.read(cx).typed_messages(cx);
        typed.retain(|place| Some(place) != given_up);
        let first = typed.first()?;
        Some(Loss::CommitMessage {
            workspace: first.root.folder_name().into(),
            branch: first.branch.clone(),
            messages: typed.len(),
        })
    }

    pub(crate) fn leave_after_the_commit(
        &mut self,
        place: &GitPlace,
        end: CommitEnd,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.is_committing() {
            return;
        }
        let given_up = match self.quitting.take() {
            Some(Quitting::AfterTheCommit) => {
                self.end_the_question(window, cx);
                (end == CommitEnd::Made).then_some(None)
            }
            Some(Quitting::WithoutTheCommit) => (end == CommitEnd::NotMade).then_some(Some(place)),
            None => None,
        };
        if let Some(given_up) = given_up
            && self.has_nothing_to_ask(Some(Asked::Commit), None, given_up, window, cx)
        {
            window.remove_window();
        }
    }

    pub(crate) fn stay_here(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.quitting = None;
        if matches!(self.departure.goal, Some(Goal::Quit)) {
            self.departure.goal = None;
        }
        let leave = self.end_the_question(window, cx);
        if let Some(Leave::ForAnotherWorkspace(arrival)) = leave {
            Self::close_in_background(arrival.session, cx);
            self.leave_chooser(cx);
            self.list_recent(cx);
        }
        self.refresh_environment(window, cx);
    }

    pub(crate) fn leave_anyway(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.end_the_question(window, cx) {
            Some(Leave::ForAnotherWorkspace(arrival)) => self.move_in(*arrival, window, cx),
            Some(Leave::TheApp(Asked::Commit)) => {
                let dropped = self.drop_the_waiting_commit();
                self.git_runs.stop();
                self.quitting = Some(Quitting::WithoutTheCommit);
                if let Some(place) = dropped {
                    self.leave_after_the_commit(&place, CommitEnd::NotMade, window, cx);
                }
            }
            Some(Leave::TheApp(asked)) => {
                if self.has_nothing_to_ask(Some(asked), None, None, window, cx) {
                    window.remove_window();
                }
            }
            None => {}
        }
    }

    pub(crate) fn close_in_background(session: Arc<WorkspaceSession>, cx: &mut Context<Self>) {
        cx.background_executor()
            .spawn(async move {
                let _ = session.close();
            })
            .detach();
    }

    fn ask_to_leave(
        &mut self,
        leave: Leave,
        loses: Loss,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.quitting = None;
        let open = self.open.as_ref();
        let workspace = match &leave {
            Leave::ForAnotherWorkspace(_) => {
                open.map(|open| open.session.root().folder_name().into())
            }
            Leave::TheApp(_) => None,
        };
        if let Some(Leave::ForAnotherWorkspace(before)) = self.leave.replace(leave) {
            Self::close_in_background(before.session, cx);
        }
        let leaving = Leaving { workspace, loses };
        self.shell.update(cx, |shell, cx| {
            shell.ask_to_leave(Some(leaving), window, cx);
        });
    }

    fn end_the_question(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<Leave> {
        self.shell
            .update(cx, |shell, cx| shell.ask_to_leave(None, window, cx));
        self.leave.take()
    }

    fn quit_without_the_commit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.quitting.is_none() || self.is_committing() {
            return;
        }
        self.quitting = None;
        self.end_the_question(window, cx);
        if self.has_nothing_to_ask(Some(Asked::Commit), None, None, window, cx) {
            window.remove_window();
        }
    }

    fn move_in(&mut self, arrival: Arrival, window: &mut Window, cx: &mut Context<Self>) {
        self.chooser.chosen = None;
        let dropped = self.drop_the_waiting_commit();
        self.start(arrival, window, cx);
        if let Some(place) = dropped {
            self.tell_not_started(&place, cx);
            self.quit_without_the_commit(window, cx);
        }
        self.chooser.recent = self.recent(cx);
        self.refresh_chooser(cx);
        if self.settings().window.is_none() {
            let (width, height) = crate::window::FULL;
            window.resize(size(px(width), px(height)));
        }
    }
}

fn loss_of(error: &SessionError) -> Loss {
    match error {
        SessionError::Store(StoreError::DiskFull) => Loss::DiskFull,
        _ => Loss::NotWritten,
    }
}
