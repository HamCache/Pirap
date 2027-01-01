use std::ops::Range;

use gpui_kit::base::TestSupportExt as _;
use gpui_kit::component::input::{Enter, Escape, Input, InputState, MoveDown, MoveUp};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Bounds, BoxShadow, Context, Entity, EntityInputHandler as _, EventEmitter,
    FocusHandle, Focusable as _, FontWeight, HighlightStyle, Pixels, Role, ScrollHandle,
    SharedString, StyledText, UnderlineStyle, Window, black, div, px, relative,
};
use pirap_application::session::{Found, FoundKind};
use pirap_components::{
    LeavePopup, Named as _, POPUP_CONTEXT, PopupSide, popup, spoken, styled, words,
};
use pirap_icons::Icon;
use pirap_text::{Language, Msg, language, without_word_ends};
use pirap_themes::{LINE_HEIGHT, TEXT_SIZE, text_font, tokens};

use crate::screens::request::method;
use crate::shared::{Command, Outbox};

const WIDTH: f32 = 460.;
const MAX_HEIGHT: f32 = 440.;
const METHOD_WIDTH: f32 = 36.;

pub struct Picked(pub Found);

#[derive(Default)]
struct List {
    query: String,
    found: Vec<Found>,
    highlighted: usize,
    back: Option<FocusHandle>,
}

pub struct SearchBox {
    outbox: Outbox,
    field: Entity<InputState>,
    within: FocusHandle,
    scroll: ScrollHandle,
    place: Bounds<Pixels>,
    list: Option<List>,
    placeholder_in: Option<&'static Language>,
}

impl EventEmitter<Picked> for SearchBox {}

impl SearchBox {
    pub(crate) fn new(outbox: Outbox, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let field = cx.new(|cx| InputState::new(window, cx));
        cx.observe(&field, |search, _, cx| search.look_again(cx))
            .detach();
        let within = cx.focus_handle();
        cx.on_focus_out(&within, window, |search, _, _, cx| search.close(cx))
            .detach();
        Self {
            outbox,
            field,
            within,
            scroll: ScrollHandle::new(),
            place: Bounds::default(),
            list: None,
            placeholder_in: None,
        }
    }

    pub fn field(&self) -> &Entity<InputState> {
        &self.field
    }

    pub fn marked(&self, row: usize, cx: &App) -> Vec<String> {
        let Some(list) = &self.list else {
            return Vec::new();
        };
        let words = lowercase_words(&list.query);
        let Some(found) = list.found.get(row) else {
            return Vec::new();
        };
        let name = shown_name(found, cx);
        marks(&name, &words)
            .into_iter()
            .map(|range| name[range].to_owned())
            .collect()
    }

    fn word_the_field(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let spoken = language(cx);
        if self.placeholder_in == Some(spoken) {
            return;
        }
        self.placeholder_in = Some(spoken);
        let placeholder = without_word_ends(&Msg::SearchField.text(cx));
        self.field.update(cx, |field, cx| {
            field.set_placeholder(placeholder, window, cx);
        });
    }

    pub(crate) fn place_under(&mut self, place: Bounds<Pixels>) {
        self.place = place;
    }

    pub(crate) fn open(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.list.is_none() {
            self.set_up(String::new(), Vec::new(), window, cx);
            self.outbox.send(Command::Search(String::new()), cx);
        }
        self.field.focus_handle(cx).focus(window, cx);
    }

    pub fn set_up(
        &mut self,
        query: String,
        found: Vec<Found>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let back = window.focused(cx);
        self.field.update(cx, |field, cx| {
            field.set_value(query.clone(), window, cx);
        });
        self.list = Some(List {
            query,
            back,
            ..List::default()
        });
        self.show_found(found, cx);
        self.field.focus_handle(cx).focus(window, cx);
    }

    pub(crate) fn toggle(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.list.is_some() {
            self.leave(window, cx);
        } else {
            self.open(window, cx);
        }
    }

