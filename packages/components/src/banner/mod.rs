use std::ops::Range;
use std::rc::Rc;

use gpui_kit::prelude::*;
use gpui_kit::{
    App, Div, FontWeight, HighlightStyle, Role, SharedString, Stateful, div, px, uniform_list,
};
use pirap_icons::Icon;
use pirap_text::Msg;
use pirap_themes::tokens;

use crate::utilities::words::rich_in;
use crate::{Named as _, rich, words};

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
        .named(message.text(cx))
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
    let title = title.into();
    problem_with(id, title.clone(), words(title), about, more, cx)
}

pub fn problem_with(
    id: &'static str,
    spoken: SharedString,
    title: impl Styled + IntoElement,
    about: impl IntoElement,
    more: Vec<gpui_kit::AnyElement>,
    cx: &App,
) -> Stateful<Div> {
    let tokens = tokens(cx);
    div()
        .id(id)
        .role(Role::Alert)
        .named(spoken)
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
                .child(title.font_weight(FontWeight::SEMIBOLD))
                .child(div().mt(px(2.)).child(about))
                .children(more),
        )
}

pub struct Note {
    pub line: Option<usize>,
    pub about: Msg,
}

const NOTE_HEIGHT: f32 = 23.5;
const NOTES_SHOWN: usize = 5;

pub fn notes(id: &'static str, title: &Msg, notes: Vec<Note>, cx: &App) -> Stateful<Div> {
    let tokens = tokens(cx);
    let title = title.text(cx);
    let total = notes.len();
    let has_lines = notes.iter().any(|note| note.line.is_some());
    let notes = Rc::new(notes);
    let list = uniform_list((id, 0_usize), total, move |range: Range<usize>, _, cx| {
        let tokens = pirap_themes::tokens(cx);
        let muted = tokens.muted;
        let names = HighlightStyle::color(tokens.ink.into());
        range
            .map(|index| {
                let note = &notes[index];
                let line = note.line.map(|line| {
                    let line = line.to_string();
                    Msg::ImportLine { line }.text(cx)
                });
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .h(px(NOTE_HEIGHT))
                    .text_color(muted)
                    .children(has_lines.then(|| {
                        words(line.unwrap_or_default())
                            .flex_none()
                            .w(px(74.))
                            .truncate()
                    }))
                    .child(
                        rich_in(&note.about, names, cx)
                            .flex_1()
                            .min_w_0()
                            .truncate(),
                    )
            })
            .collect::<Vec<_>>()
    })
    .h(px(total.min(NOTES_SHOWN) as f32 * NOTE_HEIGHT));
    div()
        .id(id)
        .role(Role::Status)
        .named(title.clone())
        .flex()
        .flex_none()
        .gap(px(10.))
        .px(px(14.))
        .py(px(9.))
        .rounded(px(10.))
        .border_1()
        .border_color(tokens.line)
        .bg(tokens.sunk)
        .child(
            div()
                .pt(px(2.))
                .child(Icon::Warning.sized(16.).text_color(tokens.amber)),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(words(title).font_weight(FontWeight::SEMIBOLD))
                .child(div().mt(px(3.)).child(list)),
        )
}
