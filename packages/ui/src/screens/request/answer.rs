use std::time::Duration;

use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, Context, Div, FontWeight, Rgba, div, px};
use pirap_application::ports::{Answer, TestVerdict};
use pirap_components::{
    Button, Columns, Mark, Named as _, TabChoice, TabRow, Tone, Track, banner, code, rich, words,
};
use pirap_icons::Icon;
use pirap_text::{Msg, digits, duration, size};
use pirap_themes::{Tokens, tokens};

use super::RequestScreen;
use super::failure::{About, Failure, Way};
use super::model::{Page, RequestCommand};
use super::outcome::{Got, Reply};
use super::reason::reason_of;

const BAR_WIDTH: f32 = 180.;
const BAR_ROUND: u128 = 1600;
const WIDEST: f32 = 360.;
const PAIRS: Columns<2> = Columns {
    tracks: [Track::Share(150.), Track::Share(260.)],
    padding: 16.,
    gap: 12.,
};
const COOKIES: Columns<3> = Columns {
    tracks: [Track::Share(120.), Track::Share(180.), Track::Share(180.)],
    padding: 16.,
    gap: 12.,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AnswerPart {
    #[default]
    Body,
    Headers,
    Cookies,
    Tests,
}

fn ink_of(status: u16, tokens: &Tokens) -> Rgba {
    match status {
        200..=299 => tokens.green,
        300..=399 => tokens.accent,
        100..=199 => tokens.muted,
        _ => tokens.red,
    }
}

fn cookies(answer: &Answer) -> Vec<[String; 3]> {
    let set = answer.headers.iter();
    let set = set.filter(|(name, _)| name.eq_ignore_ascii_case("set-cookie"));
    set.map(|(_, line)| {
        let (pair, more) = line.split_once(';').unwrap_or((line, ""));
        let (name, value) = pair.split_once('=').unwrap_or((pair, ""));
        [name, value, more].map(|part| part.trim().to_owned())
    })
    .collect()
}

fn centred(cx: &gpui_kit::App) -> Div {
    div()
        .flex_1()
        .min_h_0()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(10.))
        .p(px(24.))
        .text_center()
        .text_color(tokens(cx).muted)
}

fn title(text: impl Into<gpui_kit::SharedString>, cx: &gpui_kit::App) -> AnyElement {
    words(text)
        .text_size(px(17.))
        .font_weight(FontWeight::BOLD)
        .text_color(tokens(cx).ink)
        .into_any_element()
}

impl RequestScreen {
    fn answer_body(
        &mut self,
        _page: &Page,
        got: &Got,
        _window: &mut gpui_kit::Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let text = String::from_utf8_lossy(&got.answer.body);
        let text: String = text.chars().take(4000).collect();
        div()
            .id("answer-body")
            .overflow_y_scroll()
            .flex_1()
            .min_h_0()
            .p(px(16.))
            .bg(tokens(cx).sunk)
            .child(code(text))
            .into_any_element()
    }

    fn send_again(&self, cx: &mut Context<Self>) -> Button {
        Button::new("send-again", Msg::RequestSendAgain.text(cx))
            .on_click(cx.listener(|screen, _, _, cx| screen.send_now(cx)))
    }

    fn follow_way(&mut self, way: &Way, window: &mut gpui_kit::Window, cx: &mut Context<Self>) {
        match way {
            Way::Section(section) => self.show_section(*section, cx),
            Way::Environment => self.send(RequestCommand::OpenEnvironment, cx),
            Way::ChooseFile(path) => self.choose_again(path.clone(), window, cx),
        }
    }

    fn way(
        &self,
        id: impl Into<gpui_kit::ElementId>,
        way: Way,
        page: &Page,
        cx: &mut Context<Self>,
    ) -> Button {
        let label = match &way {
            Way::Section(section) => section.opens(),
            Way::Environment => match &page.around.environment {
                Some(name) => Msg::RequestOpenEnvironment { name: name.clone() },
                None => Msg::RequestOpenEnvironments,
            },
            Way::ChooseFile(_) => Msg::RequestChooseFile,
        };
        Button::new(id, label.text(cx))
            .on_click(cx.listener(move |screen, _, window, cx| screen.follow_way(&way, window, cx)))
    }