    pub(crate) fn close(&mut self, cx: &mut Context<Self>) {
        if self.list.take().is_some() {
            cx.notify();
        }
    }

    fn leave(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(back) = self.list.as_mut().and_then(|list| list.back.take()) {
            back.focus(window, cx);
        }
        self.close(cx);
    }

    pub(crate) fn show_found(&mut self, mut found: Vec<Found>, cx: &mut Context<Self>) {
        let Some(list) = &mut self.list else {
            return;
        };
        if list.query.trim().is_empty() {
            found.retain(|found| found.was_opened);
        } else {
            found.sort_by_key(|found| matches!(found.kind, FoundKind::Environment));
        }
        list.found = found;
        list.highlighted = 0;
        self.scroll.scroll_to_item(0);
        cx.notify();
    }

    fn look_again(&mut self, cx: &mut Context<Self>) {
        let value = self.field.read(cx).value();
        let Some(list) = &mut self.list else {
            return;
        };
        if list.query != value.as_ref() {
            list.query = value.to_string();
            self.outbox.send(Command::Search(list.query.clone()), cx);
        }
    }

    fn step(&mut self, by: isize, cx: &mut Context<Self>) {
        let Some(list) = &mut self.list else {
            return;
        };
        let count = list.found.len();
        if count == 0 {
            return;
        }
        list.highlighted = (list.highlighted + count).saturating_add_signed(by) % count;
        let child = child_of(list, list.highlighted);
        self.scroll.scroll_to_item(child);
        cx.notify();
    }

    fn pick(&mut self, row: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(found) = self.list.as_ref().and_then(|list| list.found.get(row)) else {
            return;
        };
        let found = found.clone();
        self.leave(window, cx);
        cx.emit(Picked(found));
    }

    fn is_composing(&self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        self.field.update(cx, |field, cx| {
            field.marked_text_range(window, cx).is_some()
        })
    }

    fn panel(&self, list: &List, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let tokens = tokens(cx);
        let has_nothing = list.found.is_empty() && !list.query.trim().is_empty();
        let none = Msg::SearchNone.text(cx);
        div()
            .id("search-list")
            .key_context(POPUP_CONTEXT)
            .track_focus(&self.within)
            .capture_action(cx.listener(|search, _: &MoveUp, _, cx| {
                search.step(-1, cx);
                cx.stop_propagation();
            }))
            .capture_action(cx.listener(|search, _: &MoveDown, _, cx| {
                search.step(1, cx);
                cx.stop_propagation();
            }))
            .capture_action(cx.listener(|search, _: &Enter, window, cx| {
                if !search.is_composing(window, cx) {
                    let row = search.list.as_ref().map_or(0, |list| list.highlighted);
                    search.pick(row, window, cx);
                    cx.stop_propagation();
                }
            }))
            .capture_action(cx.listener(|search, _: &Escape, window, cx| {
                if !search.is_composing(window, cx) {
                    search.leave(window, cx);
                    cx.stop_propagation();
                }
            }))
            .on_action(cx.listener(|search, _: &LeavePopup, window, cx| {
                search.leave(window, cx);
            }))
            .w(px(WIDTH))
            .max_h(px(MAX_HEIGHT))
            .flex()
            .flex_col()
            .rounded(px(12.))
            .border_1()
            .border_color(tokens.line)
            .bg(tokens.popover)
            .overflow_hidden()
            .font(text_font())
            .text_size(px(TEXT_SIZE))
            .line_height(relative(LINE_HEIGHT))
            .text_color(tokens.ink)
            .shadow(vec![
                BoxShadow::new(px(0.), px(16.), black().opacity(0.3)).blur_radius(px(40.)),
            ])
            .child(self.field_row(cx))
            .child(self.results(list, cx))
            .when(has_nothing, |panel| {
                panel.child(spoken("search-said", none.clone())).child(
                    words(none.clone())
                        .px(px(12.))
                        .py(px(18.))
                        .text_center()
                        .text_color(tokens.muted),
                )
            })
            .when(!has_nothing, |panel| {
                panel.child(
                    words(Msg::SearchKeys.text(cx))
                        .flex_none()
                        .px(px(13.))
                        .py(px(6.))
                        .border_t_1()
                        .border_color(tokens.line)
                        .text_size(px(12.))
                        .text_color(tokens.muted),
                )
            })
    }

