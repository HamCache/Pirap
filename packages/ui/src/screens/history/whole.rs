use std::sync::Arc;

use gpui_kit::base::TestSupportExt as _;
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Context, FocusHandle, FontWeight, KeyDownEvent, Role, ScrollHandle,
    SharedString, Window, div, point, px,
};
use pirap_application::ports::{Answer, HistoryCursor, Sent, Timings};
use pirap_application::{ScriptReport, SentAnswer};
use pirap_components::{
    Button, Columns, IconButton, Mark, ModalFocus, ModalFrame, ModalKind, Named as _, Notice,
    TabChoice, TabRow, Tone, Track, banner, code, focus_ring, rich, words,
};
use pirap_domain::history::{HeaderLine, SendResult};
use pirap_domain::{KeptBodies, KeptBody, KeptContent, KeptRow, KeptValue, RedactedText};
use pirap_icons::Icon;
use pirap_text::{Moment, Msg, digits, duration, size};
use pirap_themes::tokens;

use super::sent::SentRequest;
use super::{Entry, HistoryScreen, Mood};
use crate::screens::request::method::ink;
use crate::screens::request::model::RequestCommand;
use crate::screens::request::outcome::Got;
use crate::screens::request::{AnswerBody, HoldsBody};
use crate::shared::Command;

const WIDTH: f32 = 960.;
const HEIGHT: f32 = 680.;
const LINE: f32 = 32.;
const PAIRS: Columns<2> = Columns {
    tracks: [Track::Share(150.), Track::Share(260.)],
    padding: 20.,
    gap: 12.,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Part {
    AnswerBody,
    AnswerHeaders,
    RequestBody,
    RequestHeaders,
}

#[derive(Debug, Clone)]
pub(crate) enum Kept {
    Waiting,
    Unread,
    Nothing,
    Bodies(KeptBodies),
}

struct Viewer {
    got: Got,
    body: AnswerBody,
}

pub(super) struct Whole {
    entry: Entry,
    focus: ModalFocus,
    part: Part,
    kept: Kept,
    answer: Option<Viewer>,
    request: Option<Viewer>,
    table: FocusHandle,
    scroll: ScrollHandle,
}

pub(super) fn cursor(entry: &Entry) -> HistoryCursor {
    HistoryCursor {
        at: entry.stamp.at,
        id: entry.stamp.id,
    }
}

fn media_type(body: &KeptBody) -> String {
    let written = body.media_type.as_ref().map_or("", RedactedText::as_str);
    let first = written.split(';').next().unwrap_or_default();
    first.trim().to_owned()
}

fn got(media_type: &str, text: &RedactedText) -> Got {
    let body = text.as_str().as_bytes().to_vec();
    let named =
        (!media_type.is_empty()).then(|| ("content-type".to_owned(), media_type.to_owned()));
    Got::new(SentAnswer {
        branch: pirap_domain::BranchKey::NoGit,
        answer: Answer {
            status: 200,
            reason: String::new(),
            http: String::new(),
            headers: named.into_iter().collect(),
            body_size: body.len() as u64,
            body,
            is_body_cut: false,
            is_maybe_incomplete: false,
            timings: Timings::default(),
            hops: Vec::new(),
            sent: Sent {
                method: String::new(),
                url: String::new(),
                headers: Vec::new(),
                body_size: 0,
            },
            remote: None,
            tls: None,
        },
        scripts: ScriptReport::default(),
    })
}

fn header_pairs(headers: &[HeaderLine<RedactedText>]) -> Vec<(SharedString, SharedString)> {
    let pairs = headers.iter().map(|header| {
        let (name, value) = (header.name.to_string(), header.value.to_string());
        (name.into(), value.into())
    });
    pairs.collect()
}

fn row_pairs(rows: &[KeptRow], cx: &App) -> Vec<(SharedString, SharedString)> {
    let pairs = rows.iter().map(|row| {
        let value = match &row.value {
            KeptValue::Text(text) => text.to_string(),
            KeptValue::Attached(file) => format!("{}: {file}", Msg::TableAttached.text(cx)),
        };
        (row.name.to_string().into(), value.into())
    });
    pairs.collect()
}

impl Part {
    fn name(self) -> Msg {
        match self {
            Self::AnswerBody => Msg::HistoryWholeAnswerBody,
            Self::AnswerHeaders => Msg::HistoryWholeAnswerHeaders,
            Self::RequestBody => Msg::HistoryWholeRequestBody,
            Self::RequestHeaders => Msg::HistoryWholeRequestHeaders,
        }
    }

    fn all(sent: &SentRequest<'_>) -> Vec<Self> {
        let of_the_request = [Self::RequestBody, Self::RequestHeaders];
        match sent.result {
            SendResult::Answered { .. } => [Self::AnswerBody, Self::AnswerHeaders]
                .into_iter()
                .chain(of_the_request)
                .collect(),
            SendResult::Stopped | SendResult::Failed { .. } | SendResult::NotSent { .. } => {
                of_the_request.to_vec()
            }
        }
    }

    fn headers<'a>(self, sent: &SentRequest<'a>) -> Option<&'a [HeaderLine<RedactedText>]> {
        match (self, sent.result) {
            (Self::AnswerHeaders, SendResult::Answered { headers, .. }) => Some(headers),
            (Self::RequestHeaders, _) => Some(sent.headers),
            (Self::AnswerHeaders | Self::AnswerBody | Self::RequestBody, _) => None,
        }
    }

    fn choice(self, sent: &SentRequest<'_>, cx: &App) -> TabChoice<Self> {
        let name = self.name().text(cx);
        let choice = TabChoice::new(self, name.clone());
        match self.headers(sent) {
            Some(headers) => {
                let count = digits(headers.len() as u64);
                let spoken = format!("{name} {count}");
                choice.mark(Mark::Count(count.into()), spoken)
            }
            None => choice,
        }
    }
}

