use std::ops::Range;
use std::time::Duration;

use gpui_kit::base::input::InputState;
use gpui_kit::base::{SelectableText, TestSupportExt as _};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Context, Entity, FocusHandle, FontWeight, KeyDownEvent, Role, ScrollStrategy,
    SharedString, UniformListScrollHandle, Window, div, px, relative, uniform_list,
};
use pirap_application::session::{
    FoundRows, FoundUpTo, NetworkFilter, NetworkRow, RequestOrigin, RequestState, WorkspaceSession,
};
use pirap_components::{Button, Named as _, Press, focus_ring, words};
use pirap_domain::DocPath;
use pirap_icons::Icon;
use pirap_text::{Msg, duration, size, without_word_ends};
use pirap_themes::{CODE_FAMILY, tokens};

use super::found::{Filter, Found};
use super::{DevTools, filter_switch, no_entries, toolbar};
use crate::screens::request::method::method;
use crate::shell::RAIL_WIDTH;

const ROW: f32 = 28.;
const METHOD_WIDTH: f32 = 74.;
const STATUS_WIDTH: f32 = 128.;
const ORIGIN_WIDTH: f32 = 136.;
const TIME_WIDTH: f32 = 72.;
const SIZE_WIDTH: f32 = 72.;
const DETAIL_WIDTH: f32 = 400.;
const DETAIL_SHARE: f32 = 0.45;
const NARROW_TABLE: f32 = 600.;
const PART_WIDTH: f32 = 92.;
const FIGURE_WIDTH: f32 = 52.;
const TEXT_SIZE: f32 = 12.5;
const SMALL: f32 = 12.;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    UnderWay,
    Answered { status: u16, reason: SharedString },
    Failed(SharedString),
    Stopped,
}

#[derive(Debug, Clone, PartialEq)]
pub struct NetworkEntry {
    pub id: u64,
    pub request: DocPath,
    pub moves_seen: usize,
    pub origin: RequestOrigin,
    pub method: SharedString,
    pub url: SharedString,
    pub outcome: Outcome,
    pub time: Option<Duration>,
    pub dns: Option<Duration>,
    pub connect: Option<Duration>,
    pub waiting: Option<Duration>,
    pub receiving: Option<Duration>,
    pub size: Option<u64>,
    pub sent: Vec<(SharedString, SharedString)>,
    pub received: Vec<(SharedString, SharedString)>,
}

impl NetworkEntry {
    fn of(row: &NetworkRow) -> Self {
        let headers = |headers: &[(String, pirap_domain::RedactedText)]| {
            headers
                .iter()
                .map(|(name, value)| (name.clone().into(), value.to_string().into()))
                .collect()
        };
        let outcome = match &row.state {
            RequestState::UnderWay => Outcome::UnderWay,
            RequestState::Answered { status, reason } => Outcome::Answered {
                status: *status,
                reason: reason.to_string().into(),
            },
            RequestState::Failed(why) => Outcome::Failed(why.to_string().into()),
            RequestState::Stopped => Outcome::Stopped,
        };
        let dns = row.timings.and_then(|timings| timings.lookup);
        let connect = row
            .connect_time()
            .map(|all| all.saturating_sub(dns.unwrap_or_default()));
        Self {
            id: row.id,
            request: row.request.clone(),
            moves_seen: row.moves_seen,
            origin: row.origin,
            method: row.method.clone().into(),
            url: row.url.to_string().into(),
            outcome,
            time: row.time,
            dns,
            connect,
            waiting: row.waiting_time(),
            receiving: row.receiving_time(),
            size: row.size,
            sent: headers(&row.sent_headers),
            received: headers(&row.received_headers),
        }
    }

    fn origin_name(&self) -> Msg {
        match self.origin {
            RequestOrigin::Send => Msg::DevToolsBySend,
            RequestOrigin::Script => Msg::DevToolsByScript,
            RequestOrigin::Token => Msg::DevToolsByToken,
            RequestOrigin::Schema => Msg::DevToolsBySchema,
        }
    }

