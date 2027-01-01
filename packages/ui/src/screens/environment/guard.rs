use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, Context, FontWeight, div, px};
use pirap_components::{
    Button, ButtonKind, Check, IconButton, Modal, ModalKind, code, rich, words,
};
use pirap_icons::Icon;
use pirap_text::Msg;
use pirap_themes::tokens;

use super::EnvironmentScreen;
use crate::screens::environment::model::{GuardedValue, Kept};
use crate::shared::variables::HIDDEN_VALUE;
use crate::shared::{Command, document_name};

fn why_it_is_asked(guarded: &GuardedValue) -> Option<Msg> {
    let same = guarded.copy_of.as_ref().map(|original| Msg::GuardSameAs {
        variable: original.variable.to_string(),
        environment: original.environment.to_string(),
    });
    same.or_else(|| {
        let document = guarded.secret_in.as_ref()?.to_string();
        Some(Msg::GuardSecretIn { document })
    })
}

impl EnvironmentScreen {
    fn guarded(
        &self,
        index: usize,
        guarded: &GuardedValue,
        secret_file: &str,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let asking = self.guard.as_ref()?;
        let tokens = tokens(cx);
        let name = guarded.place.to_string();
        let is_kept = asking.not_secret.contains(&index);
        let is_open = asking.revealed.contains(&index);
        let (icon, label) = if is_open {
            (Icon::EyeOff, Msg::EnvironmentHide { name: name.clone() })
        } else {
            (Icon::Eye, Msg::EnvironmentShow { name: name.clone() })
        };
        let value = if is_open {
            guarded.value.expose().to_owned()
        } else {
            HIDDEN_VALUE.to_owned()
        };
        let screen = cx.entity();
        let fate = if is_kept {
            words(Msg::GuardKept.text(cx))
                .text_color(tokens.muted)
                .into_any_element()
        } else if !guarded.can_be_labelled {
            words(Msg::GuardByHand.text(cx))
                .text_color(tokens.amber)
                .into_any_element()
        } else {
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(6.))
                .child(Icon::Arrow.sized(15.).text_color(tokens.ink))
                .child(
                    code(secret_file.to_owned())
                        .text_color(tokens.accent)
                        .font_weight(FontWeight::SEMIBOLD),
                )
                .into_any_element()
        };
        Some(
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
                        .child(
                            div()
                                .flex()
                                .items_baseline()
                                .gap(px(7.))
                                .child(
                                    words(Msg::GuardVariable.text(cx))
                                        .text_size(px(11.))
                                        .text_color(tokens.muted),
                                )
                                .child(words(name.clone()).font_weight(FontWeight::SEMIBOLD)),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(6.))
                                .min_h(px(26.))
                                .child(code(value).min_w_0().truncate())
                                .child(
                                    IconButton::new(
                                        ("reveal-guarded", index),
                                        icon,
                                        label.text(cx),
                                    )
                                    .on(is_open)
                                    .on_click(cx.listener(
                                        move |screen, _, _, cx| {
                                            if let Some(asking) = &mut screen.guard
                                                && !asking.revealed.remove(&index)
                                            {
                                                asking.revealed.insert(index);
                                            }
                                            cx.notify();
                                        },
                                    )),
                                )
                                .child(fate),
                        )
                        .children(
                            why_it_is_asked(guarded).map(|why| {
                                rich(&why, cx).text_size(px(12.)).text_color(tokens.muted)
                            }),
                        ),
                )
                .child(
                    Check::new(
                        ("not-secret", index),
                        Msg::GuardNotSecretName { name }.text(cx),
                        is_kept,
                        move |is_on, _, cx| {
                            screen.update(cx, |screen, cx| {
                                if let Some(asking) = &mut screen.guard {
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
                .into_any_element(),
        )
    }

    pub(super) fn guard_modal(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let model = self.model.guard.clone()?;
        let document = self.model.shown.clone()?;
        let asking = self.guard.as_ref()?;
        let tokens = tokens(cx);
        let stem = document_name(&document);
        let file = format!("{stem}.yaml");
        let about = if model.values.iter().all(|value| value.copy_of.is_some()) {
            Msg::GuardAboutCopy { file }
        } else if model.values.iter().all(|value| value.secret_in.is_some()) {
            Msg::GuardAboutName { file }
        } else {
            Msg::GuardAbout { file }
        };
        let is_kept = |index: usize| asking.not_secret.contains(&index);
        let all_kept = (0..model.values.len()).all(is_kept);
        let is_settled = (model.values.iter().enumerate())
            .all(|(index, value)| value.can_be_labelled || is_kept(index));
        let decide = |kept: Kept| Command::AnswerGuard {
            document: document.clone(),
            kept,
        };
        let as_typed = decide(Kept::AsTyped);
        let decided = decide(Kept::Decided {
            not_secret: (0..model.values.len())
                .filter(|index| is_kept(*index))
                .collect(),
        });
        let go = if all_kept {
            Msg::CommonSave
        } else {
            Msg::GuardLabelAndSave
        };
        let modal = Modal::new(
            "guard",
            Msg::GuardTitle.text(cx),
            ModalKind::Question,
            &asking.focus,
        )
        .wide()
        .about(rich(&about, cx));
        let secret_file = format!("{stem}.secret");
        let rows: Vec<AnyElement> = model
            .values
            .iter()
            .enumerate()
            .filter_map(|(index, value)| self.guarded(index, value, &secret_file, cx))
            .collect();
        let modal = modal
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
            .child(
                words(Msg::GuardStayHere.text(cx))
                    .my(px(12.))
                    .text_color(tokens.muted),
            );
        let modal = if all_kept {
            modal
        } else {
            modal.action(
                Button::new("save-as-it-is", Msg::GuardAsIs.text(cx))
                    .kind(ButtonKind::Danger)
                    .on_click(cx.listener(move |screen, _, _, cx| {
                        screen.outbox.send(as_typed.clone(), cx);
                    })),
            )
        };
        Some(
            modal
                .space()
                .action(
                    Button::new("leave-guard", Msg::CommonCancel.text(cx)).on_click(
                        cx.listener(|screen, _, _, cx| screen.outbox.send(Command::LeaveGuard, cx)),
                    ),
                )
                .action(
                    Button::new("label-and-save", go.text(cx))
                        .primary()
                        .disabled(!is_settled)
                        .safe(&asking.focus)
                        .on_click(cx.listener(move |screen, _, _, cx| {
                            screen.outbox.send(decided.clone(), cx);
                        })),
                )
                .into_any_element(),
        )
    }
}
