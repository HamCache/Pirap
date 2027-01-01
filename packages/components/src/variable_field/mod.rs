mod attention;
mod text;

use gpui_kit::component::input::{Copy, Cut, Input, MoveDown};
use gpui_kit::prelude::*;
use gpui_kit::{
    App, ClipboardItem, Entity, Focusable as _, KeyDownEvent, MouseMoveEvent, Pixels, Point,
    SharedString, Window, canvas, div, px,
};
use pirap_text::{Msg, without_word_ends};
use pirap_themes::{CODE_FAMILY, tokens};

pub(crate) use attention::{Attention, place_in};
pub(crate) use text::variable_style;
pub use text::{HoldsVariables, KnownNames, VariableEvent, VariablePlace, VariableText};

use crate::field::OnPaste;
use crate::words;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Look {
    Framed,
    Cell,
    Bare,
}

pub(crate) fn edits_the_variable(event: &KeyDownEvent) -> bool {
    let held = &event.keystroke.modifiers;
    event.keystroke.key == "enter" && held.alt && held.number_of_modifiers() == 1
}

pub(crate) fn resting(event: &MouseMoveEvent) -> Option<Point<Pixels>> {
    event.pressed_button.is_none().then_some(event.position)
}

#[derive(IntoElement)]
pub struct VariableField {
    text: Entity<VariableText>,
    id: SharedString,
    label: SharedString,
    hint: SharedString,
    names: KnownNames,
    look: Look,
    text_size: f32,
    is_words: bool,
    is_struck: bool,
    is_wrong: bool,
    is_disabled: bool,
    on_paste: Option<OnPaste>,
}

impl VariableField {
    pub fn new(
        id: impl Into<SharedString>,
        label: impl Into<SharedString>,
        text: &Entity<VariableText>,
    ) -> Self {
        Self {
            text: text.clone(),
            id: id.into(),
            label: label.into(),
            hint: SharedString::default(),
            names: KnownNames::default(),
            look: Look::Framed,
            text_size: 12.5,
            is_words: false,
            is_struck: false,
            is_wrong: false,
            is_disabled: false,
            on_paste: None,
        }
    }

    pub fn hint(mut self, hint: impl Into<SharedString>) -> Self {
        self.hint = hint.into();
        self
    }

    pub fn names(mut self, names: &KnownNames) -> Self {
        self.names = names.clone();
        self
    }

    pub fn in_a_cell(mut self) -> Self {
        self.look = Look::Cell;
        self
    }

    pub fn bare(mut self) -> Self {
        self.look = Look::Bare;
        self
    }

    pub fn text_size(mut self, pixels: f32) -> Self {
        self.text_size = pixels;
        self
    }

    pub fn words(mut self) -> Self {
        self.is_words = true;
        self
    }

    pub fn struck(mut self, is_struck: bool) -> Self {
        self.is_struck = is_struck;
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

    pub fn on_paste(
        mut self,
        takes: impl Fn(&ClipboardItem, &mut Window, &mut App) -> bool + 'static,
    ) -> Self {
        self.on_paste = Some(Box::new(takes));
        self
    }

    fn spoken_label(&self, missing: &[SharedString], cx: &App) -> SharedString {
        if missing.is_empty() {
            return self.label.clone();
        }
        Msg::VariableMissingIn {
            label: self.label.to_string(),
            names: missing.join(", "),
        }
        .text(cx)
    }
}

impl RenderOnce for VariableField {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let tokens = tokens(cx);
        self.text.update(cx, |text, cx| {
            text.show_hint(&without_word_ends(&self.hint), window, cx);
            text.paint_variables(&self.names, self.is_struck, cx);
        });
        let missing = self.text.read(cx).missing_names();
        let label = self.spoken_label(&missing, cx);
        let input = self.text.read(cx).input().clone();
        let is_code = !self.is_words && input.read(cx).text().len() > 0;
        let is_focused = input.focus_handle(cx).is_focused(window);
        let edge = match (self.is_wrong, is_focused) {
            (true, _) => tokens.red,
            (false, true) => tokens.accent,
            (false, false) => tokens.line,
        };
        let (entered, edited, moved, left, painted) = (
            self.text.clone(),
            self.text.clone(),
            self.text.clone(),
            self.text.clone(),
            self.text.clone(),
        );
        let (pasted, takes, is_disabled) = (self.text.clone(), self.on_paste, self.is_disabled);
        let (copied, cut) = (self.text.clone(), self.text.clone());
        let line = Input::new(&input)
            .id(self.id.clone())
            .aria_label(without_word_ends(&label))
            .appearance(false)
            .disabled(self.is_disabled)
            .px(px(0.))
            .w_full()
            .text_size(px(self.text_size))
            .when(is_code, |input| input.font_family(CODE_FAMILY))
            .on_paste(move |clip, window, cx| {
                takes.as_ref().is_some_and(|takes| takes(clip, window, cx))
                    || !is_disabled
                        && pasted.update(cx, |text, cx| text.paste_marked(clip, window, cx))
            });
        let after_paint = canvas(
            |_, _, _| {},
            move |_, (), window, cx| {
                painted.update(cx, |text, cx| text.look_again(window, cx));
            },
        );
        let word = (!missing.is_empty() && self.look != Look::Cell).then(|| {
            words(Msg::VariableMissing.text(cx))
                .flex_none()
                .pl(px(8.))
                .text_size(px(11.5))
                .text_color(tokens.red)
        });
        div()
            .id(SharedString::from(format!("{}-frame", self.id)))
            .capture_action(move |_: &MoveDown, _, cx| {
                if entered.update(cx, |text, cx| text.enter(cx)) {
                    cx.stop_propagation();
                }
            })
            .capture_key_down(move |event, _, cx| {
                if edits_the_variable(event) && edited.update(cx, |text, cx| text.enter(cx)) {
                    cx.stop_propagation();
                }
            })
            .capture_action(move |_: &Copy, window, cx| {
                if copied.update(cx, |text, cx| text.copy_marked(false, window, cx)) {
                    cx.stop_propagation();
                }
            })
            .capture_action(move |_: &Cut, window, cx| {
                if cut.update(cx, |text, cx| text.copy_marked(!is_disabled, window, cx)) {
                    cx.stop_propagation();
                }
            })
            .on_mouse_move(move |event: &MouseMoveEvent, _, cx| {
                moved.update(cx, |text, cx| text.point(resting(event), cx));
            })
            .on_hover(move |is_inside, _, cx| {
                if !is_inside {
                    left.update(cx, |text, cx| text.point(None, cx));
                }
            })
            .relative()
            .flex()
            .items_center()
            .w_full()
            .min_w_0()
            .map(|frame| match self.look {
                Look::Framed => frame
                    .min_h(px(32.))
                    .px(px(10.))
                    .rounded(px(8.))
                    .border_1()
                    .border_color(edge)
                    .bg(tokens.panel)
                    .hover(|style| style.border_color(tokens.accent)),
                Look::Cell => frame
                    .h(px(28.))
                    .px(px(2.))
                    .rounded(px(5.))
                    .border_2()
                    .border_color(if is_focused {
                        edge
                    } else {
                        gpui_kit::transparent_black().into()
                    }),
                Look::Bare => frame.min_h(px(32.)),
            })
            .child(div().flex_1().min_w_0().child(line))
            .children(word)
            .child(after_paint.absolute().size_0())
    }
}
