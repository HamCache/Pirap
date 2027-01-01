pub(crate) mod desk;
pub mod model;

use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App};
use pirap_components::{Button, ButtonKind, Modal, ModalFocus, ModalKind, words};
use pirap_text::{Msg, digits};

use crate::screens::branch_name;
use crate::screens::leaving::model::{Leaving, Loss};
use crate::shared::{Command, Outbox};

pub fn leave_modal(leaving: &Leaving, focus: &ModalFocus, outbox: &Outbox, cx: &App) -> AnyElement {
    let (title, go) = match (&leaving.workspace, &leaving.loses) {
        (_, Loss::RunningCommit) => (Msg::LeaveCommit, Msg::LeaveCommitGo),
        (_, Loss::CommitMessage { .. }) => (Msg::LeaveMessage, Msg::LeaveAppGo),
        (Some(name), _) => {
            let name = name.to_string();
            (Msg::LeaveWorkspace { name }, Msg::LeaveWorkspaceGo)
        }
        (None, _) => (Msg::LeaveApp, Msg::LeaveAppGo),
    };
    let about = match &leaving.loses {
        Loss::RunningCommit => Msg::LeaveCommitAbout,
        Loss::CommitMessage {
            workspace,
            branch,
            messages,
        } => Msg::LeaveMessageAbout {
            count: digits(*messages as u64),
            branch: branch_name(branch, cx).to_string(),
            name: workspace.to_string(),
        },
        Loss::DiskFull => Msg::LeaveDiskFull,
        Loss::NotWritten => Msg::LeaveNotWritten,
        Loss::NoName { environment } => Msg::LeaveNoName {
            name: environment.to_string(),
        },
        Loss::UnreadText { name } => Msg::LeaveUnreadText {
            name: name.to_string(),
        },
        Loss::UnusedName(name) => Msg::LeaveUnusedName {
            name: name.to_string(),
        },
        Loss::UnsavedValue(name) => Msg::LeaveUnsavedValue {
            name: name.to_string(),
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
