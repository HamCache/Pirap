use gpui_kit::prelude::*;
use gpui_kit::{AnyView, App, Context, SharedString, Window, div, px};
use pirap_themes::{LINE_HEIGHT, TEXT_SIZE, text_font, tokens};

use crate::words;

struct Tip(SharedString);

impl Render for Tip {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = tokens(cx);
        div()
            .max_w(px(420.))
            .px(px(8.))
            .py(px(4.))
            .rounded(px(7.))
            .border_1()
            .border_color(tokens.line)
            .bg(tokens.popover)
            .shadow_md()
            .font(text_font())
            .text_size(px(TEXT_SIZE - 1.))
            .line_height(gpui_kit::relative(LINE_HEIGHT))
            .text_color(tokens.ink)
            .child(words(self.0.clone()))
    }
}

pub fn tip(text: impl Into<SharedString>) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
    let text = text.into();
    move |_, cx| cx.new(|_| Tip(text.clone())).into()
}
