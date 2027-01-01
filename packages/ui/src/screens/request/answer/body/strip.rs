use gpui_kit::prelude::*;
use gpui_kit::{App, Context, Entity, SharedString, Window, div, px};
use pirap_application::ports::TestVerdict;
use pirap_components::{Press, words};
use pirap_domain::DocPath;
use pirap_icons::Icon;
use pirap_text::{Language, Msg, digits, language};
use pirap_themes::tokens;

use crate::screens::request::RequestScreen;
use crate::screens::request::answer::AnswerPart;
use crate::screens::request::answer::failure::Problem;
use crate::screens::request::outcome::Got;

#[derive(Clone)]
struct Told {
    is_bad: bool,
    is_whole: bool,
    said: SharedString,
}

#[derive(PartialEq)]
struct About {
    got: Got,
    own: Option<DocPath>,
    language: &'static Language,
}

#[derive(Default)]
struct Kept(Option<(About, Option<Told>)>);

#[derive(IntoElement)]
pub(super) struct Strip {
    got: Got,
    own: Option<DocPath>,
    screen: Entity<RequestScreen>,
}

fn told(got: &Got, own: Option<&DocPath>, cx: &App) -> Option<Told> {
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
    let mut failed = tests.iter().filter_map(|test| match &test.result.verdict {
        TestVerdict::Failed { reason, .. } => Some((&test.result.name, reason)),
        TestVerdict::Passed | TestVerdict::Skipped => None,
    });
    let (is_bad, first, others) = match failed.next() {
        Some((name, reason)) => (true, format!("{name}: {reason}"), failed.count()),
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

impl Kept {
    fn about(&mut self, about: About, cx: &App) -> Option<Told> {
        if let Some((before, told)) = &self.0
            && *before == about
        {
            return told.clone();
        }
        let told = told(&about.got, about.own.as_ref(), cx);
        self.0 = Some((about, told.clone()));
        told
    }
}

pub(super) fn strip(
    got: &Got,
    own: Option<&DocPath>,
    cx: &mut Context<RequestScreen>,
) -> Option<Strip> {
    let scripts = &got.scripts;
    let has_results = !(scripts.problems.is_empty() && scripts.tests.is_empty());
    has_results.then(|| Strip {
        got: got.clone(),
        own: own.cloned(),
        screen: cx.entity(),
    })
}

impl RenderOnce for Strip {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let Self { got, own, screen } = self;
        let about = About {
            got,
            own,
            language: language(cx),
        };
        let kept = window.use_keyed_state("answer-strip-kept", cx, |_, _| Kept::default());
        let told = kept.update(cx, |kept, cx| kept.about(about, cx));
        div()
            .flex_none()
            .children(told.map(|told| line(told, screen, cx)))
    }
}

fn line(told: Told, screen: Entity<RequestScreen>, cx: &App) -> impl IntoElement + use<> {
    let Told {
        is_bad,
        is_whole,
        said,
    } = told;
    let tokens = tokens(cx);
    let (icon, ink) = if is_bad {
        (Icon::Warning, tokens.red)
    } else {
        (Icon::Check, tokens.green)
    };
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
    div().border_t_1().border_color(tokens.line).child(line)
}
