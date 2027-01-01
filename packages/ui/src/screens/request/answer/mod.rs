pub(in crate::screens) mod body;
mod cookies;
pub(in crate::screens::request) mod failure;
mod headers;
mod package_refusal;
mod reason;
mod tests;
mod visualize;
mod waiting;

use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, Div, FontWeight, Rgba, SharedString, Window, div, px};
use pirap_application::ports::ScriptMoment;
use pirap_components::{Mark, TabChoice, TabRow, Tone, banner, words};
use pirap_text::{Msg, duration, size};
use pirap_themes::{Tokens, tokens};

use super::RequestScreen;
use super::model::{Page, Question};
use super::outcome::{Got, Reply};
use failure::Failure;
use reason::reason_of;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AnswerPart {
    #[default]
    Body,
    Headers,
    Cookies,
    Tests,
    Visualize,
}

trait Part: Sized {
    fn mark(got: &Got) -> Mark;

    fn new(got: &Got, window: &mut Window, cx: &mut Context<RequestScreen>) -> Self;

    fn draw(
        &mut self,
        got: &Got,
        window: &mut Window,
        cx: &mut Context<RequestScreen>,
    ) -> AnyElement;
}

pub(super) struct AnswerParts {
    got: Got,
    body: Option<body::Body>,
    headers: Option<headers::Headers>,
    cookies: Option<cookies::Cookies>,
    tests: Option<tests::Tests>,
    visualize: visualize::PageOnScreen,
}

fn draw_one<T: Part>(
    part: &mut Option<T>,
    got: &Got,
    window: &mut Window,
    cx: &mut Context<RequestScreen>,
) -> AnyElement {
    part.get_or_insert_with(|| T::new(got, window, cx))
        .draw(got, window, cx)
}

impl AnswerParts {
    fn of(got: &Got) -> Self {
        Self {
            got: got.clone(),
            body: None,
            headers: None,
            cookies: None,
            tests: None,
            visualize: visualize::PageOnScreen::default(),
        }
    }

    #[cfg(feature = "perf")]
    pub fn has_drawn_the_lines_of(&self, got: &Got, cx: &App) -> bool {
        let body = self.body.as_ref().filter(|_| self.got == *got);
        body.is_some_and(|body| body.has_drawn_its_lines(cx))
    }

    fn draw(
        &mut self,
        part: AnswerPart,
        page: &Page,
        window: &mut Window,
        cx: &mut Context<RequestScreen>,
    ) -> AnyElement {
        let (got, own) = (&self.got, &page.item.path);
        match part {
            AnswerPart::Body => {
                let body = self
                    .body
                    .get_or_insert_with(|| body::Body::open(got, window, cx));
                body.own = Some(own.clone());
                body.draw(got, window, cx)
            }
            AnswerPart::Headers => draw_one(&mut self.headers, got, window, cx),
            AnswerPart::Cookies => draw_one(&mut self.cookies, got, window, cx),
            AnswerPart::Tests => {
                let kept = self.tests.take().filter(|tests| tests.own == *own);
                let tests = kept.unwrap_or_else(|| tests::Tests::open(got, own, cx));
                self.tests.insert(tests).draw(got, window, cx)
            }
            AnswerPart::Visualize => visualize::draw(&self.visualize, got, page, window, cx),
        }
    }
}

impl AnswerPart {
    const ALL: [Self; 5] = [
        Self::Body,
        Self::Headers,
        Self::Cookies,
        Self::Tests,
        Self::Visualize,
    ];

    fn choice(self, got: &Got, cx: &App) -> TabChoice<Self> {
        let (name, mark) = match self {
            Self::Body => (Msg::RequestAnswerBody, body::Body::mark(got)),
            Self::Headers => (Msg::RequestAnswerHeaders, headers::Headers::mark(got)),
            Self::Cookies => (Msg::RequestAnswerCookies, cookies::Cookies::mark(got)),
            Self::Tests => (Msg::RequestAnswerTests, tests::Tests::mark(got)),
            Self::Visualize => (Msg::RequestAnswerVisualize, Mark::Nothing),
        };
        let name = name.text(cx);
        let spoken = match &mark {
            Mark::Count(count) => format!("{name} {count}").into(),
            Mark::Nothing | Mark::Dot => name.clone(),
        };
        TabChoice::new(self, name).mark(mark, spoken)
    }
}

