use gpui_kit::component::input::{Input, InputState};
use gpui_kit::prelude::*;
use gpui_kit::{
    App, ClipboardItem, Entity, Focusable as _, SharedString, StyleRefinement, Styled, Toggled,
    Window, div, px,
};
use pirap_icons::Icon;
use pirap_text::without_word_ends;
use pirap_themes::{CODE_FAMILY, TEXT_SIZE, tokens};

use crate::{Press, words};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextLook {
    Words,
    Code,
}

pub(crate) type OnPaste = Box<dyn Fn(&ClipboardItem, &mut Window, &mut App) -> bool>;

#[derive(IntoElement)]
pub struct Field {
    state: Entity<InputState>,
    id: SharedString,
    label: SharedString,
    look: TextLook,
    is_wrong: bool,
    is_disabled: bool,
    is_number: bool,
    is_read_only: bool,
    on_paste: Option<OnPaste>,
    style: StyleRefinement,
}

impl Field {
    pub fn new(
        id: impl Into<SharedString>,
        label: impl Into<SharedString>,
        state: &Entity<InputState>,
    ) -> Self {
        Self {
            state: state.clone(),
            id: id.into(),
            label: label.into(),
            look: TextLook::Words,
            is_wrong: false,
            is_disabled: false,
            is_number: false,
            is_read_only: false,
            on_paste: None,
            style: StyleRefinement::default(),
        }
    }

    pub fn code(mut self) -> Self {
        self.look = TextLook::Code;
        self
    }

    pub fn number(mut self) -> Self {
        self.is_number = true;
        self.code()
    }

    pub fn wrong(mut self, is_wrong: bool) -> Self {
        self.is_wrong = is_wrong;
        self
    }

    pub fn disabled(mut self, is_disabled: bool) -> Self {
        self.is_disabled = is_disabled;
        self
    }

    pub fn read_only(mut self, is_read_only: bool) -> Self {
        self.is_read_only = is_read_only;
        self
    }

    pub fn on_paste(
        mut self,
        takes: impl Fn(&ClipboardItem, &mut Window, &mut App) -> bool + 'static,
    ) -> Self {
        self.on_paste = Some(Box::new(takes));
        self
    }
}

impl Styled for Field {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for Field {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let tokens = tokens(cx);
        let is_focused = self.state.focus_handle(cx).is_focused(window);
        let edge = match (self.is_wrong, is_focused) {
            (true, _) => tokens.red,
            (false, true) => tokens.accent,
            (false, false) => tokens.line,
        };
        let input = Input::new(&self.state)
            .id(self.id)
            .aria_label(without_word_ends(&self.label))
            .appearance(false)
            .disabled(self.is_disabled)
            .readonly(self.is_read_only)
            .when(self.is_read_only, |input| input.text_color(tokens.muted))
            .when_some(self.on_paste, |input, takes| input.on_paste(takes))
            .px(px(0.))
            .w_full()
            .text_size(px(TEXT_SIZE))
            .when(self.is_number, |input| input.text_right())
            .when(self.look == TextLook::Code, |input| {
                input.font_family(CODE_FAMILY)
            });
        let mut frame = div()
            .flex()
            .items_center()
            .min_h(px(32.))
            .px(px(10.))
            .rounded(px(8.))
            .border_1()
            .border_color(edge)
            .bg(tokens.panel)
            .hover(|style| style.border_color(tokens.accent))
            .child(input);
        frame.style().refine(&self.style);
        frame
    }
}

type OnToggle = Box<dyn Fn(bool, &mut Window, &mut App)>;

#[derive(IntoElement)]
pub struct Check {
    id: gpui_kit::ElementId,
    label: SharedString,
    text: Option<SharedString>,
    is_on: bool,
    is_disabled: bool,
    on_toggle: OnToggle,
}

impl Check {
    pub fn new(
        id: impl Into<gpui_kit::ElementId>,
        label: impl Into<SharedString>,
        is_on: bool,
        on_toggle: impl Fn(bool, &mut Window, &mut App) + 'static,
    ) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            text: None,
            is_on,
            is_disabled: false,
            on_toggle: Box::new(on_toggle),
        }
    }

    pub fn text(mut self, text: impl Into<SharedString>) -> Self {
        self.text = Some(text.into());
        self
    }

    pub fn disabled(mut self, is_disabled: bool) -> Self {
        self.is_disabled = is_disabled;
        self
    }
}

impl RenderOnce for Check {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let tokens = tokens(cx);
        let is_on = self.is_on;
        let (background, edge) = match (is_on, self.is_disabled) {
            (true, false) => (tokens.accent, tokens.accent),
            (true, true) => (tokens.muted, tokens.muted),
            (false, false) => (tokens.panel, tokens.muted),
            (false, true) => (tokens.sunk, tokens.line),
        };
        Press::new(self.id, self.label)
            .role(gpui_kit::Role::CheckBox)
            .aria_toggled(if is_on { Toggled::True } else { Toggled::False })
            .radius(4.)
            .min_h(px(28.))
            .gap(px(7.))
            .disabled(self.is_disabled)
            .on_click(move |_, window, cx| (self.on_toggle)(!is_on, window, cx))
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .size(px(15.))
                    .rounded(px(3.))
                    .border_1()
                    .border_color(edge)
                    .bg(background)
                    .children(is_on.then(|| Icon::Check.sized(12.).text_color(tokens.on_accent))),
            )
            .children(self.text.map(words))
    }
}
