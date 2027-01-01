mod find;
mod json;
mod suggestions;
mod text;

use gpui_kit::component::input::{
    Editor, Escape, GutterStyle, IndentInline, OutdentInline, Search,
};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Entity, Focusable as _, KeyDownEvent, MouseMoveEvent, Role, SharedString,
    Window, canvas, div, px, relative,
};
use pirap_icons::Icon;
use pirap_text::{Msg, without_word_ends};
use pirap_themes::{CODE_FAMILY, tokens};

pub use json::{JsonBreak, formatted_json};
pub use suggestions::{Suggestion, Suggestions};
pub use text::{CodeEvent, CodeLanguage, CodeProblem, CodeText};

use crate::variable_field::{edits_the_variable, resting};
use crate::{KnownNames, Press, words};
use find::find_bar;

const TEXT: f32 = 13.;
const LEADING: f32 = 1.75;

#[derive(IntoElement)]
pub struct CodeEditor {
    id: SharedString,
    label: SharedString,
    text: Entity<CodeText>,
    names: KnownNames,
    is_read_only: bool,
}

impl CodeEditor {
    pub fn new(
        id: impl Into<SharedString>,
        label: impl Into<SharedString>,
        text: &Entity<CodeText>,
    ) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            text: text.clone(),
            names: KnownNames::default(),
            is_read_only: false,
        }
    }

    pub fn names(mut self, names: &KnownNames) -> Self {
        self.names = names.clone();
        self
    }

    pub fn read_only(mut self, is_read_only: bool) -> Self {
        self.is_read_only = is_read_only;
        self
    }

    fn spoken_label(&self, cx: &App) -> SharedString {
        let missing = self.text.read(cx).missing_names();
        let label = if missing.is_empty() {
            self.label.clone()
        } else {
            Msg::VariableMissingIn {
                label: self.label.to_string(),
                names: missing.join(", "),
            }
            .text(cx)
        };
        let label = match self.text.read(cx).marked_line() {
            Some(line) => Msg::CodeMarked {
                label: label.to_string(),
                line: line.to_string(),
            }
            .text(cx),
            None => label,
        };
        if self.is_read_only {
            return label;
        }
        Msg::CodeLeave {
            label: label.to_string(),
        }
        .text(cx)
    }

    fn problem(&self, cx: &App) -> Option<AnyElement> {
        let problem = self.text.read(cx).problems().first()?;
        let tokens = tokens(cx);
        let line = problem.line;
        let message = Msg::CodeProblem {
            line: line.to_string(),
            message: problem.message.to_string(),
        }
        .text(cx);
        let text = self.text.clone();
        let strip = Press::new(
            SharedString::from(format!("{}-problem", self.id)),
            message.clone(),
        )
        .ring_inside()
        .radius(0.)
        .w_full()
        .flex_none()
        .justify_start()
        .gap(px(8.))
        .px(px(12.))
        .py(px(7.))
        .bg(tokens.red_bg)
        .text_color(tokens.red)
        .on_click(move |_, window, cx| {
            text.update(cx, |text, cx| text.jump_to(line, window, cx));
        })
        .child(Icon::Warning.sized(15.).text_color(tokens.red))
        .child(words(message).flex_1().min_w_0());
        let alert = div()
            .id(SharedString::from(format!("{}-alert", self.id)))
            .role(Role::Alert)
            .flex_none()
            .w_full()
            .child(strip);
        Some(alert.into_any_element())
    }

    fn code(&self, cx: &App) -> Editor {
        let state = self.text.read(cx).state.clone();
        Editor::new(&state)
            .aria_label(without_word_ends(&self.spoken_label(cx)))
            .appearance(false)
            .bordered(false)
            .readonly(self.is_read_only)
            .gutter_style(GutterStyle::default().with_gap(px(14.)))
            .h(relative(1.))
            .font_family(CODE_FAMILY)
            .text_size(px(TEXT))
            .line_height(relative(LEADING))
    }
}

fn leave(text: &Entity<CodeText>, forward: bool, window: &mut Window, cx: &mut App) {
    if !text.read(cx).leaves_with_tab {
        return;
    }
    cx.stop_propagation();
    if forward {
        window.focus_next(cx);
    } else {
        window.focus_prev(cx);
    }
}

fn on_key(text: &Entity<CodeText>, event: &KeyDownEvent, window: &mut Window, cx: &mut App) {
    let keys = &event.keystroke.modifiers;
    if event.keystroke.key != "g" || !keys.platform || !text.read(cx).is_finding() {
        return;
    }
    let forward = !keys.shift;
    text.update(cx, |text, cx| text.find_next(forward, cx));
    cx.stop_propagation();
    window.prevent_default();
}

impl RenderOnce for CodeEditor {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        self.text
            .update(cx, |text, cx| text.paint_variables(&self.names, cx));
        let tokens = tokens(cx);
        let is_marked =
            self.text.focus_handle(cx).is_focused(window) && window.last_input_was_keyboard();
        let (moved, left, entered, painted) = (
            self.text.clone(),
            self.text.clone(),
            self.text.clone(),
            self.text.clone(),
        );
        let after_paint = canvas(
            |_, _, _| {},
            move |_, (), window, cx| {
                painted.update(cx, |text, cx| text.look_again(window, cx));
            },
        );
        let (on, back, escaped, finding, keys) = (
            self.text.clone(),
            self.text.clone(),
            self.text.clone(),
            self.text.clone(),
            self.text.clone(),
        );
        let code = div()
            .id(SharedString::from(format!("{}-code", self.id)))
            .capture_action(move |_: &IndentInline, window, cx| {
                leave(&on, true, window, cx);
            })
            .capture_action(move |_: &OutdentInline, window, cx| {
                leave(&back, false, window, cx);
            })
            .capture_action(move |_: &Escape, _, cx| {
                escaped.update(cx, |text, _| text.leaves_with_tab = true);
            })
            .capture_key_down(move |event, _, cx| {
                if edits_the_variable(event) && entered.update(cx, |text, cx| text.enter(cx)) {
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
            .flex_1()
            .min_h_0()
            .w_full()
            .border_1()
            .border_color(if is_marked {
                tokens.accent.into()
            } else {
                gpui_kit::transparent_black()
            })
            .child(self.code(cx))
            .child(after_paint.absolute().size_0());
        div()
            .id(self.id.clone())
            .on_action(move |_: &Search, window, cx| {
                finding.update(cx, |text, cx| text.open_find(window, cx));
            })
            .on_key_down(move |event, window, cx| on_key(&keys, event, window, cx))
            .flex()
            .flex_col()
            .size_full()
            .min_h_0()
            .min_w_0()
            .children(find_bar(&self.id, &self.text, cx))
            .child(code)
            .children(self.problem(cx))
    }
}