impl Whole {
    fn header(&self, sent: &SentRequest<'_>, cx: &mut Context<HistoryScreen>) -> AnyElement {
        let at = Moment::new(self.entry.stamp.at, cx);
        let close = IconButton::new(
            "history-whole-close",
            Icon::Close,
            Msg::HistoryWholeClose.text(cx),
        )
        .safe(&self.focus)
        .on_click(cx.listener(|screen, _, window, cx| screen.close_whole(window, cx)));
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(10.))
            .pl(px(20.))
            .pr(px(14.))
            .pt(px(14.))
            .pb(px(8.))
            .child(
                words(sent.title().text(cx))
                    .min_w_0()
                    .truncate()
                    .text_size(px(16.))
                    .font_weight(FontWeight::BOLD),
            )
            .child(
                words(format!("{} {}", at.date(cx), at.clock()))
                    .flex_none()
                    .text_color(tokens(cx).muted),
            )
            .child(div().flex_1())
            .child(close)
            .into_any_element()
    }

    fn facts(sent: &SentRequest<'_>, cx: &App) -> AnyElement {
        let tokens = tokens(cx);
        let outcome = sent.outcome(cx);
        let mood = match outcome.mood {
            Mood::Good => tokens.green,
            Mood::Bad => tokens.red,
            Mood::Plain | Mood::Written => tokens.ink,
        };
        let (said, more) = match sent.result {
            SendResult::Answered { body_bytes, .. } => (
                outcome.short,
                vec![duration(sent.millis).into(), size(*body_bytes).into()],
            ),
            SendResult::Stopped | SendResult::Failed { .. } | SendResult::NotSent { .. } => {
                let why = outcome.facts.into_iter().map(|fact| fact.value);
                (outcome.long, why.collect::<Vec<SharedString>>())
            }
        };
        div()
            .id("history-whole-facts")
            .flex()
            .flex_none()
            .flex_col()
            .gap(px(6.))
            .max_h(px(120.))
            .overflow_y_scroll()
            .px(px(20.))
            .pb(px(8.))
            .child(
                div()
                    .flex()
                    .items_baseline()
                    .gap(px(10.))
                    .child(
                        code(sent.method.to_string())
                            .flex_none()
                            .font_weight(FontWeight::BOLD)
                            .text_color(ink(sent.method.as_str(), cx)),
                    )
                    .child(code(sent.url.to_string()).flex_1().min_w_0()),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_x(px(10.))
                    .child(
                        words(said)
                            .flex_none()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(mood),
                    )
                    .children(
                        more.into_iter()
                            .map(|fact| words(fact).min_w_0().text_color(tokens.muted)),
                    ),
            )
            .into_any_element()
    }

    fn pairs(
        &self,
        pairs: Vec<(SharedString, SharedString)>,
        window: &Window,
        cx: &mut Context<HistoryScreen>,
    ) -> AnyElement {
        let tokens = tokens(cx);
        let rows = pairs.into_iter().map(|(name, value)| {
            PAIRS
                .row()
                .flex_none()
                .child(PAIRS.cell(0).child(code(name).truncate()))
                .child(
                    PAIRS
                        .cell(1)
                        .child(code(value).min_w_0().text_color(tokens.muted)),
                )
                .py(px(7.))
                .border_b_1()
                .border_color(tokens.line)
        });
        let list = div()
            .id("history-whole-rows")
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .children(rows);
        let scroll = self.scroll.clone();
        div()
            .id("history-whole-table")
            .test_support()
            .role(Role::Group)
            .named(self.part.name().text(cx))
            .relative()
            .flex_1()
            .min_h_0()
            .track_focus(&self.table)
            .on_key_down(move |event, window, cx| {
                if scrolled(&scroll, event) {
                    cx.stop_propagation();
                    window.refresh();
                }
            })
            .child(list)
            .children(focus_ring(&self.table, 0., -2., window, cx))
            .into_any_element()
    }

    fn headers(
        &self,
        headers: &[HeaderLine<RedactedText>],
        window: &Window,
        cx: &mut Context<HistoryScreen>,
    ) -> AnyElement {
        if headers.is_empty() {
            return say(&Msg::HistoryWholeNoHeaders, cx);
        }
        self.pairs(header_pairs(headers), window, cx)
    }

    fn body(
        &mut self,
        bytes: u64,
        window: &mut Window,
        cx: &mut Context<HistoryScreen>,
    ) -> AnyElement {
        let is_answer = self.part == Part::AnswerBody;
        let bodies = match &self.kept {
            Kept::Waiting => return div().flex_1().into_any_element(),
            Kept::Unread => {
                let again = Button::new("history-whole-again", Msg::HistoryAgain.text(cx))
                    .on_click(cx.listener(|screen, _, _, cx| screen.read_bodies_again(cx)));
                return Notice::new(
                    Msg::HistoryWholeUnread.text(cx),
                    Msg::HistoryWholeUnreadAbout,
                )
                .action(again)
                .into_any_element();
            }
            Kept::Nothing => {
                return Notice::new(Msg::HistoryWholeOld.text(cx), Msg::HistoryWholeOldAbout)
                    .into_any_element();
            }
            Kept::Bodies(bodies) => bodies,
        };
        let kept = if is_answer {
            &bodies.answer
        } else {
            &bodies.request
        };
        let Some(kept) = kept else {
            let nothing = if is_answer {
                Msg::RequestNoBody
            } else {
                Msg::BodyNone
            };
            return say(&nothing, cx);
        };
        let media_type = media_type(kept);
        let cut = kept.is_cut.then(|| {
            let cut = Msg::HistoryWholeCut { size: size(bytes) };
            banner("history-whole-cut", Tone::Notice, &cut, Vec::new(), cx)
        });
        let shown = match &kept.content {
            KeptContent::Binary => {
                let size = size(bytes);
                let about = if media_type.is_empty() {
                    Msg::HistoryWholeBinaryUnknown { size }
                } else {
                    Msg::HistoryWholeBinaryAbout {
                        kind: media_type,
                        size,
                    }
                };
                Notice::new(Msg::AnswerBinary.text(cx), about).into_any_element()
            }
            KeptContent::Attached { file } => {
                let title = Msg::HistoryWholeFile {
                    file: file.to_string(),
                };
                Notice::new(title.text(cx), Msg::HistoryWholeFileAbout).into_any_element()
            }
            KeptContent::Urlencoded { rows } | KeptContent::FormData { rows } => {
                self.pairs(row_pairs(rows, cx), window, cx)
            }
            KeptContent::Text { text } | KeptContent::GraphQl { text } => {
                let is_graphql = matches!(kept.content, KeptContent::GraphQl { .. });
                let media_type = if is_graphql {
                    "application/graphql"
                } else {
                    &media_type
                };
                let viewer = if is_answer {
                    &mut self.answer
                } else {
                    &mut self.request
                };
                let viewer = viewer.get_or_insert_with(|| {
                    let got = got(media_type, text);
                    let body = AnswerBody::open(&got, window, cx);
                    Viewer { got, body }
                });
                viewer.body.show(&viewer.got, window, cx)
            }
        };
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .children(cut)
            .child(shown)
            .into_any_element()
    }

    fn draw(
        &mut self,
        newtab: Button,
        window: &mut Window,
        cx: &mut Context<HistoryScreen>,
    ) -> Option<AnyElement> {
        let entry = Arc::clone(&self.entry);
        let sent = SentRequest::of(&entry.event)?;
        let bytes = match (self.part, sent.result) {
            (Part::AnswerBody, SendResult::Answered { body_bytes, .. }) => *body_bytes,
            _ => sent.body_bytes,
        };
        let shown = match self.part.headers(&sent) {
            Some(headers) => self.headers(headers, window, cx),
            None => self.body(bytes, window, cx),
        };
        let parts = Part::all(&sent).into_iter();
        let screen = cx.entity();
        let tabs = TabRow::new(
            "history-whole-parts",
            Msg::HistoryWholeParts.text(cx),
            parts.map(|part| part.choice(&sent, cx)).collect(),
            self.part,
            move |part: &Part, _, cx| {
                screen.update(cx, |screen, cx| screen.show_part(*part, cx));
            },
        );
        let footer = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(12.))
            .min_h(px(57.))
            .px(px(20.))
            .py(px(12.))
            .border_t_1()
            .border_color(tokens(cx).line)
            .text_color(tokens(cx).muted)
            .child(rich(&Msg::HistoryWholeSecrets, cx).flex_1().min_w_0())
            .child(newtab);
        let title = sent.title().text(cx);
        let frame = ModalFrame::new("history-whole", title, ModalKind::Form, &self.focus)
            .flex_col()
            .overflow_hidden()
            .w(px(WIDTH))
            .h(px(HEIGHT))
            .child(self.header(&sent, cx))
            .child(Self::facts(&sent, cx))
            .child(tabs)
            .child(shown)
            .child(footer);
        Some(frame.into_any_element())
    }
}

