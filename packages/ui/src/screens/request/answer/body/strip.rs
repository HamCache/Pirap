use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, Context, SharedString, div, px};
use pirap_application::ports::TestVerdict;
use pirap_components::{Press, words};
use pirap_domain::DocPath;
use pirap_icons::Icon;
use pirap_text::{Msg, digits};
use pirap_themes::tokens;

use crate::screens::request::RequestScreen;
use crate::screens::request::answer::AnswerPart;
use crate::screens::request::answer::failure::Problem;
use crate::screens::request::outcome::Got;

struct Told {
    is_bad: bool,
    is_whole: bool,
    said: SharedString,
}

fn told(got: &Got, own: Option<&DocPath>, cx: &Context<RequestScreen>) -> Option<Told> {
    if let Some(problem) = got.scripts.problems.first() {
        let Problem { title, refusal } = Problem::of(problem, own);
        let is_whole = refusal.is_some();
        let why = refusal.map_or_else(
            || problem.error.fault.to_string(),
            |refusal| refusal.text(cx).to_string(),
        );
        let said = format!("{} {why}", title.text(cx));
        return Some(Told {
            is_bad: true,
            is_whole,
            said: said.into(),
        });
    }
    let tests = &got.scripts.tests;
    let failed = tests.iter().filter_map(|test| match &test.result.verdict {
        TestVerdict::Failed { reason, .. } => Some((&test.result.name, reason)),
        TestVerdict::Passed | TestVerdict::Skipped => None,
    });
    let failed: Vec<_> = failed.collect();
    let (is_bad, first, others) = match failed.first() {
        Some((name, reason)) => (true, format!("{name}: {reason}"), failed.len() - 1),
        None => {
            let mut passed = tests
                .iter()
                .filter(|test| test.result.verdict == TestVerdict::Passed);
            let name = passed.next()?.result.name.clone();
            (false, name, passed.count())
        }
    };
    let said = match others {
        0 => first,
        others => {
            let count = Msg::AnswerMoreTests {
                count: digits(others),
            };
            format!("{first} {}", count.text(cx))
        }
    };
    Some(Told {
        is_bad,
        is_whole: false,
        said: said.into(),
    })
}

pub(super) fn strip(
    got: &Got,
    own: Option<&DocPath>,
    cx: &mut Context<RequestScreen>,
) -> Option<AnyElement> {
    let Told {
        is_bad,
        is_whole,
        said,
    } = told(got, own, cx)?;
    let tokens = tokens(cx);
    let (icon, ink) = if is_bad {
        (Icon::Warning, tokens.red)
    } else {
        (Icon::Check, tokens.green)
    };
    let screen = cx.entity();
    let line = Press::new("answer-strip", said.clone())
        .ring_inside()
        .radius(0.)
        .w_full()
        .justify_start()
        .gap(px(8.))
        .px(px(16.))
        .py(px(10.))
        .when(is_bad, |line| line.bg(tokens.red_bg))
        .on_click(move |_, _, cx| {
            screen.update(cx, |screen, cx| screen.show_part(AnswerPart::Tests, cx));
        })
        .child(icon.sized(16.).text_color(ink))
        .child(
            words(said)
                .flex_1()
                .min_w_0()
                .when(!is_whole, |words| words.truncate()),
        );
    Some(
        div()
            .flex_none()
            .border_t_1()
            .border_color(tokens.line)
            .child(line)
            .into_any_element(),
    )
}
