use std::sync::Arc;

use gpui_kit::{Context, Window, px, size};
use pirap_application::ports::{FoundFile, StoreError};
use pirap_application::session::{SessionError, WorkspaceSession};

use super::Desk;
use super::session::Inbox;
use super::sight::Sight;
use crate::model::{Leaving, Loss, document_name};

pub(super) struct Arrival {
    pub session: Arc<WorkspaceSession>,
    pub sight: Sight,
    pub found: Vec<FoundFile>,
    pub inbox: Inbox,
}

pub(super) enum Leave {
    ForAnotherWorkspace(Box<Arrival>),
    TheApp,
}

impl Desk {
    pub(super) fn arrive(&mut self, arrival: Arrival, window: &mut Window, cx: &mut Context<Self>) {
        match self.unwritten_drafts(cx) {
            Some(loses) => {
                let leave = Leave::ForAnotherWorkspace(Box::new(arrival));
                self.ask_to_leave(leave, loses, window, cx);
            }
            None => self.move_in(arrival, window, cx),
        }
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
        let loses = self.unwritten_drafts(cx).or_else(|| {
            let screen = self.shell.read(cx).environment.read(cx);
            let document = screen.text_without_a_name()?;
            let environment = document_name(document);
            Some(Loss::NoName { environment })
        });
        let Some(loses) = loses else {
            return true;
        };
        self.ask_to_leave(Leave::TheApp, loses, window, cx);
        false
    }

    pub(super) fn stay_here(&mut self, window: &mut Window, cx: &mut Context<Self>) {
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
            Some(Leave::TheApp) => window.remove_window(),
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

    fn unwritten_drafts(&mut self, cx: &mut Context<Self>) -> Option<Loss> {
        self.keep_the_last_edit(cx);
        let session = &self.open.as_ref()?.session;
        let error = session.flush().err()?;
        session.has_unwritten_drafts().then_some(match error {
            SessionError::Store(StoreError::DiskFull) => Loss::DiskFull,
            _ => Loss::NotWritten,
        })
    }

    fn ask_to_leave(
        &mut self,
        leave: Leave,
        loses: Loss,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let open = self.open.as_ref();
        let workspace = match &leave {
            Leave::ForAnotherWorkspace(_) => {
                open.map(|open| open.session.root().folder_name().into())
            }
            Leave::TheApp => None,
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

    fn move_in(&mut self, arrival: Arrival, window: &mut Window, cx: &mut Context<Self>) {
        self.chooser.chosen = None;
        self.start(arrival, window, cx);
        self.chooser.recent = self.recent();
        self.refresh_chooser(cx);
        if self.settings().window.is_none() {
            let (width, height) = crate::window::FULL;
            window.resize(size(px(width), px(height)));
        }
    }
}
