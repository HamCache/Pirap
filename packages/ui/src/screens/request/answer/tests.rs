use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, Rgba, Role, SharedString, Window, div, px};
use pirap_application::ScriptProblem;
use pirap_application::ports::{FinishedTest, ScriptMoment, TestVerdict};
use pirap_components::{Button, Mark, Named as _, code, rich, words};
use pirap_domain::DocPath;
use pirap_icons::Icon;
use pirap_text::{Msg, digits};
use pirap_themes::tokens;

use super::centred;
use super::failure::Problem;
use crate::screens::request::RequestScreen;
use crate::screens::request::outcome::Got;
use crate::shared::rows::Rows;

const USUAL_HEIGHT: f32 = 38.;

pub(super) struct Tests {
    pub own: DocPath,
    rows: Rows,
}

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

fn line_of_problem(problem: &ScriptProblem, own: &DocPath) -> Option<u32> {
    let is_own = problem.place.document == *own;
    problem.error.line.filter(|_| is_own)
}

fn line_of_test(test: &FinishedTest, own: &DocPath) -> Option<u32> {
    match test.result.verdict {
        TestVerdict::Failed { line, .. } => line.filter(|_| test.place.document == *own),
        TestVerdict::Passed | TestVerdict::Skipped => None,
    }
}

fn row(
    index: usize,
    (icon, ink): (Icon, Rgba),
    spoken: SharedString,
    name: SharedString,
    cx: &App,
) -> impl ParentElement + IntoElement + use<> {
    div()
        .id(("answer-test", index))
        .role(Role::ListItem)
        .named(spoken)
        .flex()
        .items_start()
        .gap(px(9.))
        .px(px(16.))
        .py(px(8.))
        .border_b_1()
        .border_color(tokens(cx).line)
        .child(icon.sized(16.).text_color(ink))
        .child(words(name).flex_1().min_w_0())
}

fn problem_row(
    index: usize,
    problem: &ScriptProblem,
    own: &DocPath,
    cx: &mut Context<RequestScreen>,
) -> AnyElement {
    let tokens = tokens(cx);
    let jump = line_of_problem(problem, own)
        .map(|line| jump_to_line(("script-line", index), problem.place.moment, line, cx));
    let Problem { title, refusal } = Problem::of(problem, Some(own));
    let said = title.text(cx);
    let (ink, why) = match refusal {
        Some(refusal) => (tokens.amber, words(refusal.text(cx))),
        None => (tokens.red, code(problem.error.fault.to_string())),
    };
    row(index, (Icon::Warning, ink), said.clone(), said, cx)
        .child(why.flex_1().min_w_0().text_color(ink))
        .children(jump)
        .into_any_element()
}

fn test_row(
    index: usize,
    at: usize,
    test: &FinishedTest,
    own: &DocPath,
    cx: &mut Context<RequestScreen>,
) -> AnyElement {
    let tokens = tokens(cx);
    let name = test.result.name.clone();
    match &test.result.verdict {
        TestVerdict::Passed => {
            let spoken = Msg::RequestTestPassed { name: name.clone() };
            let mark = (Icon::Check, tokens.green);
            row(index, mark, spoken.text(cx), name.into(), cx).into_any_element()
        }
        TestVerdict::Skipped => {
            let spoken = Msg::RequestTestSkipped { name: name.clone() };
            let mark = (Icon::Minus, tokens.muted);
            row(index, mark, spoken.text(cx), name.into(), cx).into_any_element()
        }
        TestVerdict::Failed { reason, line } => {
            let place = match (line_of_test(test, own), line) {
                (Some(line), _) => {
                    let jump = jump_to_line(("test-line", at), test.place.moment, line, cx);
                    Some(jump.into_any_element())
                }
                (None, Some(line)) => {
                    let line = Msg::RequestTestLine {
                        line: digits(*line),
                    };
                    let line = words(line.text(cx)).flex_none().text_color(tokens.muted);
                    Some(line.into_any_element())
                }
                (None, None) => None,
            };
            let spoken = Msg::RequestTestFailed { name: name.clone() };
            let mark = (Icon::Close, tokens.red);
            let reason = code(reason.clone()).flex_1().min_w_0();
            row(index, mark, spoken.text(cx), name.into(), cx)
                .child(reason.text_color(tokens.red))
                .children(place)
                .into_any_element()
        }
    }
}

impl Tests {
    pub fn mark(got: &Got) -> Mark {
        match got.scripts.count_of_tests() {
            Some(tests) => {
                Mark::Count(format!("{}/{}", digits(tests.passed), digits(tests.all)).into())
            }
            None => Mark::Nothing,
        }
    }

    pub fn open(got: &Got, own: &DocPath, cx: &mut App) -> Self {
        let problems = got.scripts.problems.iter();
        let tests = got.scripts.tests.iter();
        let lines = problems
            .map(|problem| line_of_problem(problem, own))
            .chain(tests.map(|test| line_of_test(test, own)));
        let stops = lines.map(|line| line.map(|_| cx.focus_handle())).collect();
        let focus = cx.focus_handle().tab_stop(true);
        Self {
            own: own.clone(),
            rows: Rows::with_stops(stops, USUAL_HEIGHT, focus),
        }
    }

    pub fn draw(
        &mut self,
        got: &Got,
        window: &Window,
        cx: &mut Context<RequestScreen>,
    ) -> AnyElement {
        if got.scripts.tests.is_empty() && got.scripts.problems.is_empty() {
            return centred(cx)
                .child(words(Msg::RequestNoTests.text(cx)))
                .child(rich(&Msg::RequestNoTestsAbout, cx))
                .into_any_element();
        }
        let frame = div()
            .id("answer-tests")
            .role(Role::List)
            .named(Msg::RequestAnswerTests.text(cx));
        let (screen, got, own) = (cx.entity(), got.clone(), self.own.clone());
        let row = move |index: usize, cx: &mut App| {
            let (problems, tests) = (&got.scripts.problems, &got.scripts.tests);
            screen.update(cx, |_, cx| {
                if let Some(problem) = problems.get(index) {
                    return problem_row(index, problem, &own, cx);
                }
                let at = index - problems.len();
                match tests.get(at) {
                    Some(test) => test_row(index, at, test, &own, cx),
                    None => div().into_any_element(),
                }
            })
        };
        self.rows.draw(frame, row, window, cx)
    }
}
