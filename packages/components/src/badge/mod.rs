use gpui_kit::prelude::*;
use gpui_kit::{App, Div, FontWeight, SharedString, div, px};
use pirap_text::digits;
use pirap_themes::tokens;

use crate::words;

fn up_to(count: usize, most: usize) -> SharedString {
    if count > most {
        format!("{most}+").into()
    } else {
        digits(count as u64).into()
    }
}

pub fn menu_badge(waiting: usize, cx: &App) -> Option<Div> {
    let tokens = tokens(cx);
    (waiting > 0).then(|| {
        div()
            .flex()
            .items_center()
            .justify_center()
            .min_w(px(18.))
            .h(px(18.))
            .px(px(4.))
            .rounded_full()
            .bg(tokens.badge)
            .text_color(tokens.on_badge)
            .text_size(px(11.))
            .line_height(px(18.))
            .font_weight(FontWeight::BOLD)
            .child(words(up_to(waiting, 99)))
    })
}

pub fn count_badge(count: usize, is_current: bool, cx: &App) -> Div {
    let tokens = tokens(cx);
    let (background, ink) = if is_current {
        (tokens.accent, tokens.on_accent)
    } else {
        (tokens.count, tokens.muted)
    };
    div()
        .flex()
        .justify_center()
        .min_w(px(20.))
        .px(px(6.))
        .rounded_full()
        .bg(background)
        .text_color(ink)
        .text_size(px(11.5))
        .line_height(px(18.))
        .font_weight(FontWeight::SEMIBOLD)
        .child(words(up_to(count, 999)))
}

pub fn dot(cx: &App) -> Div {
    div()
        .flex_none()
        .size(px(7.))
        .rounded_full()
        .bg(tokens(cx).amber)
}

pub fn chip(text: impl Into<SharedString>, cx: &App) -> Div {
    let tokens = tokens(cx);
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(6.))
        .px(px(9.))
        .py(px(2.))
        .rounded_full()
        .bg(tokens.amber_bg)
        .text_color(tokens.amber)
        .text_size(px(12.))
        .font_weight(FontWeight::SEMIBOLD)
        .child(dot(cx))
        .child(words(text).min_w_0().truncate())
}