    fn status(&self, cx: &App) -> SharedString {
        match &self.outcome {
            Outcome::UnderWay => Msg::DevToolsUnderWay.text(cx),
            Outcome::Answered { status, .. } => status.to_string().into(),
            Outcome::Failed(_) => Msg::DevToolsNoConnection.text(cx),
            Outcome::Stopped => Msg::DevToolsStopped.text(cx),
        }
    }

    fn time_taken(&self) -> SharedString {
        self.time
            .map_or_else(SharedString::default, |time| duration(millis(time)).into())
    }

    fn size_taken(&self) -> SharedString {
        self.size
            .map_or_else(SharedString::default, |bytes| size(bytes).into())
    }
}

fn millis(time: Duration) -> u64 {
    u64::try_from(time.as_millis()).unwrap_or(u64::MAX)
}

pub(super) struct Network {
    pub(super) found: Found<NetworkFilter>,
    samples: Vec<NetworkEntry>,
    scroll: UniformListScrollHandle,
    focus: FocusHandle,
    current: Option<u64>,
    is_detailed: bool,
}

impl Network {
    pub(super) fn new(search: Entity<InputState>, cx: &mut Context<DevTools>) -> Self {
        Self {
            found: Found::new(search),
            samples: Vec::new(),
            scroll: UniformListScrollHandle::new(),
            focus: cx.focus_handle().tab_stop(true),
            current: None,
            is_detailed: false,
        }
    }

    pub(super) fn forget(&mut self) {
        self.found.forget();
        self.samples.clear();
        self.current = None;
        self.is_detailed = false;
    }

    #[cfg(any(feature = "dev", debug_assertions))]
    pub(super) fn show_samples(&mut self, samples: Vec<NetworkEntry>) {
        self.forget();
        self.found.ids = samples.iter().map(|sample| sample.id).collect();
        self.found.is_log_empty = samples.is_empty();
        self.samples = samples;
    }

    pub(super) fn detail(&mut self, id: u64) {
        self.current = Some(id);
        self.is_detailed = true;
    }

    fn index_of_the_current(&self) -> Option<usize> {
        self.found.index_of(self.current?)
    }
}

impl Filter for NetworkFilter {
    fn part(tools: &mut DevTools) -> &mut Found<Self> {
        &mut tools.network.found
    }

    fn show(tools: &mut DevTools, rows: FoundRows) {
        tools.network.found.take(rows);
    }

    fn find(self, session: &WorkspaceSession, search: &str, _: Option<FoundUpTo>) -> FoundRows {
        session.find_in_network(self, search)
    }
}

#[derive(Debug, Clone, Copy)]
struct Room {
    is_narrow: bool,
    detail: Option<f32>,
}

fn cells(
    room: Room,
    method: AnyElement,
    url: AnyElement,
    status: AnyElement,
    origin: AnyElement,
    time: AnyElement,
    size: AnyElement,
) -> Vec<AnyElement> {
    let fixed = |width: f32, cell: AnyElement| {
        div()
            .flex()
            .flex_none()
            .w(px(width))
            .overflow_hidden()
            .child(cell)
            .into_any_element()
    };
    let mut cells = vec![
        fixed(METHOD_WIDTH, method),
        div()
            .flex()
            .flex_1()
            .min_w_0()
            .child(url)
            .into_any_element(),
        fixed(STATUS_WIDTH, status),
    ];
    if !room.is_narrow {
        cells.push(fixed(ORIGIN_WIDTH, origin));
    }
    cells.push(fixed(TIME_WIDTH, time));
    if !room.is_narrow {
        cells.push(fixed(SIZE_WIDTH, size));
    }
    cells
}

impl DevTools {
    fn network_entry(&self, id: u64) -> Option<NetworkEntry> {
        match &self.session {
            Some(session) => Some(NetworkEntry::of(&*session.network_row(id)?)),
            None => self
                .network
                .samples
                .iter()
                .find(|one| one.id == id)
                .cloned(),
        }
    }

    fn entry_in_detail(&self) -> Option<NetworkEntry> {
        let id = self.network.current.filter(|_| self.network.is_detailed)?;
        self.network.found.index_of(id)?;
        self.network_entry(id)
    }

    fn pick_network_filter(&mut self, filter: NetworkFilter, cx: &mut Context<Self>) {
        self.network.found.filter = filter;
        self.read_again(cx);
    }

