use gpui_kit::base::{ObservedTextElement, TestTextExt as _};
use gpui_kit::prelude::*;
use gpui_kit::{App, Div, FontWeight, HighlightStyle, SharedString, StyledText, div};

use crate::text::{Emphasis, Msg, language, without_word_ends};
use crate::theme::{CODE_FAMILY, code_font, tokens};

pub trait Named: StatefulInteractiveElement {
    fn named(self, label: impl Into<SharedString>) -> Self {
        self.aria_label(without_word_ends(&label.into()))
    }
}

impl<E: StatefulInteractiveElement> Named for E {}

pub fn words(text: impl Into<SharedString>) -> ObservedTextElement<Div> {
    let text = text.into();
    let plain = without_word_ends(&text);
    div().child(text).test_text(plain)
}

pub fn styled(shown: StyledText, plain: SharedString) -> ObservedTextElement<Div> {
    div().child(shown).test_text(plain)
}

pub fn code(text: impl Into<SharedString>) -> ObservedTextElement<Div> {
    words(text).font(code_font())
}

pub fn rich(message: &Msg, cx: &App) -> ObservedTextElement<Div> {
    rich_in(message, HighlightStyle::default(), cx)
}

pub fn rich_on_muted(message: &Msg, cx: &App) -> ObservedTextElement<Div> {
    let tokens = tokens(cx);
    let strong = HighlightStyle {
        color: Some(tokens.ink.into()),
        ..FontWeight::SEMIBOLD.into()
    };
    drawn(message, strong, HighlightStyle::default(), cx).text_color(tokens.muted)
}

pub fn rich_in(message: &Msg, code_style: HighlightStyle, cx: &App) -> ObservedTextElement<Div> {
    drawn(message, FontWeight::SEMIBOLD.into(), code_style, cx)
}

fn drawn(
    message: &Msg,
    strong: HighlightStyle,
    code_style: HighlightStyle,
    cx: &App,
) -> ObservedTextElement<Div> {
    let mut whole = String::new();
    let mut styled = Vec::new();
    let mut code = Vec::new();
    for span in message.spans(language(cx)) {
        let start = whole.len();
        whole.push_str(&span.text);
        let range = start..whole.len();
        match span.emphasis {
            Emphasis::Plain => {}
            Emphasis::Strong => styled.push((range, strong)),
            Emphasis::Code => {
                styled.push((range.clone(), code_style));
                code.push((range, SharedString::new_static(CODE_FAMILY)));
            }
        }
    }
    let whole = SharedString::from(whole);
    let text = StyledText::new(whole.clone())
        .with_highlights(styled)
        .with_font_family_overrides(code);
    div().child(text).test_text(without_word_ends(&whole))
}
