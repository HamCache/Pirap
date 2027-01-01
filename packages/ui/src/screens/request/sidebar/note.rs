use std::time::Duration;

use gpui_kit::base::TestSupportExt as _;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, Context, Role, Window, div, px};
use pirap_components::{Button, words};
use pirap_text::Msg;
use pirap_themes::tokens;

use crate::screens::request::RequestScreen;
use crate::screens::request::model::{RequestCommand, TreeCommand};

const STAYS_FOR: Duration = Duration::from_secs(9);

impl RequestScreen {
    pub(in crate::screens::request) fn let_the_note_fade(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let number = self.model.from_tree.note.as_ref().map(|note| note.number);
        if number == self.tree.fading_number {
            return;
        }
        self.tree.fading_number = number;
        self.tree.fading = number.map(|_| {
            cx.spawn_in(window, async move |screen, cx| {
                loop {
                    cx.background_executor().timer(STAYS_FOR).await;
                    let is_done = screen.update_in(cx, |screen, window, cx| {
                        let is_held = screen.tree.is_note_hovered
                            || screen.tree.note_focus.contains_focused(window, cx);
                        if !is_held {
                            screen.send(RequestCommand::Tree(TreeCommand::ForgetTheNote), cx);
                        }
                        !is_held
                    });
                    if is_done.unwrap_or(true) {
                        break;
                    }
                }
            })
        });
    }

    fn box_of_a_note(cx: &Context<Self>) -> gpui_kit::Div {
        let tokens = tokens(cx);
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(8.))
            .px(px(8.))
            .py(px(6.))
            .rounded(px(10.))
            .border_1()
            .border_color(tokens.line)
            .bg(tokens.popover)
            .text_size(px(12.5))
    }

    pub(super) fn problem_of_the_naming(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let problem = self.naming_on_the_screen()?.problem.as_ref()?;
        let text = problem.text(cx);
        Some(
            Self::box_of_a_note(cx)
                .id("tree-problem")
                .test_support()
                .role(Role::Status)
                .aria_label(text.clone())
                .text_color(tokens(cx).red)
                .child(words(text))
                .into_any_element(),
        )
    }

    pub(super) fn note_of_the_tree(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let note = self.model.from_tree.note.as_ref()?;
        let text = note.words.text(cx);
        let undo = note.can_undo.then(|| {
            Button::new("tree-undo", Msg::MenuUndo.text(cx)).on_click(cx.listener(
                |screen, _, _, cx| {
                    screen.send(RequestCommand::Tree(TreeCommand::UndoMove), cx);
                },
            ))
        });
        Some(
            Self::box_of_a_note(cx)
                .id("tree-note")
                .test_support()
                .role(Role::Status)
                .aria_label(text.clone())
                .track_focus(&self.tree.note_focus)
                .on_hover(cx.listener(|screen, is_hovered: &bool, _, _| {
                    screen.tree.is_note_hovered = *is_hovered;
                }))
                .child(words(text).flex_1().min_w_0())
                .children(undo)
                .into_any_element(),
        )
    }
}
