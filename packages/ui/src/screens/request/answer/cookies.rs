use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, Context, Window, div, px};
use pirap_application::ports::Answer;
use pirap_components::{Columns, Mark, Track, code, words};
use pirap_text::Msg;
use pirap_themes::tokens;

use super::{Part, centred};
use crate::screens::request::RequestScreen;
use crate::screens::request::outcome::Got;

const COOKIES: Columns<3> = Columns {
    tracks: [Track::Share(120.), Track::Share(180.), Track::Share(180.)],
    padding: 16.,
    gap: 12.,
};

fn cookies(answer: &Answer) -> Vec<[String; 3]> {
    let set = answer.headers.iter();
    let set = set.filter(|(name, _)| name.eq_ignore_ascii_case("set-cookie"));
    set.map(|(_, line)| {
        let (pair, more) = line.split_once(';').unwrap_or((line, ""));
        let (name, value) = pair.split_once('=').unwrap_or((pair, ""));
        [name, value, more].map(|part| part.trim().to_owned())
    })
    .collect()
}

pub(super) struct Cookies;

impl Part for Cookies {
    fn mark(_: &Got) -> Mark {
        Mark::Nothing
    }

    fn new(_: &Got, _: &mut Window, _: &mut Context<RequestScreen>) -> Self {
        Self
    }

    fn draw(&mut self, got: &Got, _: &mut Window, cx: &mut Context<RequestScreen>) -> AnyElement {
        let tokens = tokens(cx);
        let cookies = cookies(&got.answer);
        if cookies.is_empty() {
            return centred(cx)
                .child(words(Msg::RequestNoCookies.text(cx)))
                .into_any_element();
        }
        let head = [
            Msg::RequestCookieName,
            Msg::RequestCookieValue,
            Msg::RequestCookieMore,
        ];
        let head = COOKIES.header(head.map(|name| name.text(cx)), 32., cx);
        let rows = cookies.into_iter().map(|cookie| {
            let cells = cookie.into_iter().enumerate();
            let cells = cells.map(|(at, text)| COOKIES.cell(at).child(code(text).truncate()));
            COOKIES
                .row()
                .children(cells)
                .py(px(7.))
                .border_t_1()
                .border_color(tokens.line)
        });
        div()
            .id("answer-cookies")
            .overflow_y_scroll()
            .flex_1()
            .min_h_0()
            .child(head)
            .children(rows)
            .into_any_element()
    }
}