    fn clear_the_network(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(session) = &self.session {
            session.clear_network();
        }
        self.network.forget();
        window.focus(&self.network.focus, cx);
        self.read_again(cx);
    }

    fn show_details(&mut self, id: u64, cx: &mut Context<Self>) {
        self.network.detail(id);
        cx.notify();
    }

    fn close_details(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.network.is_detailed = false;
        window.focus(&self.network.focus, cx);
        cx.notify();
    }

    fn open_the_request(&mut self, id: u64, cx: &mut Context<Self>) {
        if let Some(row) = self.network_entry(id) {
            self.open_where_it_is_now(&row.request, row.moves_seen, None, cx);
        }
    }

    fn step_to_request(&mut self, index: usize, cx: &mut Context<Self>) {
        if let Some(id) = self.network.found.ids.get(index) {
            self.network.current = Some(*id);
            self.network
                .scroll
                .scroll_to_item(index, ScrollStrategy::Nearest);
            cx.notify();
        }
    }

    fn on_network_key(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let last = self.network.found.ids.len().saturating_sub(1);
        let at = self.network.index_of_the_current();
        match event.keystroke.key.as_str() {
            "up" => self.step_to_request(at.map_or(last, |at| at.saturating_sub(1)), cx),
            "down" => self.step_to_request(at.map_or(0, |at| (at + 1).min(last)), cx),
            "home" => self.step_to_request(0, cx),
            "end" => self.step_to_request(last, cx),
            "enter" => {
                if let Some(id) = self.network.current {
                    self.show_details(id, cx);
                }
            }
            "escape" if self.network.is_detailed => self.close_details(window, cx),
            _ => return,
        }
        cx.stop_propagation();
    }

    fn network_line(&self, index: usize, room: Room, cx: &mut Context<Self>) -> AnyElement {
        let id = self.network.found.ids.get(index);
        let Some(row) = id.and_then(|id| self.network_entry(*id)) else {
            return div().into_any_element();
        };
        let tokens = tokens(cx);
        let id = row.id;
        let status = row.status(cx);
        let origin = row.origin_name().text(cx);
        let (time, size) = (row.time_taken(), row.size_taken());
        let named = format!("{} {} {status} {origin} {time} {size}", row.method, row.url);
        let ink = match &row.outcome {
            Outcome::Answered { status, .. } if *status < 400 => tokens.green,
            Outcome::Answered { .. } | Outcome::Failed(_) => tokens.red,
            Outcome::UnderWay | Outcome::Stopped => tokens.muted,
        };
        let failed = match &row.outcome {
            Outcome::Answered { status, .. } => *status >= 400,
            Outcome::Failed(_) => true,
            Outcome::UnderWay | Outcome::Stopped => false,
        };
        let status = div()
            .flex()
            .items_center()
            .gap(px(4.))
            .text_color(ink)
            .when(failed, |status| {
                status.child(Icon::Warning.sized(14.).text_color(ink))
            })
            .child(words(status).truncate())
            .into_any_element();
        let text = |text: SharedString| words(text).truncate().into_any_element();
        let parts = cells(
            room,
            method(&row.method, cx).into_any_element(),
            words(row.url.clone())
                .truncate()
                .w_full()
                .font_family(CODE_FAMILY)
                .into_any_element(),
            status,
            text(origin),
            text(time),
            text(size),
        );
        let is_current = self.network.current == Some(id);
        div()
            .id(("dev-request", id))
            .test_support()
            .role(Role::ListItem)
            .named(without_word_ends(&named.into()))
            .aria_selected(is_current)
            .w_full()
            .h(px(ROW))
            .flex()
            .items_center()
            .gap(px(8.))
            .px(px(14.))
            .border_b_1()
            .border_color(tokens.line)
            .text_size(px(TEXT_SIZE))
            .when(is_current, |line| line.bg(tokens.tint))
            .hover(|style| style.bg(tokens.hover))
            .on_click(
                cx.listener(move |tools, event: &gpui_kit::ClickEvent, _, cx| {
                    tools.show_details(id, cx);
                    if event.click_count() == 2 {
                        tools.open_the_request(id, cx);
                    }
                }),
            )
            .children(parts)
            .into_any_element()
    }

