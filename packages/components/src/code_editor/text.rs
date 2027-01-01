use std::cell::Cell;
use std::collections::BTreeSet;
use std::ops::Range;
use std::rc::Rc;

use gpui_kit::component::highlighter::{Diagnostic, DiagnosticSeverity};
use gpui_kit::component::input::{
    EditorState, InputEvent, InputHitArea, LineDecoration, LineDecorationProvider, Position,
    RopeExt as _, TabSize, TextDecoration, TextDecorationCollection,
};
use gpui_kit::prelude::*;
use gpui_kit::{
    App, Context, Entity, EventEmitter, FocusHandle, Focusable, HighlightStyle, Pixels, Point,
    SharedString, Subscription, Window,
};
use pirap_domain::VarName;
use pirap_domain::template::{Placeholder, placeholders};
use pirap_themes::{Scheme, Tokens, look, tokens};

use super::find::Find;
use super::json::{JsonBreak, JsonKind, formatted_json, kinds_around_variables};
use super::suggestions::{Suggester, Suggestions};
use crate::utilities::WayOut;
use crate::variable_field::{Attention, place_in, variable_style};
use crate::{HoldsVariables, KnownNames, VariableEvent, VariablePlace};

const LONGEST_WITH_VARIABLES: usize = 1024 * 1024;
const LONGEST_WITH_KINDS: usize = 256 * 1024;
const LONGEST_WRAPPED: usize = 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CodeLanguage {
    Json,
    JavaScript,
    GraphQl,
    Xml,
    Html,
    Markdown,
    #[default]
    Plain,
}

