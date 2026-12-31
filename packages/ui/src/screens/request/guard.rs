use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, Context, div, px};
use pirap_components::{
    Button, ButtonKind, Check, IconButton, Modal, ModalKind, code, rich, words,
};
use pirap_icons::Icon;
use pirap_text::{Msg, digits};
use pirap_themes::tokens;

use super::RequestScreen;
use super::model::{GuardAnswer, GuardedField, RequestCommand, RequestGuard};
use super::questions::Asking;

const HIDDEN: &str = "••••••••••••";

impl RequestScreen {
    fn guarded(
        &self,
        index: usize,
        field: &GuardedField,
        asking: &Asking,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let tokens = tokens(cx);
        let name = field.place.to_string();
        let is_kept = asking.not_secret.contains(&index);
        let is_open = asking.revealed.contains(&index);
        let (icon, label) = if is_open {
            (Icon::EyeOff, Msg::EnvironmentHide { name: name.clone() })
        } else {
            (Icon::Eye, Msg::EnvironmentShow { name: name.clone() })
        };
        let value = if is_open {
            field.value.expose().to_owned()
        } else {
            HIDDEN.to_owned()
        };
        let fate = if is_kept {
            Some(words(Msg::GuardKept.text(cx)).text_color(tokens.muted))
        } else if field.can_be_moved {
            None
        } else {
            Some(words(Msg::GuardByHand.text(cx)).text_color(tokens.amber))
        };
        let screen = cx.entity();
        div()
            .flex()
            .items_center()
            .gap(px(16.))
            .px(px(14.))
            .py(px(11.))
            .when(index > 0, |row| row.border_t_1().border_color(tokens.line))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(rich(&Msg::RequestGuardPlace { name: name.clone() }, cx))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            .min_h(px(26.))
                            .child(code(value).min_w_0().truncate())
                            .child(
                                IconButton::new(("reveal-guarded", index), icon, label.text(cx))
                                    .on(is_open)
                                    .on_click(cx.listener(move |screen, _, _, cx| {
                                        if let Some(asking) = &mut screen.asking
                                            && !asking.revealed.remove(&index)
                                        {
                                            asking.revealed.insert(index);
                                        }
                                        cx.notify();
                                    })),
                            )
                            .children(fate),
                    ),
            )
            .child(
                Check::new(
                    ("not-secret", index),
                    Msg::GuardNotSecretName { name }.text(cx),
                    is_kept,
                    move |is_on, _, cx| {
                        screen.update(cx, |screen, cx| {
                            if let Some(asking) = &mut screen.asking {
                                if is_on {
                                    asking.not_secret.insert(index);
                                } else {
                                    asking.not_secret.remove(&index);
                                }
                            }
                            cx.notify();
                        });
                    },
                )
                .text(Msg::GuardNotSecret.text(cx)),
            )
            .into_any_element()
    }

    pub(super) fn guard(
        &self,
        guard: &RequestGuard,
        asking: &Asking,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let tokens = tokens(cx);
        let count = guard.values.len();
        let is_kept = |index: usize| asking.not_secret.contains(&index);
        let moved = (0..count).filter(|index| !is_kept(*index)).count();
        let is_settled = (guard.values.iter().enumerate())
            .all(|(index, value)| value.can_be_moved || is_kept(index));
        let answer = |answer| RequestCommand::AnswerGuard {
            path: guard.path.clone(),
            answer,
        };
        let as_it_is = answer(GuardAnswer::SaveAsItIs);
        let decided = answer(GuardAnswer::Move {
            not_secret: (0..count).filter(|index| is_kept(*index)).collect(),
        });
        let go = if moved == 0 {
            Msg::CommonSave
        } else {
            Msg::RequestGuardGo {
                count: digits(moved as u64),
            }
        };
        let rows: Vec<AnyElement> = (guard.values.iter().enumerate())
            .map(|(index, field)| self.guarded(index, field, asking, cx))
            .collect();
        let about = Msg::RequestGuardAbout {
            count: digits(count as u64),
            file: guard.file.to_string(),
        };
        let moves = Msg::RequestGuardMoves {
            group: guard.group.to_string(),
        };
        let modal = Modal::new(
            "guard",
            Msg::GuardTitle.text(cx),
            ModalKind::Question,
            &asking.focus,
        )
        .wide()
        .about(rich(&about, cx))
        .child(
            div()
                .id("guarded")
                .flex_shrink(1.)
                .min_h(px(70.))
                .max_h(px(280.))
                .overflow_y_scroll()
                .rounded(px(10.))
                .border_1()
                .border_color(tokens.line)
                .bg(tokens.sunk)
                .children(rows),
        )
        .child(words(moves.text(cx)).my(px(12.)).text_color(tokens.muted));
        let modal = if moved == 0 {
            modal
        } else {
            modal.action(
                Button::new("save-as-it-is", Msg::GuardAsIs.text(cx))
                    .kind(ButtonKind::Danger)
                    .on_click(cx.listener(move |screen, _, _, cx| {
                        screen.send(as_it_is.clone(), cx);
                    })),
            )
        };
        modal
            .space()
            .action(
                Button::new("leave-guard", Msg::CommonCancel.text(cx)).on_click(
                    cx.listener(|screen, _, _, cx| screen.send(RequestCommand::LeaveQuestion, cx)),
                ),
            )
            .action(
                Button::new("move-and-save", go.text(cx))
                    .primary()
                    .disabled(!is_settled)
                    .safe(&asking.focus)
                    .on_click(cx.listener(move |screen, _, _, cx| {
                        screen.send(decided.clone(), cx);
                    })),
            )
            .into_any_element()
    }
}