    fn network_table(&self, room: Room, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let tokens = tokens(cx);
        let heading = |name: Msg, cx: &App| words(name.text(cx)).truncate().into_any_element();
        let headings = cells(
            room,
            heading(Msg::DevToolsMethod, cx),
            heading(Msg::DevToolsUrl, cx),
            heading(Msg::DevToolsStatus, cx),
            heading(Msg::DevToolsOrigin, cx),
            heading(Msg::DevToolsTime, cx),
            heading(Msg::DevToolsSize, cx),
        );
        let total = self.network.found.ids.len();
        let tools = cx.entity();
        let lines = uniform_list("dev-requests", total, move |range: Range<usize>, _, cx| {
            tools.update(cx, |tools, cx| {
                range
                    .map(|index| tools.network_line(index, room, cx))
                    .collect::<Vec<_>>()
            })
        })
        .track_scroll(&self.network.scroll)
        .flex_1()
        .min_h_0();
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .child(
                div()
                    .flex()
                    .flex_none()
                    .gap(px(8.))
                    .px(px(14.))
                    .py(px(4.))
                    .border_b_1()
                    .border_color(tokens.line)
                    .text_size(px(SMALL))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(tokens.muted)
                    .children(headings),
            )
            .child(
                div()
                    .id("dev-network-list")
                    .test_support()
                    .role(Role::List)
                    .named(Msg::DevToolsNetwork.text(cx))
                    .track_focus(&self.network.focus)
                    .on_key_down(cx.listener(Self::on_network_key))
                    .relative()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .child(lines)
                    .children(focus_ring(&self.network.focus, 0., -2., window, cx)),
            )
            .into_any_element()
    }

