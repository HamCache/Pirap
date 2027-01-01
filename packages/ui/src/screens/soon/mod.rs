use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, div, px};
use pirap_components::{Notice, words};
use pirap_text::Msg;
use pirap_themes::tokens;

use crate::shared::Menu;

pub fn soon(menu: Menu, cx: &App) -> AnyElement {
    let title = Msg::SoonTitle {
        menu: menu.name().text(cx).to_string(),
    };
    Notice::new(title.text(cx), Msg::SoonAbout).into_any_element()
}

pub fn soon_sidebar(cx: &App) -> AnyElement {
    div()
        .p(px(8.))
        .text_color(tokens(cx).muted)
        .child(words(Msg::SoonSidebar.text(cx)))
        .into_any_element()
}