    fn not_sent(page: &Page, cx: &gpui_kit::App) -> AnyElement {
        let about = if page.request.url.trim().is_empty() {
            Msg::RequestNoUrlAbout
        } else {
            Msg::RequestNoAnswerAbout
        };
        centred(cx)
            .child(title(Msg::RequestNoAnswer.text(cx), cx))
            .child(rich(&about, cx))
            .into_any_element()
    }

    fn sending(page: &Page, spent: Duration, cx: &gpui_kit::App) -> AnyElement {
        let tokens = tokens(cx);
        let millis = u64::try_from(spent.as_millis()).unwrap_or(u64::MAX);
        let tenths = millis / 100 * 100;
        let shown = (spent.as_millis() % BAR_ROUND) as f32 / BAR_ROUND as f32;
        let still = cx.reduce_motion();
        let start = if still { 0. } else { shown * 1.4 - 0.4 };
        let bar = div()
            .relative()
            .overflow_hidden()
            .w(px(BAR_WIDTH))
            .h(px(4.))
            .rounded_full()
            .bg(tokens.line)
            .child(
                div()
                    .absolute()
                    .top_0()
                    .left(px(BAR_WIDTH * start))
                    .w(px(BAR_WIDTH * 0.45))
                    .h_full()
                    .rounded_full()
                    .bg(tokens.accent),
            );
        let time = if tenths < 1000 {
            format!("0.{} s", tenths / 100)
        } else {
            duration(tenths)
        };
        centred(cx)
            .child(bar)
            .child(title(Msg::RequestSending.text(cx), cx))
            .child(words(Msg::RequestSendingTime { time }.text(cx)))
            .children(
                page.around
                    .host
                    .as_ref()
                    .map(|host| rich(&Msg::RequestSendingHost { host: host.clone() }, cx)),
            )
            .child(words(Msg::RequestSendingAbout.text(cx)))
            .into_any_element()
    }

    fn stopped(&self, page: &Page, cx: &mut Context<Self>) -> AnyElement {
        let from = page.around.host.as_ref();
        let from = from.map(|host| Msg::RequestStoppedHost { host: host.clone() });
        centred(cx)
            .child(title(Msg::RequestStopped.text(cx), cx))
            .children(from.map(|from| rich(&from, cx)))
            .child(
                words(Msg::RequestStoppedAbout.text(cx))
                    .max_w(px(WIDEST))
                    .text_color(tokens(cx).amber),
            )
            .child(self.send_again(cx))
            .into_any_element()
    }