    fn details(&self, row: &NetworkEntry, width: f32, cx: &mut Context<Self>) -> AnyElement {
        let tokens = tokens(cx);
        let id = row.id;
        let title = |title: Msg, cx: &App| {
            words(title.text(cx))
                .pt(px(8.))
                .pb(px(4.))
                .text_size(px(SMALL))
                .font_weight(FontWeight::BOLD)
                .text_color(tokens.muted)
        };
        let total = row.time.map_or(0, millis).max(1);
        let parts = [
            (Msg::DevToolsDns, row.dns),
            (Msg::DevToolsConnect, row.connect),
            (Msg::DevToolsWaiting, row.waiting),
            (Msg::DevToolsReceiving, row.receiving),
        ];
        let mut elapsed = 0;
        let parts = parts.into_iter().filter_map(|(name, time)| {
            let time = millis(time?);
            let start = (elapsed as f32 / total as f32).min(1.);
            elapsed += time;
            let share = (time as f32 / total as f32).min(1.);
            let name = name.text(cx);
            let figure = duration(time);
            Some(
                div()
                    .id(SharedString::from(format!("dev-part-{name}")))
                    .test_support()
                    .role(Role::ListItem)
                    .named(without_word_ends(&format!("{name} {figure}").into()))
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .py(px(2.))
                    .text_size(px(SMALL))
                    .child(words(name).flex_none().w(px(PART_WIDTH)))
                    .child(
                        div().flex_1().child(
                            div()
                                .h(px(8.))
                                .min_w(px(2.))
                                .ml(relative(start))
                                .w(relative(share))
                                .rounded(px(3.))
                                .bg(tokens.accent),
                        ),
                    )
                    .child(
                        words(figure)
                            .flex()
                            .flex_none()
                            .justify_end()
                            .w(px(FIGURE_WIDTH)),
                    ),
            )
        });
        let headers = |group: &'static str, headers: &[(SharedString, SharedString)]| {
            let lines = headers.iter().enumerate().map(|(index, (name, value))| {
                let line = format!("{name}: {value}");
                div()
                    .id((group, index))
                    .test_support()
                    .named(without_word_ends(&line.clone().into()))
                    .font_family(CODE_FAMILY)
                    .text_size(px(SMALL))
                    .child(SelectableText::new((group, index), line).in_paint_order())
            });
            lines.collect::<Vec<_>>()
        };
        let failed = match &row.outcome {
            Outcome::Failed(why) => Some(why.clone()),
            Outcome::UnderWay | Outcome::Answered { .. } | Outcome::Stopped => None,
        };
        let close = Msg::DevToolsCloseDetails.text(cx);
        div()
            .id("dev-details")
            .test_support()
            .role(Role::Group)
            .named(Msg::DevToolsDetails.text(cx))
            .flex_none()
            .w(px(width))
            .h_full()
            .overflow_y_scroll()
            .px(px(14.))
            .py(px(6.))
            .border_l_1()
            .border_color(tokens.line)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .font_family(CODE_FAMILY)
                            .text_size(px(TEXT_SIZE))
                            .child(
                                SelectableText::new(
                                    ("dev-url", id),
                                    format!("{} {}", row.method, path_of(&row.url)),
                                )
                                .in_paint_order(),
                            ),
                    )
                    .child(
                        Button::new("dev-open-request", Msg::DevToolsOpenRequest.text(cx))
                            .on_click(cx.listener(move |tools, _, _, cx| {
                                tools.open_the_request(id, cx);
                            })),
                    )
                    .child(
                        Press::new("dev-details-close", close)
                            .radius(6.)
                            .flex_none()
                            .size(px(28.))
                            .on_click(cx.listener(|tools, _, window, cx| {
                                tools.close_details(window, cx);
                            }))
                            .child(Icon::Close.sized(14.).text_color(tokens.muted)),
                    ),
            )
            .children(failed.map(|why| {
                words(why)
                    .pt(px(6.))
                    .text_size(px(SMALL))
                    .text_color(tokens.red)
            }))
            .child(title(Msg::DevToolsTime, cx))
            .children(parts)
            .child(title(Msg::DevToolsSentHeaders, cx))
            .children(headers("dev-sent", &row.sent))
            .child(title(Msg::DevToolsReceivedHeaders, cx))
            .children(headers("dev-received", &row.received))
            .into_any_element()
    }

    pub(super) fn network_view(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if self.network.found.is_log_empty {
            return no_entries(Msg::DevToolsNoRequests, Msg::DevToolsNoRequestsAbout, cx);
        }
        let tools = cx.entity();
        let filter = filter_switch(
            "dev-network-filter",
            vec![
                (NetworkFilter::All, Msg::DevToolsAll),
                (NetworkFilter::Errors, Msg::DevToolsErrors),
                (NetworkFilter::Scripts, Msg::DevToolsScripts),
            ],
            self.network.found.filter,
            move |filter, _, cx| {
                tools.update(cx, |tools, cx| tools.pick_network_filter(*filter, cx));
            },
            cx,
        );
        let clear = Button::new("dev-network-clear", Msg::DevToolsClear.text(cx))
            .on_click(cx.listener(|tools, _, window, cx| tools.clear_the_network(window, cx)));
        let available = f32::from(window.viewport_size().width) - RAIL_WIDTH;
        let detailed = self.entry_in_detail();
        let detail = detailed
            .as_ref()
            .map(|_| DETAIL_WIDTH.min(available * DETAIL_SHARE));
        let room = Room {
            is_narrow: available - detail.unwrap_or_default() < NARROW_TABLE,
            detail,
        };
        let body = if self.network.found.ids.is_empty() {
            no_entries(Msg::DevToolsNoMatch, Msg::DevToolsNoMatchAbout, cx)
        } else {
            let details = detailed
                .zip(room.detail)
                .map(|(row, width)| self.details(&row, width, cx));
            div()
                .flex()
                .flex_1()
                .min_h_0()
                .border_t_1()
                .border_color(tokens(cx).line)
                .child(self.network_table(room, window, cx))
                .children(details)
                .into_any_element()
        };
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .child(toolbar(
                filter,
                ("dev-network-search", &self.network.found.search),
                clear,
                cx,
            ))
            .child(body)
            .into_any_element()
    }
}

fn path_of(url: &str) -> &str {
    let after_the_scheme = url.split_once("://").map_or(url, |(_, rest)| rest);
    after_the_scheme
        .find('/')
        .map_or(url, |at| &after_the_scheme[at..])
}
