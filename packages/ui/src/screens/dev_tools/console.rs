use gpui_kit::base::input::InputState;
use gpui_kit::base::{SelectableText, TestSupportExt as _, TextSelection, input};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, ClipboardItem, Context, Entity, FocusHandle, FollowMode, FontWeight,
    KeyDownEvent, ListAlignment, ListState, Role, SharedString, Window, div, list, px,
};
use pirap_application::ports::{LineKind, ScriptMoment};
use pirap_application::session::{
    ConsoleFilter, ConsoleRow, FoundRows, FoundUpTo, WorkspaceSession,
};
use pirap_components::{Button, Named as _, Press, focus_ring, words};
use pirap_domain::{DocPath, Timestamp};
use pirap_icons::Icon;
use pirap_text::{Moment, Msg, without_word_ends};
use pirap_themes::{CODE_FAMILY, tokens};

use super::found::{Change, Filter, Found};
use super::{DevTools, filter_switch, no_entries, toolbar};

const TIME_WIDTH: f32 = 92.;
const LEVEL_WIDTH: f32 = 18.;
const PLACE_WIDTH: f32 = 300.;
const OVERDRAW: f32 = 200.;
const TEXT_SIZE: f32 = 12.5;
const SMALL: f32 = 12.;

#[derive(Debug, Clone, PartialEq)]
pub struct ConsoleEntry {
    pub id: u64,
    pub at: Timestamp,
    pub request: DocPath,
    pub moves_seen: usize,
    pub document: DocPath,
    pub title: String,
    pub moment: ScriptMoment,
    pub line: Option<u32>,
    pub kind: LineKind,
    pub text: SharedString,
    pub is_cut: bool,
}

impl ConsoleEntry {
    fn of(row: &ConsoleRow) -> Self {
        let printed = &row.printed;
        Self {
            id: row.id,
            at: printed.at,
            request: row.request.clone(),
            moves_seen: row.moves_seen,
            document: printed.place.document.clone(),
            title: printed.place.title.clone(),
            moment: printed.place.moment,
            line: printed.line,
            kind: printed.kind,
            text: printed.text.to_string().into(),
            is_cut: row.is_cut,
        }
    }

    fn place(&self) -> SharedString {
        let moment = match self.moment {
            ScriptMoment::BeforeRequest => "Pre-request",
            ScriptMoment::AfterAnswer => "Post-response",
        };
        match self.line {
            Some(line) => format!("{} \u{b7} {moment}:{line}", self.title).into(),
            None => format!("{} \u{b7} {moment}", self.title).into(),
        }
    }

    fn line_of_the_request(&self) -> Option<(ScriptMoment, u32)> {
        let is_in_the_request = self.document == self.request;
        let line = self.line.filter(|_| is_in_the_request)?;
        Some((self.moment, line))
    }
}

fn clock_with_millis(at: Timestamp, cx: &App) -> SharedString {
    let millis = at.as_millis().rem_euclid(1000);
    format!("{}.{millis:03}", Moment::new(at, cx).clock()).into()
}

pub(super) struct Console {
    pub(super) found: Found<ConsoleFilter>,
    samples: Vec<ConsoleEntry>,
    list: ListState,
    focus: FocusHandle,
    current: Option<u64>,
}

impl Console {
    pub(super) fn new(search: Entity<InputState>, cx: &mut Context<DevTools>) -> Self {
        let list = ListState::new(0, ListAlignment::Top, px(OVERDRAW));
        list.set_follow_mode(FollowMode::Tail);
        Self {
            found: Found::new(search),
            samples: Vec::new(),
            list,
            focus: cx.focus_handle().tab_stop(true),
            current: None,
        }
    }

    pub(super) fn forget(&mut self) {
        self.found.forget();
        self.samples.clear();
        self.list.splice(0..self.list.item_count(), 0);
        self.current = None;
    }

    #[cfg(any(feature = "dev", debug_assertions))]
    pub(super) fn show_samples(&mut self, samples: Vec<ConsoleEntry>) {
        self.forget();
        self.found.ids = samples.iter().map(|sample| sample.id).collect();
        self.found.is_log_empty = samples.is_empty();
        self.list.reset(samples.len());
        self.samples = samples;
    }

    fn index_of_the_current(&self) -> Option<usize> {
        self.found.index_of(self.current?)
    }
}