    fn field_row(&self, cx: &App) -> impl IntoElement + use<> {
        let tokens = tokens(cx);
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(8.))
            .m(px(6.))
            .px(px(10.))
            .min_h(px(32.))
            .rounded(px(8.))
            .border_1()
            .border_color(tokens.accent)
            .bg(tokens.panel)
            .child(Icon::Search.sized(16.).text_color(tokens.muted))
            .child(
                Input::new(&self.field)
                    .id("search-field")
                    .aria_label(without_word_ends(&Msg::SearchField.text(cx)))
                    .appearance(false)
                    .flex_1()
                    .px(px(0.))
                    .text_size(px(TEXT_SIZE)),
            )
    }

    fn results(&self, list: &List, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let mut children: Vec<AnyElement> = Vec::new();
        let words = lowercase_words(&list.query);
        let mut headings = 0;
        for (row, found) in list.found.iter().enumerate() {
            if let Some(heading) = heading_above(list, row) {
                children.push(heading_row(headings, heading.text(cx), cx));
                headings += 1;
            }
            children.push(self.result(row, found, &words, row == list.highlighted, cx));
        }
        div()
            .id("search-results")
            .role(Role::ListBox)
            .named(Msg::SearchResults.text(cx))
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .px(px(5.))
            .when(!list.found.is_empty(), |results| results.pb(px(5.)))
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .children(children)
    }

    fn result(
        &self,
        row: usize,
        found: &Found,
        words_typed: &[String],
        is_highlighted: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let tokens = tokens(cx);
        let place = match &found.kind {
            FoundKind::Request { .. } => found.inside.join(" / "),
            FoundKind::Environment => {
                without_word_ends(&Msg::SearchEnvironments.text(cx)).to_string()
            }
        };
        let name = shown_name(found, cx);
        let spoken_name = match &found.kind {
            FoundKind::Request { method, .. } => format!("{} {name}", method::short(method)),
            FoundKind::Environment => name.clone(),
        };
        let spoken_name = if place.is_empty() {
            spoken_name
        } else {
            format!("{spoken_name}, {place}")
        };
        let (leading, url) = match &found.kind {
            FoundKind::Request {
                method: verb, url, ..
            } => {
                let name = name.to_lowercase();
                let is_in_the_name = words_typed.iter().all(|word| name.contains(word));
                let url = (!is_in_the_name).then(|| url.clone());
                (method::method(verb, cx), url)
            }
            FoundKind::Environment => (
                div().child(Icon::Sliders.sized(15.).text_color(tokens.muted)),
                None,
            ),
        };
        div()
            .id(("found", row))
            .test_support()
            .role(Role::ListBoxOption)
            .named(SharedString::from(spoken_name))
            .aria_selected(is_highlighted)
            .flex()
            .flex_none()
            .flex_col()
            .justify_center()
            .min_h(px(32.))
            .px(px(8.))
            .py(px(4.))
            .rounded(px(8.))
            .border_1()
            .border_color(gpui_kit::transparent_black())
            .cursor_pointer()
            .hover(|style| style.bg(tokens.tint))
            .when(is_highlighted, |item| {
                item.bg(tokens.tint).border_color(tokens.accent)
            })
            .on_click(cx.listener(move |search, _, window, cx| search.pick(row, window, cx)))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(leading.w(px(METHOD_WIDTH)).flex_none())
                    .child(
                        highlighted(&name, words_typed, cx)
                            .flex_1()
                            .min_w_0()
                            .truncate(),
                    )
                    .child(
                        words(place)
                            .max_w(px(170.))
                            .truncate()
                            .text_size(px(12.))
                            .text_color(tokens.muted),
                    ),
            )
            .children(url.map(|url| {
                highlighted(&url, words_typed, cx)
                    .pl(px(METHOD_WIDTH + 8.))
                    .truncate()
                    .font(pirap_themes::code_font())
                    .text_size(px(12.))
                    .text_color(tokens.muted)
            }))
            .into_any_element()
    }
}

