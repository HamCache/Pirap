use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, Context, Window, div, px};
use pirap_components::{Columns, Mark, Track, code};
use pirap_themes::tokens;

use super::Part;
use crate::screens::request::RequestScreen;
use crate::screens::request::outcome::Got;

const PAIRS: Columns<2> = Columns {
    tracks: [Track::Share(150.), Track::Share(260.)],
    padding: 16.,
    gap: 12.,
};

pub(super) struct Headers;

impl Part for Headers {
    fn mark(_: &Got) -> Mark {
        Mark::Nothing
    }

    fn new(_: &Got, _: &mut Window, _: &mut Context<RequestScreen>) -> Self {
        Self
    }

    fn draw(&mut self, got: &Got, _: &mut Window, cx: &mut Context<RequestScreen>) -> AnyElement {
        let tokens = tokens(cx);
        let rows = got.answer.headers.iter().map(|(name, value)| {
            PAIRS
                .row()
                .child(PAIRS.cell(0).child(code(name.clone()).truncate()))
                .child(
                    PAIRS
                        .cell(1)
                        .child(code(value.clone()).min_w_0().text_color(tokens.muted)),
                )
                .py(px(7.))
                .border_b_1()
                .border_color(tokens.line)
        });
        div()
            .id("answer-headers")
            .overflow_y_scroll()
            .flex_1()
            .min_h_0()
            .children(rows)
            .into_any_element()
    }
}
