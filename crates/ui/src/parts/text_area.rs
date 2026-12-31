use gpui_kit::base::TestSupportExt as _;
use gpui_kit::component::input::{
    IndentInline, InputEvent, OutdentInline, Textarea, TextareaState,
};
use gpui_kit::component::{Sizable as _, Size};
use gpui_kit::prelude::*;
use gpui_kit::{App, Context, Entity, Focusable as _, SharedString, Window, div, px};

use crate::theme::{CODE_FAMILY, TEXT_SIZE, tokens};

const TALLEST: f32 = 150.;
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

#[derive(IntoElement)]
pub struct TextArea {
    state: Entity<TextareaState>,
    id: SharedString,
    label: SharedString,
    is_code: bool,
    is_wrong: bool,
    is_disabled: bool,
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
        let text = Textarea::new(&self.state)
            .aria_label(self.label)
            .appearance(false)
            .disabled(self.is_disabled)
            .with_size(Size::Small)
            .w_full()
            .max_h(px(TALLEST - 2. * (BORDER + PADDING_Y)))
            .text_size(px(TEXT_SIZE))
            .line_height(px(LINE))
            .when(self.is_code, |text| text.font_family(CODE_FAMILY));
        div()
            .id(self.id)
            .test_support()
            .capture_action(|_: &IndentInline, window, cx| {
                cx.stop_propagation();
                window.focus_next(cx);
            })
            .capture_action(|_: &OutdentInline, window, cx| {
                cx.stop_propagation();
                window.focus_prev(cx);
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
    }
}
