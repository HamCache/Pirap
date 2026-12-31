use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App};

use crate::model::{Command, Leaving, Loss, Outbox};
use crate::parts::{Button, ButtonKind, Modal, ModalFocus, ModalKind, words};
use crate::text::Msg;

pub fn leave_modal(leaving: &Leaving, focus: &ModalFocus, outbox: &Outbox, cx: &App) -> AnyElement {
    let (title, go) = match &leaving.workspace {
        Some(name) => {
            let name = name.to_string();
            (Msg::LeaveWorkspace { name }, Msg::LeaveWorkspaceGo)
        }
        None => (Msg::LeaveApp, Msg::LeaveAppGo),
    };
    let about = match &leaving.loses {
        Loss::DiskFull => Msg::LeaveDiskFull,
        Loss::NotWritten => Msg::LeaveNotWritten,
        Loss::NoName { environment } => Msg::LeaveNoName {
            name: environment.to_string(),
        },
    };
    let (stay, leave) = (outbox.clone(), outbox.clone());
    Modal::new("leave-modal", title.text(cx), ModalKind::Question, focus)
        .about(words(about.text(cx)))
        .space()
        .action(
            Button::new("stay-here", Msg::LeaveStay.text(cx))
                .safe(focus)
                .on_click(move |_, _, cx| stay.send(Command::StayHere, cx)),
        )
        .action(
            Button::new("leave-anyway", go.text(cx))
                .kind(ButtonKind::Danger)
                .on_click(move |_, _, cx| leave.send(Command::LeaveAnyway, cx)),
        )
        .into_any_element()
}
