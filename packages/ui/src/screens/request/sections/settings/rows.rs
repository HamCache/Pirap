use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, Div, Rgba, Role, SharedString, Toggled, Window, div, px};
use pirap_components::{Press, words};
use pirap_domain::request::RequestSettings;
use pirap_text::Msg;
use pirap_themes::tokens;

use super::alter;
use crate::screens::request::RequestScreen;

const RESET_WIDTH: f32 = 56.;

pub(super) type Restore = fn(&mut RequestSettings);

pub(in crate::screens::request) enum Note {
    About(Msg),
    Risk(Msg),
    Wrong(Msg),
}

impl Note {
    pub fn unless_wrong(about: Msg, wrong: Option<Msg>) -> Self {
        wrong.map_or(Self::About(about), Self::Wrong)
    }
}

pub(super) struct Line {
    pub id: &'static str,
    pub name: Msg,
    pub note: Note,
    pub restore: Restore,
}

impl Line {
    fn is_changed(&self, settings: &RequestSettings) -> bool {
        let mut restored = settings.clone();
        (self.restore)(&mut restored);
        restored != *settings
    }

    fn said(&self, is_changed: bool, cx: &App) -> Div {
        let tokens = tokens(cx);
        let (message, ink) = match &self.note {
            Note::About(message) => (message, tokens.muted),
            Note::Risk(message) => (message, tokens.amber),
            Note::Wrong(message) => (message, tokens.red),
        };
        let note = div()
            .id(SharedString::from(format!("about-{}", self.id)))
            .when(matches!(self.note, Note::Wrong(_)), |note| {
                note.role(Role::Alert)
                    .aria_label(message.text(cx).to_string())
            })
            .child(words(message.text(cx)).text_size(px(12.)).text_color(ink));
        div()
            .flex_1()
            .min_w_0()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(5.))
                    .child(words(self.name.text(cx)))
                    .children(is_changed.then(|| dot(tokens.accent))),
            )
            .child(note)
    }

    fn reset(&self, settings: &RequestSettings, cx: &mut Context<RequestScreen>) -> Div {
        let shows = self.is_changed(settings) || matches!(self.note, Note::Wrong(_));
        let (id, restore) = (self.id, self.restore);
        reset_slot(id, &self.name, shows, cx, move |screen, window, cx| {
            screen.reset_setting(id, restore, window, cx);
        })
    }

    fn frame(cx: &App) -> Div {
        div()
            .px(px(16.))
            .py(px(9.))
            .border_b_1()
            .border_color(tokens(cx).line)
    }

    pub fn beside(
        self,
        control: impl IntoElement,
        settings: &RequestSettings,
        cx: &mut Context<RequestScreen>,
    ) -> AnyElement {
        Self::frame(cx)
            .flex()
            .items_center()
            .gap(px(12.))
            .child(self.said(self.is_changed(settings), cx))
            .child(self.reset(settings, cx))
            .child(div().flex_none().child(control))
            .into_any_element()
    }

    pub fn above(
        self,
        control: impl IntoElement,
        settings: &RequestSettings,
        cx: &mut Context<RequestScreen>,
    ) -> AnyElement {
        let reset = self.reset(settings, cx);
        let is_changed = self.is_changed(settings);
        self.above_with(control, reset, is_changed, cx)
    }

    pub fn above_with(
        self,
        control: impl IntoElement,
        reset: Div,
        is_changed: bool,
        cx: &mut Context<RequestScreen>,
    ) -> AnyElement {
        let head = div()
            .flex()
            .items_center()
            .gap(px(12.))
            .child(self.said(is_changed, cx))
            .child(reset);
        Self::frame(cx)
            .flex()
            .flex_col()
            .gap(px(6.))
            .child(head)
            .child(div().flex().min_w_0().child(control))
            .into_any_element()
    }
}

pub(in crate::screens::request) fn plain_row(
    id: &'static str,
    name: Msg,
    about: Msg,
    is_changed: bool,
    control: impl IntoElement,
    cx: &App,
) -> AnyElement {
    noted_row(id, name, Note::About(about), is_changed, control, cx)
}

pub(in crate::screens::request) fn noted_row(
    id: &'static str,
    name: Msg,
    note: Note,
    is_changed: bool,
    control: impl IntoElement,
    cx: &App,
) -> AnyElement {
    let line = Line {
        id,
        name,
        note,
        restore: |_| {},
    };
    Line::frame(cx)
        .flex()
        .flex_none()
        .items_center()
        .gap(px(12.))
        .child(line.said(is_changed, cx))
        .child(div().flex_none().child(control))
        .into_any_element()
}

fn dot(ink: Rgba) -> Div {
    div().flex_none().size(px(6.)).rounded(px(3.)).bg(ink)
}

pub(super) fn reset_slot(
    id: &'static str,
    name: &Msg,
    shows: bool,
    cx: &mut Context<RequestScreen>,
    reset: impl Fn(&mut RequestScreen, &mut Window, &mut Context<RequestScreen>) + 'static,
) -> Div {
    let link = shows.then(|| {
        let name = name.text(cx).to_string();
        Press::new(
            SharedString::from(format!("reset-{id}")),
            Msg::ConfigResetOne { name }.text(cx),
        )
        .radius(6.)
        .min_h(px(28.))
        .px(px(6.))
        .text_color(tokens(cx).accent)
        .on_click(cx.listener(move |screen, _, window, cx| {
            if window.last_input_was_keyboard() {
                window.focus_next(cx);
            }
            reset(screen, window, cx);
        }))
        .child(words(Msg::ConfigResetShort.text(cx)).text_size(px(12.)))
    });
    div()
        .flex()
        .flex_none()
        .justify_end()
        .w(px(RESET_WIDTH))
        .children(link)
}

pub(in crate::screens::request::sections) fn toggle(
    id: &'static str,
    name: Msg,
    is_on: bool,
    set: fn(&mut RequestSettings, bool),
    cx: &mut Context<RequestScreen>,
) -> impl IntoElement + use<> {
    let tokens = tokens(cx);
    let (track, edge, knob) = if is_on {
        (tokens.accent, tokens.accent, tokens.on_accent)
    } else {
        (tokens.switch, tokens.line, tokens.muted)
    };
    Press::new(id, name.text(cx))
        .role(Role::Switch)
        .aria_toggled(if is_on { Toggled::True } else { Toggled::False })
        .radius(11.)
        .w(px(38.))
        .h(px(22.))
        .justify_start()
        .border_1()
        .border_color(edge)
        .bg(track)
        .on_click(cx.listener(move |screen, _, _, cx| {
            alter(screen, cx, |settings| set(settings, !is_on));
        }))
        .child(
            div()
                .flex_none()
                .size(px(16.))
                .ml(px(if is_on { 18. } else { 2. }))
                .rounded(px(8.))
                .bg(knob),
        )
}