impl Filter for ConsoleFilter {
    fn part(tools: &mut DevTools) -> &mut Found<Self> {
        &mut tools.console.found
    }

    fn show(tools: &mut DevTools, rows: FoundRows) {
        let console = &mut tools.console;
        match console.found.take(rows) {
            Change::All => console.list.reset(console.found.ids.len()),
            Change::Ends { gone, kept, added } => {
                console.list.splice(0..gone, 0);
                console.list.splice(kept..kept, added);
            }
        }
    }

    fn find(self, session: &WorkspaceSession, search: &str, since: Option<FoundUpTo>) -> FoundRows {
        session.find_in_console(self, search, since)
    }
}

impl DevTools {
    fn console_entry(&self, id: u64) -> Option<ConsoleEntry> {
        match &self.session {
            Some(session) => Some(ConsoleEntry::of(&*session.console_row(id)?)),
            None => self
                .console
                .samples
                .iter()
                .find(|one| one.id == id)
                .cloned(),
        }
    }

    fn pick_console_filter(&mut self, filter: ConsoleFilter, cx: &mut Context<Self>) {
        self.console.found.filter = filter;
        self.read_again(cx);
    }

    fn clear_the_console(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(session) = &self.session {
            session.clear_console();
        }
        self.console.forget();
        window.focus(&self.console.focus, cx);
        self.read_again(cx);
    }

    fn open_line(&mut self, id: u64, cx: &mut Context<Self>) {
        self.console.current = Some(id);
        if let Some(row) = self.console_entry(id) {
            let at = row.line_of_the_request();
            self.open_where_it_is_now(&row.request, row.moves_seen, at, cx);
        }
        cx.notify();
    }

    fn step_to(&mut self, index: usize, cx: &mut Context<Self>) {
        if let Some(id) = self.console.found.ids.get(index) {
            self.console.current = Some(*id);
            self.console.list.scroll_to_reveal_item(index);
            cx.notify();
        }
    }

    fn on_console_key(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let last = self.console.found.ids.len().saturating_sub(1);
        let at = self.console.index_of_the_current();
        match event.keystroke.key.as_str() {
            "up" => self.step_to(at.map_or(last, |at| at.saturating_sub(1)), cx),
            "down" => self.step_to(at.map_or(0, |at| (at + 1).min(last)), cx),
            "home" => self.step_to(0, cx),
            "end" => self.step_to(last, cx),
            "enter" => {
                if let Some(id) = self.console.current {
                    self.open_line(id, cx);
                }
            }
            _ => return,
        }
        cx.stop_propagation();
    }

    fn copy_the_current_line(
        &mut self,
        _: &input::Copy,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let current = self.console.index_of_the_current();
        let id = current.and_then(|index| self.console.found.ids.get(index));
        let row = id.and_then(|id| self.console_entry(*id));
        match row {
            Some(row) if TextSelection::selected_text(window, cx).is_empty() => {
                let text = without_word_ends(&row.text);
                cx.write_to_clipboard(ClipboardItem::new_string(text.to_string()));
            }
            _ => cx.propagate(),
        }
    }