impl CodeLanguage {
    fn grammar(self) -> &'static str {
        match self {
            Self::Json => "json",
            Self::JavaScript => "javascript",
            Self::GraphQl => "graphql",
            Self::Xml | Self::Html => "html",
            Self::Markdown => "markdown",
            Self::Plain => "text",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CodeProblem {
    pub line: usize,
    pub columns: Option<Range<usize>>,
    pub message: SharedString,
}

impl CodeProblem {
    pub fn at_line(line: usize, message: impl Into<SharedString>) -> Self {
        Self {
            line,
            columns: None,
            message: message.into(),
        }
    }

    pub fn at_columns(
        line: usize,
        columns: Range<usize>,
        message: impl Into<SharedString>,
    ) -> Self {
        Self {
            columns: Some(columns),
            ..Self::at_line(line, message)
        }
    }

    fn place(&self, text: &EditorState) -> Range<Position> {
        let rows = text.text().lines_len();
        let row = self.line.saturating_sub(1).min(rows.saturating_sub(1));
        let line = text.text().slice_line(row).to_string();
        let characters = line.chars().count();
        let columns = self.columns.clone().unwrap_or_else(|| {
            let blank = line.chars().take_while(|one| one.is_whitespace()).count();
            blank + 1..characters + 1
        });
        let start = columns.start.saturating_sub(1).min(characters);
        let end = columns.end.saturating_sub(1).clamp(start, characters);
        let position = |column: usize| {
            let units: usize = line.chars().take(column).map(char::len_utf16).sum();
            Position::new(narrow(row), narrow(units))
        };
        position(start)..position(end)
    }
}

fn narrow(number: usize) -> u32 {
    u32::try_from(number).unwrap_or(u32::MAX)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CodeEvent {
    Changed,
    Focused,
    Blurred,
    CommandEnterPressed,
}

struct Painted {
    names: KnownNames,
    scheme: Scheme,
    is_finding: bool,
}

fn kind_style(kind: JsonKind, tokens: &Tokens) -> HighlightStyle {
    let ink = match kind {
        JsonKind::Key | JsonKind::Word => tokens.violet,
        JsonKind::Text => tokens.green,
        JsonKind::Number => tokens.amber,
        JsonKind::Comment => tokens.muted,
    };
    HighlightStyle::color(ink.into())
}

struct MarkedLine(Rc<Cell<Option<usize>>>);

impl LineDecorationProvider for MarkedLine {
    fn line_decorations(&self, rows: Range<usize>, cx: &App) -> Vec<LineDecoration> {
        let row = self.0.get().and_then(|line| line.checked_sub(1));
        let row = row.filter(|row| rows.contains(row));
        row.map(|row| LineDecoration::new(row).with_background(tokens(cx).amber_bg.into()))
            .into_iter()
            .collect()
    }
}

pub struct CodeText {
    pub(super) state: Entity<EditorState>,
    language: CodeLanguage,
    has_variables: bool,
    variables: Vec<Placeholder>,
    kinds: Vec<(Range<usize>, JsonKind)>,
    variable_paint: TextDecorationCollection,
    kind_paint: TextDecorationCollection,
    painted: Option<Painted>,
    marked: Rc<Cell<Option<usize>>>,
    problems: Vec<CodeProblem>,
    wants_wrap: bool,
    is_wrapped: bool,
    pub(super) find: Option<Find>,
    pub(super) way_out: WayOut,
    attention: Attention,
    _typing: Subscription,
}

impl EventEmitter<CodeEvent> for CodeText {}
impl EventEmitter<VariableEvent> for CodeText {}

impl Focusable for CodeText {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.state.focus_handle(cx)
    }
}

impl CodeText {
    pub fn new(
        language: CodeLanguage,
        text: impl Into<SharedString>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        Self::reading(true, language, text, window, cx)
    }

    pub fn without_variables(
        language: CodeLanguage,
        text: impl Into<SharedString>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        Self::reading(false, language, text, window, cx)
    }

    fn reading(
        has_variables: bool,
        language: CodeLanguage,
        text: impl Into<SharedString>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let text = text.into();
        let is_wrapped = text.len() <= LONGEST_WRAPPED;
        let marked = Rc::new(Cell::new(None));
        let provider = Rc::new(MarkedLine(marked.clone()));
        let state = cx.new(|cx| {
            let mut state = EditorState::new(window, cx)
                .language(language.grammar())
                .line_number(true)
                .folding(false)
                .searchable(false)
                .indent_guides(false)
                .scroll_beyond_last_line(Some(0))
                .soft_wrap(is_wrapped)
                .tab_size(TabSize {
                    tab_size: 2,
                    hard_tabs: false,
                })
                .default_value(text);
            state.create_line_decorations_collection(provider, cx);
            state
        });
        let [variable_paint, kind_paint] = [(), ()].map(|()| {
            state.update(cx, |state, cx| {
                state.create_decorations_collection(Vec::new(), cx)
            })
        });
        let typing = cx.subscribe_in(&state, window, |text, _, event, window, cx| match event {
            InputEvent::Change => text.heard_a_change(window, cx),
            InputEvent::PressEnter {
                secondary: true, ..
            } => cx.emit(CodeEvent::CommandEnterPressed),
            InputEvent::PressEnter {
                secondary: false, ..
            } => {}
            InputEvent::Focus => cx.emit(CodeEvent::Focused),
            InputEvent::Blur => {
                text.way_out.close();
                cx.emit(CodeEvent::Blurred);
            }
        });
        let mut text = Self {
            state,
            language,
            has_variables,
            variables: Vec::new(),
            kinds: Vec::new(),
            variable_paint,
            kind_paint,
            painted: None,
            marked,
            problems: Vec::new(),
            wants_wrap: true,
            is_wrapped,
            find: None,
            way_out: WayOut::new(cx),
            attention: Attention::default(),
            _typing: typing,
        };
        text.read_variables(cx);
        text
    }

    fn heard_a_change(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.wrap(self.wants_wrap && self.can_wrap(cx), window, cx);
        self.read_variables(cx);
        self.check_the_limit_of_find(cx);
        self.marked.set(None);
        self.problems.clear();
        self.way_out.close();
        cx.emit(CodeEvent::Changed);
        cx.emit(VariableEvent::Changed);
        cx.notify();
    }

    fn read_variables(&mut self, cx: &App) {
        let state = self.state.read(cx);
        let length = state.text().len();
        self.variables.clear();
        self.kinds.clear();
        if self.has_variables && length <= LONGEST_WITH_VARIABLES {
            let text = state.value();
            self.variables = placeholders(&text);
            if self.language == CodeLanguage::Json && length <= LONGEST_WITH_KINDS {
                self.kinds = kinds_around_variables(&text);
            }
        }
        self.painted = None;
    }

    pub(super) fn paint_variables(&mut self, names: &KnownNames, cx: &mut Context<Self>) {
        let look = look(cx);
        let is_finding = self.find.is_some();
        let is_painted = self.painted.as_ref().is_some_and(|painted| {
            painted.names.is_same(names)
                && painted.scheme == look.scheme
                && painted.is_finding == is_finding
        });
        if is_painted {
            return;
        }
        let variables = self.variables.iter().map(|variable| {
            let mut style = variable_style(names.is_missing(&variable.name), look.tokens);
            if is_finding {
                style.background_color = None;
            }
            TextDecoration::new(variable.range.clone(), style)
        });
        let kinds = self.kinds.iter().map(|(range, kind)| {
            TextDecoration::new(range.clone(), kind_style(*kind, look.tokens))
        });
        let (variables, kinds) = (variables.collect(), kinds.collect());
        self.painted = Some(Painted {
            names: names.clone(),
            scheme: look.scheme,
            is_finding,
        });
        self.variable_paint.set(variables, cx);
        self.kind_paint.set(kinds, cx);
    }

    pub(super) fn missing_names(&self) -> Vec<String> {
        let Some(Painted { names, .. }) = &self.painted else {
            return Vec::new();
        };
        let used = self.variables.iter().map(|variable| &variable.name);
        let missing: BTreeSet<&VarName> = used.filter(|name| names.is_missing(name)).collect();
        missing.into_iter().map(VarName::to_string).collect()
    }

    fn variable_at(&self, offset: usize) -> Option<&Placeholder> {
        let next = (self.variables).partition_point(|variable| variable.range.start <= offset);
        let variable = self.variables.get(next.checked_sub(1)?)?;
        (offset <= variable.range.end).then_some(variable)
    }

    fn under_the_mouse(&self, cx: &App) -> Option<VariablePlace> {
        let mouse = self.attention.mouse?;
        let state = self.state.read(cx);
        let InputHitArea::Text { offset, .. } = state.hit_test(mouse)?.area else {
            return None;
        };
        let place = place_in(state, self.variable_at(offset)?)?;
        place.bounds.contains(&mouse).then_some(place)
    }

    fn at_the_caret(&self, window: &Window, cx: &App) -> Option<VariablePlace> {
        let state = self.state.read(cx);
        if !state.focus_handle(cx).is_focused(window) || !state.selected_range().is_empty() {
            return None;
        }
        place_in(state, self.variable_at(state.cursor())?)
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

    pub fn variables(&self, cx: &App) -> Vec<Range<usize>> {
        self.variable_paint.get_ranges(cx)
    }

    pub fn colored_around_variables(&self, cx: &App) -> Vec<Range<usize>> {
        self.kind_paint.get_ranges(cx)
    }

    pub fn editor(&self) -> &Entity<EditorState> {
        &self.state
    }

    pub fn text(&self, cx: &App) -> SharedString {
        self.state.read(cx).value()
    }

    pub fn set_text(
        &mut self,
        text: impl Into<SharedString>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let text = text.into();
        let is_wrapped = self.wants_wrap && text.len() <= LONGEST_WRAPPED;
        if !is_wrapped {
            self.wrap(false, window, cx);
        }
        self.forget_what_was_found(cx);
        self.state
            .update(cx, |state, cx| state.set_value(text, window, cx));
        self.look_for(cx);
        self.wrap(is_wrapped, window, cx);
        self.read_variables(cx);
        self.marked.set(None);
        self.problems.clear();
        cx.notify();
    }

    pub fn append_lines(&mut self, added: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.state.update(cx, |state, cx| {
            let text = state.value();
            let broken = text.is_empty() || text.ends_with('\n');
            let lead = if broken { "" } else { "\n" };
            let end = state.text().len();
            state.set_selected_range(end..end, cx);
            state.insert(format!("{lead}{added}"), window, cx);
        });
    }

    pub fn language(&self) -> CodeLanguage {
        self.language
    }

    pub fn set_language(&mut self, language: CodeLanguage, cx: &mut Context<Self>) {
        if self.language != language {
            self.language = language;
            self.state.update(cx, |state, cx| {
                state.set_highlighter(language.grammar(), cx)
            });
            self.read_variables(cx);
            self.mark_line(None, cx);
            self.set_problems(Vec::new(), cx);
            cx.notify();
        }
    }

    pub fn set_line_numbers(
        &mut self,
        has_line_numbers: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.state.update(cx, |state, cx| {
            state.set_line_number(has_line_numbers, window, cx);
        });
    }

    pub fn is_wrapped(&self) -> bool {
        self.is_wrapped
    }

    pub fn can_wrap(&self, cx: &App) -> bool {
        self.state.read(cx).text().len() <= LONGEST_WRAPPED
    }

    pub fn set_wrapped(&mut self, is_wrapped: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.wants_wrap = is_wrapped;
        self.wrap(is_wrapped && self.can_wrap(cx), window, cx);
    }

    fn wrap(&mut self, is_wrapped: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_wrapped != is_wrapped {
            self.is_wrapped = is_wrapped;
            self.state
                .update(cx, |state, cx| state.set_soft_wrap(is_wrapped, window, cx));
            cx.notify();
        }
    }

    pub fn problems(&self) -> &[CodeProblem] {
        &self.problems
    }

    pub fn set_problems(&mut self, problems: Vec<CodeProblem>, cx: &mut Context<Self>) {
        self.state.update(cx, |state, cx| {
            let found: Vec<Diagnostic> = problems
                .iter()
                .map(|problem| {
                    Diagnostic::new(problem.place(state), problem.message.clone())
                        .with_severity(DiagnosticSeverity::Error)
                })
                .collect();
            if let Some(shown) = state.diagnostics_mut() {
                shown.clear();
                shown.extend(found);
            }
            cx.notify();
        });
        self.problems = problems;
        cx.notify();
    }

    pub fn marked_line(&self) -> Option<usize> {
        self.marked.get()
    }

    pub fn mark_line(&mut self, line: Option<usize>, cx: &mut Context<Self>) {
        if self.marked.replace(line) != line {
            self.state.update(cx, |_, cx| cx.notify());
            cx.notify();
        }
    }

    pub fn jump_to(&mut self, line: usize, window: &mut Window, cx: &mut Context<Self>) {
        let start = Position::new(narrow(line.saturating_sub(1)), 0);
        self.state.update(cx, |state, cx| {
            state.set_cursor_position(start, window, cx);
        });
    }

    pub fn caret_line(&self, cx: &App) -> usize {
        let position = self.state.read(cx).cursor_position();
        position.line as usize + 1
    }

    pub fn format(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Result<(), JsonBreak> {
        if self.language != CodeLanguage::Json {
            return Ok(());
        }
        let text = self.text(cx);
        let formatted = formatted_json(&text)?;
        if formatted != text.as_ref() {
            let line = self.caret_line(cx);
            self.state.update(cx, |state, cx| {
                state.replace_all(formatted, window, cx);
                let start = Position::new(narrow(line - 1), 0);
                let caret = state.text().position_to_offset(&start);
                state.set_selected_range(caret..caret, cx);
            });
        }
        Ok(())
    }

    pub fn suggest(
        &mut self,
        suggest: impl Fn(&str, usize, &App) -> Suggestions + 'static,
        cx: &mut Context<Self>,
    ) {
        self.state.update(cx, |state, cx| {
            state.lsp_mut().completion_provider = Some(Rc::new(Suggester(Rc::new(suggest))));
            state.refresh(cx);
        });
    }

    pub fn focus(&self, window: &mut Window, cx: &mut Context<Self>) {
        self.state.update(cx, |state, cx| state.focus(window, cx));
    }
}

impl HoldsVariables for CodeText {
    fn place_now(&self, place: &VariablePlace, cx: &App) -> Option<VariablePlace> {
        let same = self.variable_at(place.range.start)?;
        let is_same = same.range == place.range && same.name == place.name;
        is_same.then(|| place_in(self.state.read(cx), same))?
    }
}
