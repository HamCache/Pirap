use std::collections::BTreeSet;
use std::ops::Range;
use std::rc::Rc;

use gpui_kit::component::input::{InputEvent, InputState, TextDecoration};
use gpui_kit::prelude::*;
use gpui_kit::{
    App, Bounds, ClipboardItem, Context, Entity, EventEmitter, FocusHandle, Focusable,
    HighlightStyle, Pixels, Point, SharedString, StrikethroughStyle, Subscription, UnderlineStyle,
    Window, px,
};
use pirap_domain::VarName;
use pirap_domain::template::{Placeholder, placeholders};
use pirap_themes::{Scheme, Tokens, look};

use super::attention::{Attention, place_in};

const MARKS: [(char, char); 3] = [('\n', '␊'), ('\r', '␍'), ('\t', '␉')];

fn marked(text: &str) -> String {
    let mark = |one| (MARKS.iter().find(|(real, _)| *real == one)).map_or(one, |(_, mark)| *mark);
    text.chars().map(mark).collect()
}

fn unmarked(text: &str) -> String {
    let real = |one| (MARKS.iter().find(|(_, mark)| *mark == one)).map_or(one, |(real, _)| *real);
    text.chars().map(real).collect()
}

fn without_one_line_end(text: &str) -> &str {
    ["\r\n", "\n", "\r"]
        .iter()
        .find_map(|end| text.strip_suffix(end))
        .unwrap_or(text)
}

#[derive(Debug, Clone, Default)]
pub struct KnownNames(Option<Rc<BTreeSet<VarName>>>);

impl KnownNames {
    pub(crate) fn is_missing(&self, name: &VarName) -> bool {
        self.0.as_ref().is_some_and(|names| !names.contains(name))
    }

    pub(crate) fn is_same(&self, other: &Self) -> bool {
        match (&self.0, &other.0) {
            (Some(one), Some(other)) => Rc::ptr_eq(one, other),
            (None, None) => true,
            (Some(_), None) | (None, Some(_)) => false,
        }
    }
}

impl FromIterator<VarName> for KnownNames {
    fn from_iter<T: IntoIterator<Item = VarName>>(names: T) -> Self {
        Self(Some(Rc::new(names.into_iter().collect())))
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct VariablePlace {
    pub name: VarName,
    pub range: Range<usize>,
    pub bounds: Bounds<Pixels>,
}

pub trait HoldsVariables: Focusable + EventEmitter<VariableEvent> + Sized {
    fn place_now(&self, place: &VariablePlace, cx: &App) -> Option<VariablePlace>;
}

#[derive(Debug, Clone, PartialEq)]
pub enum VariableEvent {
    Changed,
    Focused,
    Blurred,
    EnterPressed { with_command: bool },
    Pointed(Option<VariablePlace>),
    Reached(Option<VariablePlace>),
    Entered(VariablePlace),
}

#[derive(Clone)]
struct Paint {
    names: KnownNames,
    is_struck: bool,
    scheme: Scheme,
}

impl Paint {
    fn is_same(&self, other: &Self) -> bool {
        self.names.is_same(&other.names)
            && self.is_struck == other.is_struck
            && self.scheme == other.scheme
    }
}

pub struct VariableText {
    input: Entity<InputState>,
    has_variables: bool,
    variables: Vec<Placeholder>,
    painted: Option<Paint>,
    attention: Attention,
    _typing: Subscription,
}

impl EventEmitter<VariableEvent> for VariableText {}

impl Focusable for VariableText {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.input.focus_handle(cx)
    }
}

pub(crate) fn variable_style(is_missing: bool, tokens: &Tokens) -> HighlightStyle {
    let (ink, background) = if is_missing {
        (tokens.red, tokens.red_bg)
    } else {
        (tokens.accent, tokens.tint)
    };
    HighlightStyle {
        color: Some(ink.into()),
        background_color: Some(background.into()),
        underline: is_missing.then(|| UnderlineStyle {
            thickness: px(1.),
            color: Some(ink.into()),
            wavy: false,
        }),
        ..HighlightStyle::default()
    }
}

impl VariableText {
    pub fn new(text: impl Into<SharedString>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self::reading(true, text, window, cx)
    }

    pub fn without_variables(
        text: impl Into<SharedString>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        Self::reading(false, text, window, cx)
    }

    fn reading(
        has_variables: bool,
        text: impl Into<SharedString>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let input = cx.new(|cx| InputState::new(window, cx).default_value(marked(&text.into())));
        let typing = cx.subscribe(&input, |text, _, event, cx| match event {
            InputEvent::Change => {
                text.read_variables(cx);
                cx.emit(VariableEvent::Changed);
            }
            InputEvent::PressEnter { secondary, .. } => cx.emit(VariableEvent::EnterPressed {
                with_command: *secondary,
            }),
            InputEvent::Focus => cx.emit(VariableEvent::Focused),
            InputEvent::Blur => cx.emit(VariableEvent::Blurred),
        });
        let mut text = Self {
            input,
            has_variables,
            variables: Vec::new(),
            painted: None,
            attention: Attention::default(),
            _typing: typing,
        };
        text.read_variables(cx);
        text
    }

    pub(super) fn show_hint(&self, hint: &SharedString, window: &mut Window, cx: &mut App) {
        if self.input.read(cx).presentation().placeholder() != hint {
            self.input.update(cx, |input, cx| {
                input.set_placeholder(hint.clone(), window, cx);
            });
        }
    }

