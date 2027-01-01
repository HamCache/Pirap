use std::collections::HashSet;

use gpui_kit::base::TestSupportExt as _;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, Context, FontWeight, Role, Task, div, px};
use pirap_components::{Button, ButtonKind, IconButton, Named as _, code, words};
use pirap_domain::SecretValue;
use pirap_icons::Icon;
use pirap_text::{Msg, digits};
use pirap_themes::tokens;

use super::EnvironmentScreen;
use crate::shared::Command;
use crate::shared::variables::{COPIED_FOR, HIDDEN_VALUE};

const TALLEST: f32 = 160.;

#[derive(Default)]
pub(super) struct Strays {
    revealed: HashSet<usize>,
    copied: Option<usize>,
    copied_until: Option<Task<()>>,
}

impl EnvironmentScreen {
    fn copy_stray(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(text) = self.model.strays.get(index) else {
            return;
        };
        let text = text.clone();
        self.outbox.send(Command::CopyStray { index, text }, cx);
    }

    pub fn has_copied_stray(&self, index: usize) -> bool {
        self.strays.copied == Some(index)
    }

    pub fn copied_stray(&mut self, index: usize, cx: &mut Context<Self>) {
        self.strays.copied = Some(index);
        self.strays.copied_until = Some(cx.spawn(async move |screen, cx| {
            cx.background_executor().timer(COPIED_FOR).await;
            let _ = screen.update(cx, |screen, cx| {
                screen.strays.copied = None;
                cx.notify();
            });
        }));
        cx.notify();
    }

    fn stray(&self, index: usize, text: &SecretValue, cx: &mut Context<Self>) -> AnyElement {
        let number = (index + 1).to_string();
        let is_open = self.strays.revealed.contains(&index);
        let is_copied = self.has_copied_stray(index);
        let (icon, label) = if is_open {
            (
                Icon::EyeOff,
                Msg::StrayHide {
                    number: number.clone(),
                },
            )
        } else {
            (
                Icon::Eye,
                Msg::StrayShow {
                    number: number.clone(),
                },
            )
        };
        let shown = if is_open {
            text.expose().to_owned()
        } else {
            HIDDEN_VALUE.to_owned()
        };
        let copy_icon = if is_copied { Icon::Check } else { Icon::Copy };
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(4.))
            .min_h(px(32.))
            .child(code(shown).min_w_0().truncate())
            .child(
                IconButton::new(("reveal-stray", index), icon, label.text(cx))
                    .on(is_open)
                    .on_click(cx.listener(move |screen, _, _, cx| {
                        if !screen.strays.revealed.remove(&index) {
                            screen.strays.revealed.insert(index);
                        }
                        cx.notify();
                    })),
            )
            .child(
                IconButton::new(
                    ("copy-stray", index),
                    copy_icon,
                    Msg::StrayCopy { number }.text(cx),
                )
                .on(is_copied)
                .on_click(cx.listener(move |screen, _, _, cx| screen.copy_stray(index, cx))),
            )
            .into_any_element()
    }

    pub(super) fn strays(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let document = self.model.shown.clone()?;
        let texts = self.model.strays.clone();
        if texts.is_empty() || self.model.import.is_some() {
            return None;
        }
        let tokens = tokens(cx);
        let title = Msg::StrayTitle {
            count: digits(texts.len() as u64),
        };
        let about = if texts.len() == 1 {
            Msg::StrayAbout
        } else {
            Msg::StrayAboutMany
        };
        let edits = self.model.edits;
        let also = (edits > 0).then(|| {
            let count = digits(edits as u64);
            words(Msg::StrayAlso { count }.text(cx)).text_color(tokens.muted)
        });
        let discard = if edits > 0 {
            Msg::StrayDiscardDraft
        } else {
            Msg::StrayDiscard
        };
        let rows: Vec<AnyElement> = texts
            .iter()
            .enumerate()
            .map(|(index, text)| self.stray(index, text, cx))
            .collect();
        let title = title.text(cx);
        Some(
            div()
                .id("strays")
                .test_support()
                .role(Role::Status)
                .named(title.clone())
                .flex()
                .flex_none()
                .gap(px(10.))
                .mx(px(16.))
                .my(px(14.))
                .px(px(14.))
                .py(px(9.))
                .rounded(px(10.))
                .border_1()
                .border_color(tokens.line)
                .bg(tokens.sunk)
                .child(
                    div()
                        .pt(px(2.))
                        .child(Icon::Warning.sized(16.).text_color(tokens.amber)),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(words(title).font_weight(FontWeight::SEMIBOLD))
                        .child(words(about.text(cx)).text_color(tokens.muted))
                        .children(also)
                        .child(
                            div()
                                .id("stray-texts")
                                .flex()
                                .flex_col()
                                .mt(px(3.))
                                .max_h(px(TALLEST))
                                .overflow_y_scroll()
                                .children(rows),
                        )
                        .child(
                            div().flex().mt(px(6.)).child(
                                Button::new("discard-strays", discard.text(cx))
                                    .kind(ButtonKind::Danger)
                                    .on_click(cx.listener(move |screen, _, _, cx| {
                                        screen.outbox.send(Command::TakeFile(document.clone()), cx);
                                    })),
                            ),
                        ),
                )
                .into_any_element(),
        )
    }
}
