use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, Context, Div, div, px};
use pirap_components::{Button, ButtonKind, Modal, ModalKind, code, words};
use pirap_text::{Msg, digits};
use pirap_themes::tokens;

use super::EnvironmentScreen;
use crate::shared::Command;

const NAMES: f32 = 96.;

impl EnvironmentScreen {
    pub(super) fn delete_modal(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let deleting = self.model.deleting.clone()?;
        let focus = self.deleting.as_ref()?;
        let tokens = tokens(cx);
        let stem = deleting.document.file_stem().to_owned();
        let fate = if deleting.files.keeps_private_files {
            Msg::DeleteStays
        } else {
            Msg::DeleteGone
        };
        let file = |end: &str| div().child(code(format!("{stem}.{end}")));
        let mut facts: Vec<(Div, Msg)> = vec![(file("yaml"), Msg::DeleteFile)];
        if deleting.files.has_secrets {
            facts.push((file("secret"), fate.clone()));
        }
        if deleting.files.has_script_values {
            facts.push((file("local"), fate));
        }
        if deleting.edits > 0 {
            let count = digits(deleting.edits as u64);
            facts.push((
                div().child(words(Msg::DeleteDraft.text(cx))),
                Msg::DeleteDraftGone { count },
            ));
        }
        let facts = facts.into_iter().map(|(name, fate)| {
            div()
                .flex()
                .gap(px(14.))
                .child(name.min_w(px(NAMES)).flex_none().text_color(tokens.muted))
                .child(words(fate.text(cx)).flex_1().min_w_0())
        });
        let title = Msg::DeleteTitle {
            name: deleting.title.to_string(),
        };
        let command = Command::DeleteEnvironment(deleting.document);
        Some(
            Modal::new("delete-modal", title.text(cx), ModalKind::Question, focus)
                .about(words(Msg::DeleteAbout.text(cx)))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(6.))
                        .mb(px(14.))
                        .px(px(14.))
                        .py(px(10.))
                        .rounded(px(10.))
                        .border_1()
                        .border_color(tokens.line)
                        .bg(tokens.sunk)
                        .children(facts),
                )
                .space()
                .action(
                    Button::new("leave-delete", Msg::CommonCancel.text(cx))
                        .safe(focus)
                        .on_click(cx.listener(|screen, _, _, cx| {
                            screen.outbox.send(Command::LeaveDeletion, cx);
                        })),
                )
                .action(
                    Button::new("confirm-delete", Msg::DeleteGo.text(cx))
                        .kind(ButtonKind::Danger)
                        .on_click(cx.listener(move |screen, _, _, cx| {
                            screen.outbox.send(command.clone(), cx);
                        })),
                )
                .into_any_element(),
        )
    }
}
