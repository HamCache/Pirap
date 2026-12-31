use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, FontWeight, SharedString, Window, div, px};

use super::{rich, words};
use crate::text::Msg;
use crate::theme::tokens;

const WIDEST: f32 = 354.;

#[derive(IntoElement)]
pub struct Notice {
    title: SharedString,
    about: Msg,
    also: Option<Msg>,
    actions: Vec<AnyElement>,
}

impl Notice {
    pub fn new(title: impl Into<SharedString>, about: Msg) -> Self {
        Self {
            title: title.into(),
            about,
            also: None,
            actions: Vec::new(),
        }
    }

    pub fn also(mut self, also: Option<Msg>) -> Self {
        self.also = also;
        self
    }

    pub fn action(mut self, action: impl IntoElement) -> Self {
        self.actions.push(action.into_any_element());
        self
    }
}

impl RenderOnce for Notice {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        div()
            .flex_1()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(10.))
            .p(px(30.))
            .text_center()
            .child(
                words(self.title)
                    .text_size(px(17.))
                    .font_weight(FontWeight::BOLD),
            )
            .child(
                rich(&self.about, cx)
                    .max_w(px(WIDEST))
                    .text_color(tokens(cx).muted),
            )
            .children(self.also.map(|also| {
                rich(&also, cx)
                    .max_w(px(WIDEST))
                    .text_color(tokens(cx).muted)
            }))
            .when(!self.actions.is_empty(), |notice| {
                notice.child(
                    div()
                        .flex()
                        .flex_wrap()
                        .justify_center()
                        .gap(px(8.))
                        .mt(px(6.))
                        .children(self.actions),
                )
            })
    }
}
