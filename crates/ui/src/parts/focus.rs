use gpui_kit::prelude::*;
use gpui_kit::{App, Div, FocusHandle, Window, div, px};

use crate::theme::tokens;

const LINE: f32 = 2.;

pub fn focus_ring(
    focus: &FocusHandle,
    radius: f32,
    offset: f32,
    window: &Window,
    cx: &App,
) -> Option<Div> {
    let is_shown = focus.is_focused(window) && window.last_input_was_keyboard();
    is_shown.then(|| ring(radius, offset, cx))
}

pub(super) fn ring(radius: f32, offset: f32, cx: &App) -> Div {
    let outside = offset + LINE;
    div()
        .absolute()
        .top(px(-outside))
        .left(px(-outside))
        .right(px(-outside))
        .bottom(px(-outside))
        .rounded(px((radius + outside).max(0.)))
        .border(px(LINE))
        .border_color(tokens(cx).accent)
}