fn say(text: &Msg, cx: &App) -> AnyElement {
    div()
        .flex_1()
        .flex()
        .items_center()
        .justify_center()
        .p(px(30.))
        .child(
            words(text.text(cx))
                .text_size(px(17.))
                .font_weight(FontWeight::BOLD),
        )
        .into_any_element()
}

fn scrolled(scroll: &ScrollHandle, event: &KeyDownEvent) -> bool {
    let held = event.keystroke.modifiers;
    if held.platform || held.control || held.alt {
        return false;
    }
    let (now, most) = (scroll.offset(), scroll.max_offset());
    let page = (scroll.bounds().size.height - px(LINE)).max(px(LINE));
    let y = match event.keystroke.key.as_str() {
        "down" => now.y - px(LINE),
        "up" => now.y + px(LINE),
        "pagedown" => now.y - page,
        "pageup" => now.y + page,
        "home" => px(0.),
        "end" => -most.y,
        _ => return false,
    };
    scroll.set_offset(point(now.x, y.clamp(-most.y, px(0.))));
    true
}

impl HoldsBody for HistoryScreen {
    const SAVES: bool = false;

    fn with_body(
        &mut self,
        got: &Got,
        cx: &mut Context<Self>,
        change: impl FnOnce(&mut AnswerBody, &mut Context<Self>),
    ) {
        let Some(whole) = &mut self.whole else {
            return;
        };
        let mut viewers = [&mut whole.answer, &mut whole.request]
            .into_iter()
            .flatten();
        if let Some(viewer) = viewers.find(|viewer| viewer.got == *got) {
            change(&mut viewer.body, cx);
            cx.notify();
        }
    }