impl Render for SearchBox {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.word_the_field(window, cx);
        let search = cx.entity();
        let place = self.place;
        div().children(self.list.as_ref().map(|list| {
            let panel = self.panel(list, cx);
            popup(place, PopupSide::Right, panel, move |_, cx| {
                search.update(cx, SearchBox::close);
            })
        }))
    }
}

fn shown_name(found: &Found, cx: &App) -> String {
    if found.has_no_name() {
        without_word_ends(&Msg::RequestNewRequest.text(cx)).to_string()
    } else {
        found.name.clone()
    }
}

fn heading_above(list: &List, row: usize) -> Option<Msg> {
    let is_environment = |row: usize| {
        let found = list.found.get(row);
        found.is_some_and(|found| found.kind == FoundKind::Environment)
    };
    if list.query.trim().is_empty() {
        return (row == 0).then_some(Msg::SearchRecent);
    }
    let starts_its_group = row == 0 || is_environment(row) != is_environment(row - 1);
    starts_its_group.then(|| {
        if is_environment(row) {
            Msg::SearchEnvironments
        } else {
            Msg::SearchRequests
        }
    })
}

fn child_of(list: &List, row: usize) -> usize {
    let headings = (0..=row).filter(|above| heading_above(list, *above).is_some());
    row + headings.count()
}

fn heading_row(index: usize, text: SharedString, cx: &App) -> AnyElement {
    div()
        .id(("found-heading", index))
        .test_support()
        .role(Role::Heading)
        .named(text.clone())
        .flex_none()
        .px(px(8.))
        .pt(px(7.))
        .pb(px(3.))
        .text_size(px(12.))
        .text_color(tokens(cx).muted)
        .child(words(text))
        .into_any_element()
}

fn highlighted(
    text: &str,
    words_typed: &[String],
    cx: &App,
) -> gpui_kit::base::ObservedTextElement<gpui_kit::Div> {
    let accent = tokens(cx).accent;
    let mark = HighlightStyle {
        color: Some(accent.into()),
        font_weight: Some(FontWeight::BOLD),
        underline: Some(UnderlineStyle {
            thickness: px(1.),
            color: Some(accent.into()),
            wavy: false,
        }),
        ..HighlightStyle::default()
    };
    let shown = SharedString::from(text.to_owned());
    let marked = marks(text, words_typed)
        .into_iter()
        .map(|range| (range, mark));
    styled(
        StyledText::new(shown.clone()).with_highlights(marked),
        shown,
    )
}

fn lowercase_words(query: &str) -> Vec<String> {
    let words = query.to_lowercase();
    words.split_whitespace().map(str::to_owned).collect()
}

fn marks(text: &str, words: &[String]) -> Vec<Range<usize>> {
    let mut found: Vec<Range<usize>> = Vec::new();
    for (at, _) in text.char_indices() {
        let longest = words
            .iter()
            .filter_map(|word| length_of_match(&text[at..], word))
            .max();
        let Some(length) = longest else {
            continue;
        };
        match found.last_mut() {
            Some(last) if at <= last.end => last.end = last.end.max(at + length),
            _ => found.push(at..at + length),
        }
    }
    found
}

fn length_of_match(text: &str, lowercase_word: &str) -> Option<usize> {
    let mut wanted = lowercase_word.chars();
    let mut next = wanted.next();
    for (at, letter) in text.char_indices() {
        for lowercase in letter.to_lowercase() {
            if next != Some(lowercase) {
                return None;
            }
            next = wanted.next();
        }
        if next.is_none() {
            return Some(at + letter.len_utf8());
        }
    }
    None
}