    pub fn input(&self) -> &Entity<InputState> {
        &self.input
    }

    pub fn text(&self, cx: &App) -> SharedString {
        let shown = self.shown(cx);
        if MARKS.iter().any(|(_, mark)| shown.contains(*mark)) {
            unmarked(&shown).into()
        } else {
            shown
        }
    }

    fn shown(&self, cx: &App) -> SharedString {
        self.input.read(cx).value()
    }

    pub fn set_text(
        &mut self,
        text: impl Into<SharedString>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let text = text.into();
        if self.text(cx) != text {
            let shown = marked(&text);
            self.input
                .update(cx, |input, cx| input.set_value(shown, window, cx));
            self.read_variables(cx);
            cx.notify();
        }
    }

    pub(super) fn paste_marked(
        &self,
        clip: &ClipboardItem,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(text) = clip.text() else {
            return false;
        };
        if !text.contains(MARKS.map(|(real, _)| real)) {
            return false;
        }
        let shown = marked(without_one_line_end(&text));
        self.input
            .update(cx, |input, cx| input.replace(shown, window, cx));
        true
    }

    pub(super) fn copy_marked(
        &self,
        then_remove: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let selected = self.input.read(cx).selected_value();
        let real = unmarked(&selected);
        if real == selected.as_ref() {
            return false;
        }
        cx.write_to_clipboard(ClipboardItem::new_string(real));
        if then_remove {
            self.input
                .update(cx, |input, cx| input.replace("", window, cx));
        }
        true
    }

    pub fn focus(&self, window: &mut Window, cx: &mut Context<Self>) {
        self.input.update(cx, |input, cx| input.focus(window, cx));
    }

    fn read_variables(&mut self, cx: &App) {
        if self.has_variables {
            self.variables = placeholders(&self.shown(cx));
        }
        self.painted = None;
    }

    pub(super) fn missing_names(&self) -> Vec<SharedString> {
        let Some(paint) = &self.painted else {
            return Vec::new();
        };
        let missing: BTreeSet<&VarName> = self
            .variables
            .iter()
            .map(|variable| &variable.name)
            .filter(|name| paint.names.is_missing(name))
            .collect();
        missing
            .into_iter()
            .map(|name| SharedString::from(name.to_string()))
            .collect()
    }

    pub(super) fn paint_variables(
        &mut self,
        names: &KnownNames,
        is_struck: bool,
        cx: &mut Context<Self>,
    ) {
        let look = look(cx);
        let paint = Paint {
            names: names.clone(),
            is_struck,
            scheme: look.scheme,
        };
        if (self.painted.as_ref()).is_some_and(|painted| painted.is_same(&paint)) {
            return;
        }
        let decorations = if is_struck {
            let line = HighlightStyle {
                color: Some(look.tokens.muted.into()),
                strikethrough: Some(StrikethroughStyle {
                    thickness: px(1.),
                    color: None,
                }),
                ..HighlightStyle::default()
            };
            vec![TextDecoration::new(0..self.shown(cx).len(), line)]
        } else {
            self.variables
                .iter()
                .map(|variable| {
                    let style = variable_style(names.is_missing(&variable.name), look.tokens);
                    TextDecoration::new(variable.range.clone(), style)
                })
                .collect()
        };
        self.input
            .update(cx, |input, cx| input.set_decorations(decorations, cx));
        self.painted = Some(paint);
    }

    fn place(&self, variable: &Placeholder, cx: &App) -> Option<VariablePlace> {
        place_in(self.input.read(cx), variable)
    }

    fn under_the_mouse(&self, cx: &App) -> Option<VariablePlace> {
        let mouse = self.attention.mouse?;
        self.variables
            .iter()
            .filter_map(|variable| self.place(variable, cx))
            .find(|place| place.bounds.contains(&mouse))
    }

    fn at_the_caret(&self, window: &Window, cx: &App) -> Option<VariablePlace> {
        let input = self.input.read(cx);
        if !input.focus_handle(cx).is_focused(window) || !input.selected_range().is_empty() {
            return None;
        }
        let caret = input.cursor();
        let holds = |variable: &&Placeholder| variable.range.contains(&caret);
        let ends = |variable: &&Placeholder| variable.range.end == caret;
        let variable =
            (self.variables.iter().find(holds)).or_else(|| self.variables.iter().find(ends))?;
        self.place(variable, cx)
    }

    pub(super) fn point(&mut self, mouse: Option<Point<Pixels>>, cx: &mut Context<Self>) {
        self.attention.mouse = mouse;
        let pointed = self.under_the_mouse(cx);
        if let Some(event) = self.attention.point(pointed) {
            cx.emit(event);
        }
    }

    pub(super) fn look_again(&mut self, window: &Window, cx: &mut Context<Self>) {
        self.point(self.attention.mouse, cx);
        let reached = self.at_the_caret(window, cx);
        if let Some(event) = self.attention.reach(reached) {
            cx.emit(event);
        }
    }

    pub(super) fn enter(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(place) = self.attention.reached.clone() else {
            return false;
        };
        cx.emit(VariableEvent::Entered(place));
        true
    }
}

impl HoldsVariables for VariableText {
    fn place_now(&self, place: &VariablePlace, cx: &App) -> Option<VariablePlace> {
        let mut variables = self.variables.iter();
        let same = variables.find(|one| one.range == place.range && one.name == place.name)?;
        self.place(same, cx)
    }
}
