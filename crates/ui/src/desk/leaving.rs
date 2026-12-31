use std::sync::Arc;

use gpui_kit::{Context, Window, px, size};
use pirap_application::ports::{FoundFile, StoreError};
use pirap_application::session::{SessionError, WorkspaceSession};

use super::Desk;
use super::git::CommitEnd;
use super::session::Inbox;
use super::sight::Sight;
use crate::model::{GitPlace, Leaving, Loss, document_name};

pub(super) struct Arrival {
    pub session: Arc<WorkspaceSession>,
    pub sight: Sight,
    pub found: Vec<FoundFile>,
    pub inbox: Inbox,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Quitting {
    AfterTheCommit,
    WithoutTheCommit,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Asked {
    Drafts,
    Commit,
    Messages,
}

struct DiskIsBusy;

pub(super) enum Leave {
    ForAnotherWorkspace(Box<Arrival>),
    TheApp(Asked),
}

impl Desk {
    pub(super) fn arrive(&mut self, arrival: Arrival, window: &mut Window, cx: &mut Context<Self>) {
        match self.unwritten_drafts(cx) {
            Err(DiskIsBusy) => self.arrive_later(arrival, window, cx),
            Ok(Some(loses)) => {
                let leave = Leave::ForAnotherWorkspace(Box::new(arrival));
                self.ask_to_leave(leave, loses, window, cx);
            }
            Ok(None) => self.move_in(arrival, window, cx),
        }
    }

    fn arrive_later(&mut self, arrival: Arrival, window: &mut Window, cx: &mut Context<Self>) {
        let choice = self.choice;
        self.chooser.is_busy = true;
        self.refresh_chooser(cx);
        self.in_background(
            window,
            cx,
            |session| session.flush(),
            move |desk, _, window, cx| {
                if desk.choice == choice {
                    desk.chooser.is_busy = false;
                    desk.arrive(arrival, window, cx);
                } else {
                    Self::close_in_background(arrival.session, cx);
                }
            },
        );
    }

    fn leave_later(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(open) = self.open.as_mut().filter(|open| !open.is_leaving_later) else {
            return;
        };
        open.is_leaving_later = true;
        open.git.stop_the_switch();
        self.in_background(
            window,
            cx,
            |session| session.flush(),
            |desk, _, window, cx| {
                if let Some(open) = &mut desk.open {
                    open.is_leaving_later = false;
                }
                desk.leave_the_app(window, cx);
            },
        );
    }

    pub(super) fn leave_the_app(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.may_leave_the_app(window, cx) {
            window.remove_window();
        }
    }

    pub(super) fn may_leave_the_app(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.quitting == Some(Quitting::WithoutTheCommit) && self.is_committing() {
            return false;
        }
        self.has_nothing_to_ask(None, None, window, cx)
    }

    fn has_nothing_to_ask(
        &mut self,
        answered: Option<Asked>,
        given_up: Option<&GitPlace>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let is_open = |asked| answered.is_none_or(|answered| answered < asked);
        let mut question = None;
        if is_open(Asked::Drafts) {
            let Ok(loses) = self.lost_drafts(cx) else {
                self.leave_later(window, cx);
                return false;
            };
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

    fn lost_drafts(&mut self, cx: &mut Context<Self>) -> Result<Option<Loss>, DiskIsBusy> {
        let unwritten = self.unwritten_drafts(cx)?;
        Ok(unwritten.or_else(|| {
            let screen = self.shell.read(cx).environment.read(cx);
            let without_a_name = screen.text_without_a_name().map(|document| Loss::NoName {
                environment: document_name(document),
            });
            without_a_name.or_else(|| screen.unused_name(cx).map(Loss::UnusedName))
        }))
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

    pub(super) fn leave_after_the_commit(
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
            && self.has_nothing_to_ask(Some(Asked::Commit), given_up, window, cx)
        {
            window.remove_window();
        }
    }

    pub(super) fn stay_here(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.quitting = None;
        let leave = self.end_the_question(window, cx);
        if let Some(Leave::ForAnotherWorkspace(arrival)) = leave {
            Self::close_in_background(arrival.session, cx);
            self.leave_chooser(cx);
        }
        self.refresh_environment(window, cx);
    }

    pub(super) fn leave_anyway(&mut self, window: &mut Window, cx: &mut Context<Self>) {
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
                if self.has_nothing_to_ask(Some(asked), None, window, cx) {
                    window.remove_window();
                }
            }
            None => {}
        }
    }

    pub(super) fn close_in_background(session: Arc<WorkspaceSession>, cx: &mut Context<Self>) {
        cx.background_executor()
            .spawn(async move {
                let _ = session.close();
            })
            .detach();
    }

    fn unwritten_drafts(&mut self, cx: &mut Context<Self>) -> Result<Option<Loss>, DiskIsBusy> {
        self.keep_the_last_edit(cx);
        let Some(open) = &self.open else {
            return Ok(None);
        };
        let written = open.session.flush_without_waiting().ok_or(DiskIsBusy)?;
        let error = written
            .err()
            .filter(|_| open.session.has_unwritten_drafts());
        Ok(error.map(|error| match error {
            SessionError::Store(StoreError::DiskFull) => Loss::DiskFull,
            _ => Loss::NotWritten,
        }))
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
        if self.has_nothing_to_ask(Some(Asked::Commit), None, window, cx) {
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
        self.chooser.recent = self.recent();
        self.refresh_chooser(cx);
        if self.settings().window.is_none() {
            let (width, height) = crate::window::FULL;
            window.resize(size(px(width), px(height)));
        }
    }
}