    fn failed(&self, page: &Page, failure: Failure, cx: &mut Context<Self>) -> AnyElement {
        let tokens = tokens(cx);
        let mut state = centred(cx)
            .child(Icon::Warning.sized(28.).text_color(tokens.red))
            .child(title(failure.title.text(cx), cx));
        state = match failure.about {
            About::Said(about) => state.child(rich(&about, cx).max_w(px(WIDEST))),
            About::Technical(reason) => state.child(
                code(reason)
                    .max_w(px(WIDEST))
                    .max_h(px(160.))
                    .overflow_hidden(),
            ),
            About::Listed(about, lacks) => {
                let rows = lacks.into_iter().enumerate().map(|(index, lack)| {
                    div()
                        .flex()
                        .items_center()
                        .gap(px(12.))
                        .px(px(12.))
                        .py(px(8.))
                        .when(index > 0, |row| row.border_t_1().border_color(tokens.line))
                        .child(
                            rich(&lack.said, cx)
                                .flex_1()
                                .min_w_0()
                                .text_left()
                                .text_color(tokens.ink),
                        )
                        .child(self.way(("fill", index), lack.way, page, cx))
                });
                let rows: Vec<_> = rows.collect();
                state.child(rich(&about, cx).max_w(px(WIDEST))).child(
                    div()
                        .id("missing-values")
                        .overflow_y_scroll()
                        .flex_none()
                        .w_full()
                        .max_w(px(460.))
                        .max_h(px(260.))
                        .rounded(px(10.))
                        .border_1()
                        .border_color(tokens.line)
                        .children(rows),
                )
            }
        };
        let way = failure.way.map(|way| self.way("way-out", way, page, cx));
        state
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .justify_center()
                    .gap(px(8.))
                    .child(self.send_again(cx))
                    .children(way),
            )
            .into_any_element()
    }

    fn facts(got: &Got, cx: &gpui_kit::App) -> AnyElement {
        let answer = &got.answer;
        let reason = match answer.reason.as_str() {
            "" => reason_of(answer.status),
            reason => reason,
        };
        let status = format!("{} {reason}", answer.status);
        let millis = u64::try_from(answer.timings.total.as_millis()).unwrap_or(u64::MAX);
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(16.))
            .h(px(39.))
            .px(px(16.))
            .child(
                words(status.trim_end().to_owned())
                    .min_w_0()
                    .truncate()
                    .font_weight(FontWeight::BOLD)
                    .text_color(ink_of(answer.status, tokens(cx))),
            )
            .child(words(duration(millis)).flex_none())
            .child(words(size(answer.body_size)).flex_none())
            .into_any_element()
    }

    fn pairs(rows: &[(String, String)], cx: &gpui_kit::App) -> AnyElement {
        let tokens = tokens(cx);
        let rows = rows.iter().map(|(name, value)| {
            PAIRS
                .row()
                .child(PAIRS.cell(0).child(code(name.clone()).truncate()))
                .child(
                    PAIRS
                        .cell(1)
                        .child(code(value.clone()).min_w_0().text_color(tokens.muted)),
                )
                .py(px(7.))
                .border_b_1()
                .border_color(tokens.line)
        });
        div()
            .id("answer-headers")
            .overflow_y_scroll()
            .flex_1()
            .min_h_0()
            .children(rows)
            .into_any_element()
    }

    fn cookies(answer: &Answer, cx: &gpui_kit::App) -> AnyElement {
        let tokens = tokens(cx);
        let cookies = cookies(answer);
        if cookies.is_empty() {
            return centred(cx)
                .child(words(Msg::RequestNoCookies.text(cx)))
                .into_any_element();
        }
        let head = [
            Msg::RequestCookieName,
            Msg::RequestCookieValue,
            Msg::RequestCookieMore,
        ];
        let head = COOKIES.header(head.map(|name| name.text(cx)), 32., cx);
        let rows = cookies.into_iter().map(|cookie| {
            let cells = cookie.into_iter().enumerate();
            let cells = cells.map(|(at, text)| COOKIES.cell(at).child(code(text).truncate()));
            COOKIES
                .row()
                .children(cells)
                .py(px(7.))
                .border_t_1()
                .border_color(tokens.line)
        });
        div()
            .id("answer-cookies")
            .overflow_y_scroll()
            .flex_1()
            .min_h_0()
            .child(head)
            .children(rows)
            .into_any_element()
    }

    fn tests(got: &Got, cx: &gpui_kit::App) -> AnyElement {
        let tokens = tokens(cx);
        if got.scripts.tests.is_empty() && got.scripts.problems.is_empty() {
            return centred(cx)
                .child(words(Msg::RequestNoTests.text(cx)))
                .child(rich(&Msg::RequestNoTestsAbout, cx))
                .into_any_element();
        }
        let line_of = |line: Option<u32>, cx: &gpui_kit::App| {
            let line = line.map(|line| Msg::RequestTestLine { line: digits(line) });
            line.map(|line| words(line.text(cx)).flex_none().text_color(tokens.muted))
        };
        let row = |icon: Icon, ink: Rgba, spoken: gpui_kit::SharedString, name: String| {
            div()
                .id(spoken.clone())
                .role(gpui_kit::Role::ListItem)
                .named(spoken)
                .flex()
                .items_start()
                .gap(px(9.))
                .px(px(16.))
                .py(px(8.))
                .border_b_1()
                .border_color(tokens.line)
                .child(icon.sized(16.).text_color(ink))
                .child(words(name).flex_1().min_w_0())
        };
        let problems = got.scripts.problems.iter().map(|problem| {
            let name = problem.place.title.clone();
            let title = match problem.error.line {
                Some(line) => Msg::RequestFailScriptLine {
                    name,
                    line: digits(line),
                },
                None => Msg::RequestFailScript { name },
            };
            let said = title.text(cx);
            row(Icon::Warning, tokens.red, said.clone(), said.to_string()).child(
                code(problem.error.fault.to_string())
                    .flex_1()
                    .text_color(tokens.red),
            )
        });
        let tests = got.scripts.tests.iter().map(|test| {
            let name = test.result.name.clone();
            match &test.result.verdict {
                TestVerdict::Passed => {
                    let spoken = Msg::RequestTestPassed { name: name.clone() };
                    row(Icon::Check, tokens.green, spoken.text(cx), name)
                }
                TestVerdict::Skipped => {
                    let spoken = Msg::RequestTestSkipped { name: name.clone() };
                    row(Icon::Minus, tokens.muted, spoken.text(cx), name)
                }
                TestVerdict::Failed { reason, line } => {
                    let spoken = Msg::RequestTestFailed { name: name.clone() };
                    row(Icon::Close, tokens.red, spoken.text(cx), name)
                        .child(
                            code(reason.clone())
                                .flex_1()
                                .min_w_0()
                                .text_color(tokens.red),
                        )
                        .children(line_of(*line, cx))
                }
            }
        });
        let rows: Vec<_> = problems.chain(tests).collect();
        div()
            .id("answer-tests")
            .overflow_y_scroll()
            .flex_1()
            .min_h_0()
            .children(rows)
            .into_any_element()
    }

    fn part(&self, page: &Page) -> AnswerPart {
        let picked = self.answer_part.get(&page.item.path);
        picked.copied().unwrap_or_default()
    }

    fn parts(&self, page: &Page, got: &Got, cx: &mut Context<Self>) -> AnyElement {
        let count = |number: usize| digits(number as u64);
        let headers = count(got.answer.headers.len());
        let set = cookies(&got.answer).len();
        let tests = got.scripts.count_of_tests();
        let tab = |part, name: Msg, mark: Option<String>, cx: &gpui_kit::App| {
            let name = name.text(cx);
            match mark {
                Some(mark) => TabChoice::new(part, name.clone())
                    .mark(Mark::Count(mark.clone().into()), format!("{name} {mark}")),
                None => TabChoice::new(part, name),
            }
        };
        let choices = vec![
            tab(AnswerPart::Body, Msg::RequestAnswerBody, None, cx),
            tab(
                AnswerPart::Headers,
                Msg::RequestAnswerHeaders,
                Some(headers),
                cx,
            ),
            tab(
                AnswerPart::Cookies,
                Msg::RequestAnswerCookies,
                (set > 0).then(|| count(set)),
                cx,
            ),
            tab(
                AnswerPart::Tests,
                Msg::RequestAnswerTests,
                tests.map(|tests| format!("{}/{}", digits(tests.passed), digits(tests.all))),
                cx,
            ),
        ];
        let screen = cx.entity();
        let path = page.item.path.clone();
        TabRow::new(
            "answer-parts",
            Msg::RequestAnswerSections.text(cx),
            choices,
            self.part(page),
            move |part: &AnswerPart, _, cx| {
                screen.update(cx, |screen, cx| {
                    screen.answer_part.insert(path.clone(), *part);
                    cx.notify();
                });
            },
        )
        .into_any_element()
    }

    fn answered(
        &mut self,
        page: &Page,
        got: &Got,
        window: &mut gpui_kit::Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let answer = &got.answer;
        let warning = if answer.is_body_cut {
            Some(Msg::RequestCut {
                size: size(answer.body.len() as u64),
            })
        } else {
            let is_open = answer.is_maybe_incomplete;
            is_open.then_some(Msg::RequestIncomplete)
        };
        let warning =
            warning.map(|warning| banner("answer-warning", Tone::Notice, &warning, Vec::new(), cx));
        let shown = match self.part(page) {
            AnswerPart::Body if answer.body.is_empty() => centred(cx)
                .child(words(Msg::RequestNoBody.text(cx)))
                .into_any_element(),
            AnswerPart::Body => self.answer_body(page, got, window, cx),
            AnswerPart::Headers => Self::pairs(&answer.headers, cx),
            AnswerPart::Cookies => Self::cookies(answer, cx),
            AnswerPart::Tests => Self::tests(got, cx),
        };
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .child(Self::facts(got, cx))
            .child(self.parts(page, got, cx))
            .children(warning)
            .child(shown)
            .into_any_element()
    }

    pub(super) fn answer(
        &mut self,
        page: &Page,
        window: &mut gpui_kit::Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        match &page.reply {
            Reply::NotSent => Self::not_sent(page, cx),
            Reply::Sending { since } => Self::sending(
                page,
                cx.background_executor().now().duration_since(*since),
                cx,
            ),
            Reply::Stopped => self.stopped(page, cx),
            Reply::Failed(problem) => self.failed(page, Failure::of(problem, &page.item.path), cx),
            Reply::Answered(got) => self.answered(page, got, window, cx),
        }
    }
}