fn ink_of(status: u16, tokens: &Tokens) -> Rgba {
    match status {
        200..=299 => tokens.green,
        300..=399 => tokens.accent,
        100..=199 => tokens.muted,
        _ => tokens.red,
    }
}

fn centred(cx: &App) -> Div {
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

fn title(text: impl Into<SharedString>, cx: &App) -> AnyElement {
    words(text)
        .text_size(px(17.))
        .font_weight(FontWeight::BOLD)
        .text_color(tokens(cx).ink)
        .into_any_element()
}

impl RequestScreen {
    fn facts(got: &Got, cx: &App) -> AnyElement {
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

    fn part(&self, page: &Page) -> AnswerPart {
        let picked = self.answer_part.get(&page.item.path);
        picked.copied().unwrap_or_default()
    }

    pub(super) fn show_part(&mut self, part: AnswerPart, cx: &mut Context<Self>) {
        if let Some(page) = &self.model.page {
            let before = self.part(page);
            self.answer_part.insert(page.item.path.clone(), part);
            self.turn_to_the_page(before, cx);
            cx.notify();
        }
    }

    fn parts(&self, page: &Page, got: &Got, cx: &mut Context<Self>) -> AnyElement {
        let screen = cx.entity();
        TabRow::new(
            "answer-parts",
            Msg::RequestAnswerSections.text(cx),
            AnswerPart::ALL.map(|part| part.choice(got, cx)).to_vec(),
            self.part(page),
            move |part: &AnswerPart, _, cx| {
                screen.update(cx, |screen, cx| screen.show_part(*part, cx));
            },
        )
        .into_any_element()
    }

    fn answered(
        &mut self,
        page: &Page,
        got: &Got,
        window: &mut Window,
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
        let part = self.part(page);
        let path = page.item.path.clone();
        let kept = self.answer_parts.remove(&path);
        let kept = kept.filter(|parts| parts.got == *got);
        let parts = self
            .answer_parts
            .entry(path)
            .or_insert(kept.unwrap_or_else(|| AnswerParts::of(got)));
        let shown = parts.draw(part, page, window, cx);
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

    fn waits_for_an_answer(&self, page: &Page) -> bool {
        let waiting = match &self.model.question {
            Some(Question::Vault { path, asked, .. }) => Some((path, asked.script.moment)),
            Some(Question::Packages { path, asked, .. }) => Some((path, asked.script.moment)),
            _ => None,
        };
        waiting.is_some_and(|(path, moment)| {
            *path == page.item.path && moment == ScriptMoment::BeforeRequest
        })
    }

    pub(super) fn answer(
        &mut self,
        page: &Page,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let state = match &page.reply {
            Reply::Answered(got) => return self.answered(page, got, window, cx),
            Reply::NotSent | Reply::NoSchema(_) => Self::not_sent(page, cx),
            Reply::Sending { .. } if self.waits_for_an_answer(page) => Self::waiting(cx),
            Reply::Sending { since } if page.downloading.is_none() => {
                let now = cx.background_executor().now();
                Self::sending(page, now.duration_since(*since), cx)
            }
            Reply::Sending { .. } => Self::downloading(page, cx),
            Reply::Stopped => self.stopped(page, cx),
            Reply::StoppedBeforeSending => self.stopped_before_sending(cx),
            Reply::Failed(problem) => self.failed(page, Failure::of(problem, page), cx),
        };
        div()
            .id("answer-state")
            .size_full()
            .flex()
            .flex_col()
            .overflow_y_scroll()
            .child(div().my_auto().flex_none().child(state))
            .into_any_element()
    }
}