    fn console_line(&mut self, index: usize, cx: &mut Context<Self>) -> AnyElement {
        let id = self.console.found.ids.get(index);
        let Some(row) = id.and_then(|id| self.console_entry(*id)) else {
            return div().into_any_element();
        };
        let tokens = tokens(cx);
        let id = row.id;
        let (level, wash, ink, icon) = match row.kind {
            LineKind::Log | LineKind::Info => (Msg::DevToolsMessages, None, tokens.ink, None),
            LineKind::Warn => (
                Msg::DevToolsWarnings,
                Some(tokens.amber_bg),
                tokens.ink,
                Some((Icon::Warning, tokens.amber)),
            ),
            LineKind::Error => (
                Msg::DevToolsErrors,
                Some(tokens.red_bg),
                tokens.red,
                Some((Icon::Close, tokens.red)),
            ),
        };
        let time = clock_with_millis(row.at, cx);
        let place = row.place();
        let level = level.text(cx);
        let named = format!("{time} {level} {} {place}", row.text);
        let is_current = self.console.current == Some(id);
        let cut = row.is_cut.then(|| {
            words(Msg::DevToolsCut.text(cx))
                .text_size(px(SMALL))
                .text_color(tokens.muted)
        });
        div()
            .id(("dev-line", id))
            .test_support()
            .role(Role::ListItem)
            .named(without_word_ends(&named.into()))
            .w_full()
            .flex()
            .items_start()
            .gap(px(8.))
            .px(px(14.))
            .py(px(4.))
            .border_b_1()
            .border_color(tokens.line)
            .text_size(px(TEXT_SIZE))
            .when_some(wash, |line, wash| line.bg(wash))
            .when(is_current, |line| line.bg(tokens.tint))
            .on_mouse_down(
                gpui_kit::MouseButton::Left,
                cx.listener(move |tools, _, _, cx| {
                    tools.console.current = Some(id);
                    cx.notify();
                }),
            )
            .child(
                words(time)
                    .flex_none()
                    .w(px(TIME_WIDTH))
                    .font_family(CODE_FAMILY)
                    .text_size(px(SMALL))
                    .text_color(tokens.muted),
            )
            .child(
                div()
                    .flex()
                    .flex_none()
                    .w(px(LEVEL_WIDTH))
                    .pt(px(2.))
                    .children(icon.map(|(icon, ink)| icon.sized(15.).text_color(ink))),
            )
            .child(
                div()
                    .id(("dev-text", id))
                    .test_support()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .font_family(CODE_FAMILY)
                    .text_color(ink)
                    .child(
                        SelectableText::new(("dev-words", id), row.text.clone()).document_order(id),
                    )
                    .children(cut),
            )
            .child(
                Press::new(("dev-place", id), place.clone())
                    .radius(4.)
                    .tab_stop(false)
                    .flex_none()
                    .max_w(px(PLACE_WIDTH))
                    .text_size(px(SMALL))
                    .text_color(tokens.accent)
                    .hover(|style| style.underline())
                    .on_click(cx.listener(move |tools, _, _, cx| tools.open_line(id, cx)))
                    .child(words(place).truncate()),
            )
            .into_any_element()
    }

    pub(super) fn console_view(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if self.console.found.is_log_empty {
            return no_entries(Msg::DevToolsNoMessages, Msg::DevToolsNoMessagesAbout, cx);
        }
        let tokens = tokens(cx);
        let tools = cx.entity();
        let filter = filter_switch(
            "dev-console-filter",
            vec![
                (ConsoleFilter::All, Msg::DevToolsAll),
                (ConsoleFilter::Messages, Msg::DevToolsMessages),
                (ConsoleFilter::Warnings, Msg::DevToolsWarnings),
                (ConsoleFilter::Errors, Msg::DevToolsErrors),
            ],
            self.console.found.filter,
            move |filter, _, cx| {
                tools.update(cx, |tools, cx| tools.pick_console_filter(*filter, cx));
            },
            cx,
        );
        let clear = Button::new("dev-console-clear", Msg::DevToolsClear.text(cx))
            .on_click(cx.listener(|tools, _, window, cx| tools.clear_the_console(window, cx)));
        let body = if self.console.found.ids.is_empty() {
            no_entries(Msg::DevToolsNoMatch, Msg::DevToolsNoMatchAbout, cx)
        } else {
            let tools = cx.entity();
            let lines = list(self.console.list.clone(), move |index, _, cx| {
                tools.update(cx, |tools, cx| tools.console_line(index, cx))
            })
            .size_full();
            div()
                .id("dev-console-list")
                .test_support()
                .role(Role::List)
                .named(Msg::DevToolsConsole.text(cx))
                .track_focus(&self.console.focus)
                .on_key_down(cx.listener(Self::on_console_key))
                .on_action(cx.listener(Self::copy_the_current_line))
                .relative()
                .flex_1()
                .min_h_0()
                .border_t_1()
                .border_color(tokens.line)
                .child(lines)
                .children(focus_ring(&self.console.focus, 0., -2., window, cx))
                .into_any_element()
        };
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .child(toolbar(
                filter,
                ("dev-console-search", &self.console.found.search),
                clear,
                cx,
            ))
            .child(body)
            .child(
                words(Msg::DevToolsKept.text(cx))
                    .flex_none()
                    .px(px(14.))
                    .py(px(6.))
                    .border_t_1()
                    .border_color(tokens.line)
                    .text_size(px(SMALL))
                    .font_weight(FontWeight::NORMAL)
                    .text_color(tokens.muted),
            )
            .into_any_element()
    }
}