    fn save_body(&mut self, _: &Got, _: &mut Window, _: &mut Context<Self>) {}
}

impl HistoryScreen {
    pub fn has_modal(&self) -> bool {
        self.whole.is_some()
    }

    pub fn leave(&mut self, cx: &mut Context<Self>) {
        let was_opening = self.opening.take().is_some();
        if self.whole.take().is_some() || was_opening {
            cx.notify();
        }
    }

    pub fn focus_the_window(&self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(whole) = &self.whole {
            whole.focus.safe().focus(window, cx);
        }
    }

    pub(crate) fn open_whole(
        &mut self,
        entry: &Entry,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.has_modal() {
            return;
        }
        let Some(part) =
            SentRequest::of(&entry.event).and_then(|sent| Part::all(&sent).first().copied())
        else {
            return;
        };
        self.selected = Some(entry.stamp.id);
        self.whole = Some(Whole {
            entry: Arc::clone(entry),
            focus: ModalFocus::open(window, cx),
            part,
            kept: Kept::Waiting,
            answer: None,
            request: None,
            table: cx.focus_handle().tab_stop(true),
            scroll: ScrollHandle::new(),
        });
        self.outbox
            .send(Command::LoadHistoryBodies(cursor(entry)), cx);
        cx.notify();
    }

