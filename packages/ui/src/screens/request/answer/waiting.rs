use std::time::Duration;

use gpui_kit::base::TestSupportExt as _;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, Div, ElementId, Role, Window, div, px};
use pirap_application::ports::ScriptMoment;
use pirap_components::{Button, Named as _, code, rich, words};
use pirap_icons::Icon;
use pirap_text::{Msg, digits, duration, megabytes};
use pirap_themes::tokens;

use super::failure::{About, Failure, Way};
use super::package_refusal::Refused;
use super::{centred, title};
use crate::screens::request::RequestScreen;
use crate::screens::request::model::{Page, RequestCommand};
use crate::screens::request::package_question::space_meter;

const BAR_WIDTH: f32 = 180.;
const BAR_ROUND: u128 = 1600;
const WIDEST: f32 = 360.;
const PACKAGE_BAR_WIDTH: f32 = 300.;
const PACKAGE_WIDEST: f32 = 500.;
const FACT_LABEL: f32 = 80.;
const METER_WIDTH: f32 = 320.;

impl RequestScreen {
    fn open_the_lock(&self, cx: &mut Context<Self>) -> Button {
        Button::new("open-package-lock", Msg::RequestPackageOpenLock.text(cx)).on_click(
            cx.listener(|screen, _, _, cx| screen.send(RequestCommand::OpenPackageLock, cx)),
        )
    }

    fn package_refused(state: Div, refused: Refused, cx: &App) -> Div {
        let tokens = tokens(cx);
        let paragraph = |said: &Msg| rich(said, cx).max_w(px(PACKAGE_WIDEST));
        let facts = refused.facts.into_iter().map(|fact| {
            div()
                .flex()
                .gap(px(12.))
                .child(
                    words(fact.label.text(cx))
                        .flex_none()
                        .w(px(FACT_LABEL))
                        .text_left(),
                )
                .child(
                    code(fact.value)
                        .min_w_0()
                        .text_left()
                        .text_color(if fact.is_wrong {
                            tokens.red
                        } else {
                            tokens.ink
                        }),
                )
        });
        let facts: Vec<Div> = facts.collect();
        let has_facts = !facts.is_empty();
        state
            .children(refused.paragraphs.iter().map(paragraph))
            .when(has_facts, |state| {
                state.child(div().flex().flex_col().gap(px(2.)).children(facts))
            })
            .children(refused.space.map(|space| {
                let meter = space_meter("package-space", space.bytes, space.most, cx);
                div().flex().w(px(METER_WIDTH)).child(meter)
            }))
            .children(refused.reason.map(|reason| {
                code(reason)
                    .max_w(px(PACKAGE_WIDEST))
                    .max_h(px(80.))
                    .overflow_hidden()
            }))
            .children(refused.then.iter().map(paragraph))
    }

    fn send_again(&self, label: Msg, cx: &mut Context<Self>) -> Button {
        Button::new("send-again", label.text(cx))
            .on_click(cx.listener(|screen, _, _, cx| screen.send_now(cx)))
    }

    fn follow_way(&mut self, way: &Way, window: &mut Window, cx: &mut Context<Self>) {
        match way {
            Way::Section(section) => self.show_section(*section, window, cx),
            Way::ScriptLine { moment, line } => {
                self.show_script_line(*moment, *line, window, cx);
            }
            Way::Environment => self.send(RequestCommand::OpenEnvironment, cx),
            Way::ChooseFile(purpose, path) => {
                self.choose_again(*purpose, path.clone(), window, cx);
            }
        }
    }

    fn way(
        &self,
        id: impl Into<ElementId>,
        way: Way,
        page: &Page,
        cx: &mut Context<Self>,
    ) -> Button {
        let label = match &way {
            Way::Section(section) => section.opens(),
            Way::ScriptLine { line, .. } => Msg::RequestGoToLine {
                line: digits(*line),
            },
            Way::Environment => match &page.around.environment {
                Some(name) => Msg::RequestOpenEnvironment { name: name.clone() },
                None => Msg::RequestOpenEnvironments,
            },
            Way::ChooseFile(..) => Msg::RequestChooseFile,
        };
        Button::new(id, label.text(cx))
            .on_click(cx.listener(move |screen, _, window, cx| screen.follow_way(&way, window, cx)))
    }

