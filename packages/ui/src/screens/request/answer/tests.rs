use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, Rgba, Role, SharedString, Window, div, px};
use pirap_application::ports::{ScriptMoment, TestVerdict};
use pirap_components::{Button, Mark, Named as _, code, rich, words};
use pirap_domain::DocPath;
use pirap_icons::Icon;
use pirap_text::{Msg, digits};
use pirap_themes::tokens;

use super::{Part, centred};
use crate::screens::request::RequestScreen;
use crate::screens::request::outcome::Got;

fn jump_to_line(
    id: (&'static str, usize),
    moment: ScriptMoment,
    line: u32,
    cx: &mut Context<RequestScreen>,
) -> Button {
    let label = Msg::RequestGoToLine { line: digits(line) };
    Button::new(id, label.text(cx)).on_click(cx.listener(move |screen, _, window, cx| {
        screen.show_script_line(moment, line, window, cx);
    }))
}

#[derive(Default)]
pub(super) struct Tests {
    pub own: Option<DocPath>,
}

impl Part for Tests {
    fn mark(got: &Got) -> Mark {
        match got.scripts.count_of_tests() {
            Some(tests) => {
                Mark::Count(format!("{}/{}", digits(tests.passed), digits(tests.all)).into())
            }
            None => Mark::Nothing,
        }
    }

    fn new(_: &Got, _: &mut Window, _: &mut Context<RequestScreen>) -> Self {
        Self::default()
    }

    fn draw(&mut self, got: &Got, _: &mut Window, cx: &mut Context<RequestScreen>) -> AnyElement {
        let tokens = tokens(cx);
        if got.scripts.tests.is_empty() && got.scripts.problems.is_empty() {
            return centred(cx)
                .child(words(Msg::RequestNoTests.text(cx)))
                .child(rich(&Msg::RequestNoTestsAbout, cx))
                .into_any_element();
        }
        let line_of = |line: Option<u32>, cx: &App| {
            let line = line.map(|line| Msg::RequestTestLine { line: digits(line) });
            line.map(|line| words(line.text(cx)).flex_none().text_color(tokens.muted))
        };
        let row = |icon: Icon, ink: Rgba, spoken: SharedString, name: String| {
            div()
                .id(spoken.clone())
                .role(Role::ListItem)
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
        let problems = got
            .scripts
            .problems
            .iter()
            .enumerate()
            .map(|(at, problem)| {
                let is_own = self.own.as_ref() == Some(&problem.place.document);
                let line = problem.error.line.filter(|_| is_own);
                let jump = line.map(|line| {
                    let id = ("script-line", at);
                    jump_to_line(id, problem.place.moment, line, cx)
                });
                let name = problem.place.title.clone();
                let title = match problem.error.line {
                    Some(line) => Msg::RequestFailScriptLine {
                        name,
                        line: digits(line),
                    },
                    None => Msg::RequestFailScript { name },
                };
                let said = title.text(cx);
                row(Icon::Warning, tokens.red, said.clone(), said.to_string())
                    .child(
                        code(problem.error.fault.to_string())
                            .flex_1()
                            .text_color(tokens.red),
                    )
                    .children(jump)
            });
        let mut rows: Vec<_> = problems.collect();
        let tests = got.scripts.tests.iter().enumerate().map(|(at, test)| {
            let is_own = self.own.as_ref() == Some(&test.place.document);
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
                    let jump = line.filter(|_| is_own).map(|line| {
                        let id = ("test-line", at);
                        jump_to_line(id, test.place.moment, line, cx).into_any_element()
                    });
                    let place =
                        jump.or_else(|| line_of(*line, cx).map(IntoElement::into_any_element));
                    let spoken = Msg::RequestTestFailed { name: name.clone() };
                    row(Icon::Close, tokens.red, spoken.text(cx), name)
                        .child(
                            code(reason.clone())
                                .flex_1()
                                .min_w_0()
                                .text_color(tokens.red),
                        )
                        .children(place)
                }
            }
        });
        rows.extend(tests);
        div()
            .id("answer-tests")
            .overflow_y_scroll()
            .flex_1()
            .min_h_0()
            .children(rows)
            .into_any_element()
    }
}