    fn close_whole(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(whole) = self.whole.take() {
            whole.focus.close(window, cx);
            cx.notify();
        }
    }

    fn read_bodies_again(&mut self, cx: &mut Context<Self>) {
        if let Some(whole) = &mut self.whole {
            whole.kept = Kept::Waiting;
            let again = Command::LoadHistoryBodies(cursor(&whole.entry));
            self.outbox.send(again, cx);
            cx.notify();
        }
    }

    pub(crate) fn bodies_came(&mut self, of: HistoryCursor, kept: Kept, cx: &mut Context<Self>) {
        if let Some(whole) = &mut self.whole
            && cursor(&whole.entry) == of
            && matches!(whole.kept, Kept::Waiting)
        {
            whole.kept = kept;
            cx.notify();
        }
    }

    fn show_part(&mut self, part: Part, cx: &mut Context<Self>) {
        if let Some(whole) = &mut self.whole
            && whole.part != part
        {
            whole.part = part;
            whole.scroll = ScrollHandle::new();
            cx.notify();
        }
    }

    pub(super) fn whole_buttons(&self, entry: &Entry, cx: &Context<Self>) -> Option<AnyElement> {
        SentRequest::of(&entry.event)?;
        let newtab = self.newtab_button("history-newtab", entry, cx).w_full();
        let entry = Arc::clone(entry);
        let button = Button::new("history-whole-open", Msg::HistoryWhole.text(cx))
            .w_full()
            .on_click(cx.listener(move |screen, _, window, cx| {
                screen.open_whole(&entry, window, cx);
            }));
        let buttons = div().flex().flex_col().gap(px(8.)).mt(px(12.));
        Some(buttons.child(button).child(newtab).into_any_element())
    }

    fn newtab_button(&self, id: &'static str, entry: &Entry, cx: &Context<Self>) -> Button {
        let is_opening = self.opening == Some(entry.stamp.id);
        let label = if is_opening {
            Msg::HistoryNewtabOpening
        } else {
            Msg::HistoryNewtab
        };
        let entry = Arc::clone(entry);
        Button::new(id, label.text(cx))
            .primary()
            .disabled(self.opening.is_some())
            .working(is_opening)
            .on_click(cx.listener(move |screen, _, _, cx| screen.open_in_a_tab(&entry, cx)))
    }

    fn open_in_a_tab(&mut self, entry: &Entry, cx: &mut Context<Self>) {
        if self.opening.is_some() {
            return;
        }
        self.opening = Some(entry.stamp.id);
        let reopen = RequestCommand::Reopen(Arc::clone(entry));
        self.outbox.send(Command::Request(reopen), cx);
        cx.notify();
    }

    pub(crate) fn entry_reopened(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.opening = None;
        self.close_whole(window, cx);
        cx.notify();
    }

    pub(crate) fn entry_not_reopened(&mut self, cx: &mut Context<Self>) {
        self.opening = None;
        cx.notify();
    }

    pub(super) fn whole_window(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let entry = Arc::clone(&self.whole.as_ref()?.entry);
        let newtab = self.newtab_button("history-whole-newtab", &entry, cx);
        self.whole.as_mut()?.draw(newtab, window, cx)
    }
}