    pub(super) fn not_sent(page: &Page, cx: &App) -> AnyElement {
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

    pub(super) fn sending(page: &Page, spent: Duration, cx: &App) -> AnyElement {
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

    pub(super) fn downloading(page: &Page, cx: &App) -> AnyElement {
        let tokens = tokens(cx);
        let Some(shown) = page.downloading else {
            return centred(cx).into_any_element();
        };
        let (number, of) = (digits(shown.number as u64), digits(shown.of as u64));
        let done = megabytes(shown.done);
        let (share, how_far) = match shown.total.filter(|total| *total > 0) {
            Some(total) => (
                shown.done as f64 / total as f64,
                Msg::RequestPackageLoadingOf {
                    done,
                    total: megabytes(total),
                    number,
                    of,
                },
            ),
            None => (
                shown.number.saturating_sub(1) as f64 / shown.of.max(1) as f64,
                Msg::RequestPackageLoading { done, number, of },
            ),
        };
        let share = share.clamp(0., 1.);
        let bar = div()
            .id("package-download")
            .test_support()
            .role(Role::ProgressIndicator)
            .named(Msg::RequestPackageBar.text(cx))
            .aria_numeric_value((share * 100.).round())
            .aria_min_numeric_value(0.)
            .aria_max_numeric_value(100.)
            .w(px(PACKAGE_BAR_WIDTH))
            .h(px(6.))
            .rounded_full()
            .overflow_hidden()
            .bg(tokens.line)
            .child(
                div()
                    .w(px(PACKAGE_BAR_WIDTH * share as f32))
                    .h_full()
                    .bg(tokens.accent),
            );
        let then = match shown.moment {
            ScriptMoment::BeforeRequest => Msg::RequestPackageThenSend,
            ScriptMoment::AfterAnswer => Msg::RequestPackageThenShow,
        };
        centred(cx)
            .child(title(Msg::RequestPackageLoadingTitle.text(cx), cx))
            .child(bar)
            .child(words(how_far.text(cx)))
            .child(words(then.text(cx)).max_w(px(WIDEST)))
            .into_any_element()
    }

    pub(super) fn waiting(cx: &App) -> AnyElement {
        centred(cx)
            .child(Icon::History.sized(28.).text_color(tokens(cx).amber))
            .child(title(Msg::RequestVaultWaiting.text(cx), cx))
            .child(words(Msg::RequestVaultWaitingAbout.text(cx)))
            .into_any_element()
    }

    pub(super) fn stopped(&self, page: &Page, cx: &mut Context<Self>) -> AnyElement {
        let from = page.around.host.as_ref();
        let from = from.map(|host| Msg::RequestStoppedHost { host: host.clone() });
        centred(cx)
            .child(title(Msg::RequestStopped.text(cx), cx))
            .children(from.map(|from| rich(&from, cx)))
            .child(words(Msg::RequestStoppedAbout.text(cx)).max_w(px(WIDEST)))
            .child(self.send_again(Msg::RequestSendAgain, cx))
            .into_any_element()
    }

    pub(super) fn stopped_before_sending(&self, cx: &mut Context<Self>) -> AnyElement {
        centred(cx)
            .child(title(Msg::RequestStopped.text(cx), cx))
            .child(words(Msg::RequestFailNotSent.text(cx)).max_w(px(WIDEST)))
            .child(self.send_again(Msg::RequestSendAgain, cx))
            .into_any_element()
    }

    pub(super) fn failed(
        &self,
        page: &Page,
        failure: Failure,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let tokens = tokens(cx);
        let ink = match failure.about {
            About::NotAllowed(_) | About::Package(_) => tokens.amber,
            About::Said(_) | About::Technical(_) | About::Listed(..) => tokens.red,
        };
        let is_of_a_package = matches!(failure.about, About::Package(_));
        let mut state = centred(cx)
            .when(is_of_a_package, |state| state.gap(px(6.)).p(px(12.)))
            .child(
                Icon::Warning
                    .sized(if is_of_a_package { 22. } else { 28. })
                    .text_color(ink),
            )
            .child(title(failure.title.text(cx), cx));
        let (mut again, mut opens_the_lock) = (Some(Msg::RequestSendAgain), false);
        state = match failure.about {
            About::Package(refused) => {
                again = refused.again.clone();
                opens_the_lock = refused.opens_the_lock;
                Self::package_refused(state, *refused, cx)
            }
            About::Said(about) => state.child(rich(&about, cx).max_w(px(WIDEST))),
            About::NotAllowed(about) => state
                .child(words(about.text(cx)).max_w(px(WIDEST)))
                .child(words(Msg::RequestVaultAskAgain.text(cx)).max_w(px(WIDEST))),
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
                    .children(again.map(|label| self.send_again(label, cx)))
                    .children(way)
                    .children(opens_the_lock.then(|| self.open_the_lock(cx))),
            )
            .into_any_element()
    }
}
