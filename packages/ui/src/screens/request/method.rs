use gpui_kit::prelude::*;
use gpui_kit::{App, Div, FontWeight, Rgba, div, px};
use pirap_components::code;
use pirap_themes::tokens;

const LONGEST: usize = 5;

pub(crate) fn short(method: &str) -> String {
    match method {
        "DELETE" => "DEL".to_owned(),
        "OPTIONS" => "OPT".to_owned(),
        other => other.chars().take(LONGEST).collect(),
    }
}

pub(in crate::screens) fn ink(method: &str, cx: &App) -> Rgba {
    let tokens = tokens(cx);
    match method {
        "GET" => tokens.accent,
        "POST" => tokens.amber,
        "PUT" | "PATCH" => tokens.violet,
        "DELETE" => tokens.red,
        _ => tokens.muted,
    }
}

pub(crate) fn method(method: &str, cx: &App) -> Div {
    let text = code(short(method))
        .text_size(px(11.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(ink(method, cx));
    div().flex_none().child(text)
}
