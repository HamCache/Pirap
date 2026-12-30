use gpui_kit::prelude::*;
use gpui_kit::{App, Div, FontWeight, Role, SharedString, Stateful, div, px};

use super::{rich, words};
use crate::icons::Icon;
use crate::text::Msg;
use crate::theme::tokens;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    Notice,
    Done,
}

pub fn banner(
    id: &'static str,
    tone: Tone,
    message: &Msg,
    actions: Vec<gpui_kit::AnyElement>,
    cx: &App,
) -> Stateful<Div> {
    let tokens = tokens(cx);
    let (icon, ink, background) = match tone {
        Tone::Notice => (Icon::Warning, tokens.amber, tokens.amber_bg),
        Tone::Done => (Icon::Check, tokens.green, tokens.green_bg),
    };
    div()
        .id(id)
        .role(Role::Status)
        .aria_label(message.text(cx))
        .flex()
        .flex_none()
        .items_center()
        .gap(px(10.))
        .px(px(16.))
        .py(px(9.))
        .border_b_1()
        .border_color(tokens.line)
        .bg(background)
        .child(icon.sized(16.).text_color(ink))
        .child(rich(message, cx).flex_1().min_w_0())
        .children(actions)
}

pub fn problem(
    id: &'static str,
    title: impl Into<SharedString>,
    about: impl IntoElement,
    more: Vec<gpui_kit::AnyElement>,
    cx: &App,
) -> Stateful<Div> {
    let tokens = tokens(cx);
    let title = title.into();
    div()
        .id(id)
        .role(Role::Alert)
        .aria_label(title.clone())
        .flex()
        .gap(px(12.))
        .px(px(16.))
        .py(px(14.))
        .rounded(px(10.))
        .bg(tokens.red_bg)
        .child(Icon::Warning.sized(20.).text_color(tokens.red))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(words(title).font_weight(FontWeight::SEMIBOLD))
                .child(div().mt(px(2.)).child(about))
                .children(more),
        )
}
