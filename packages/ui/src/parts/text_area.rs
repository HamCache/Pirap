use gpui_kit::base::TestSupportExt as _;
use gpui_kit::component::input::{
    IndentInline, InputEvent, OutdentInline, Textarea, TextareaState,
};
use gpui_kit::component::{Sizable as _, Size};
use gpui_kit::prelude::*;
use gpui_kit::{
    App, BoxShadow, ClipboardItem, Context, ElementId, Entity, FocusHandle, Focusable as _,
    SharedString, Subscription, Window, black, deferred, div, px,
};

use super::words;
use crate::text::without_word_ends;
use crate::theme::{CODE_FAMILY, TEXT_SIZE, tokens};

const SHORTEST: f32 = 34.;
const TALLEST: f32 = 150.;
const NOTE: f32 = 22.;
const LINE: f32 = 20.;
const BORDER: f32 = 1.;
const PADDING_X: f32 = 3.;
const PADDING_Y: f32 = 4.;
const LINES_AT_MOST: usize = 1000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EnterKey {
    AddsALine,
    Finishes,
}

impl EnterKey {
    pub fn text(
        self,
        text: impl Into<SharedString>,
        window: &mut Window,
        cx: &mut Context<TextareaState>,
    ) -> TextareaState {
        TextareaState::new(window, cx)
            .auto_grow(1, LINES_AT_MOST)
            .submit_on_enter(self == Self::Finishes)
            .default_value(text)
    }

    pub fn finishes(self, event: &InputEvent, text: &TextareaState) -> bool {
        let InputEvent::PressEnter { secondary, shift } = event else {
            return false;
        };
        let is_asked = *secondary || (self == Self::Finishes && !shift);
        is_asked && !text.is_composing()
    }
}

fn line_without_its_break(clip: &ClipboardItem) -> Option<String> {
    let text = clip.text()?;
    let line = text.strip_suffix('\n')?;
    let line = line.strip_suffix('\r').unwrap_or(line);
    let is_one_line = !line.is_empty() && !line.contains(['\r', '\n']);
    is_one_line.then(|| line.to_owned())
}

fn move_focus(to_next: bool, anchor: Option<&FocusHandle>, window: &mut Window, cx: &mut App) {
    cx.stop_propagation();
    if let Some(anchor) = anchor {
        window.focus(anchor, cx);
    }
    if to_next {
        window.focus_next(cx);
    } else {
        window.focus_prev(cx);
    }
}

struct Place {
    handle: FocusHandle,
    _focused: Subscription,
}

impl Place {
    fn of(text: Entity<TextareaState>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let handle = cx.focus_handle().tab_stop(true);
        let focused = cx.on_focus(&handle, window, move |_, window, cx| {
            text.update(cx, |text, cx| text.focus(window, cx));
        });
        Self {
            handle,
            _focused: focused,
        }
    }
}

#[derive(IntoElement)]
pub struct TextArea {
    state: Entity<TextareaState>,
    id: SharedString,
    label: SharedString,
    is_code: bool,
    is_wrong: bool,
    is_disabled: bool,
    is_floating: bool,
    note: Option<SharedString>,
}

impl TextArea {
    pub fn new(
        id: impl Into<SharedString>,
        label: impl Into<SharedString>,
        state: &Entity<TextareaState>,
    ) -> Self {
        Self {
            state: state.clone(),
            id: id.into(),
            label: label.into(),
            is_code: false,
            is_wrong: false,
            is_disabled: false,
            is_floating: false,
            note: None,
        }
    }

    pub fn code(mut self) -> Self {
        self.is_code = true;
        self
    }

    pub fn wrong(mut self, is_wrong: bool) -> Self {
        self.is_wrong = is_wrong;
        self
    }

    pub fn disabled(mut self, is_disabled: bool) -> Self {
        self.is_disabled = is_disabled;
        self
    }

    pub fn floating(mut self) -> Self {
        self.is_floating = true;
        self
    }

    pub fn note(mut self, note: Option<SharedString>) -> Self {
        self.note = note;
        self
    }
}

impl RenderOnce for TextArea {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let tokens = tokens(cx);
        let is_focused = self.state.focus_handle(cx).is_focused(window);
        let edge = match (self.is_wrong, is_focused) {
            (true, _) => tokens.red,
            (false, true) => tokens.accent,
            (false, false) => tokens.line,
        };
        let anchor = self.is_floating.then(|| {
            let id = ElementId::from(("text-place", self.state.entity_id()));
            let place = window.use_keyed_state(id, cx, |window, cx| {
                Place::of(self.state.clone(), window, cx)
            });
            place.read(cx).handle.clone()
        });
        let (next, previous) = (anchor.clone(), anchor.clone());
        let pasted_into = self.state.clone();
        let has_note = self.note.is_some();
        let around = 2. * (BORDER + PADDING_Y) + if has_note { NOTE } else { 0. };
        let text = Textarea::new(&self.state)
            .on_paste(move |clip, window, cx| {
                let line = line_without_its_break(clip);
                let is_line = line.is_some();
                if let Some(line) = line {
                    pasted_into.update(cx, |text, cx| text.replace(line, window, cx));
                }
                is_line
            })
            .aria_label(without_word_ends(&self.label))
            .appearance(false)
            .disabled(self.is_disabled)
            .with_size(Size::Small)
            .w_full()
            .max_h(px(TALLEST - around))
            .text_size(px(TEXT_SIZE))
            .line_height(px(LINE))
            .when(self.is_code, |text| text.font_family(CODE_FAMILY));
        let frame = div()
            .id(self.id)
            .test_support()
            .capture_action(move |_: &IndentInline, window, cx| {
                move_focus(true, next.as_ref(), window, cx);
            })
            .capture_action(move |_: &OutdentInline, window, cx| {
                move_focus(false, previous.as_ref(), window, cx);
            })
            .flex()
            .flex_col()
            .w_full()
            .px(px(PADDING_X))
            .py(px(PADDING_Y))
            .rounded(px(8.))
            .border_1()
            .border_color(edge)
            .bg(tokens.panel)
            .hover(|style| style.border_color(tokens.accent))
            .child(text)
            .children(self.note.map(|note| {
                words(note)
                    .h(px(NOTE))
                    .px(px(8.))
                    .pt(px(2.))
                    .text_size(px(12.))
                    .text_color(tokens.muted)
                    .truncate()
            }));
        let Some(anchor) = anchor else {
            return frame.into_any_element();
        };
        let shadow = BoxShadow::new(px(0.), px(12.), black().opacity(0.3)).blur_radius(px(32.));
        div()
            .relative()
            .w_full()
            .h(px(SHORTEST))
            .track_focus(&anchor)
            .child(deferred(
                frame
                    .absolute()
                    .top_0()
                    .left_0()
                    .occlude()
                    .when(has_note, |frame| frame.shadow(vec![shadow])),
            ))
            .into_any_element()
    }
}
