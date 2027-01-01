mod snippets;

use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, Window, div, px};
use pirap_application::ports::{ScriptMoment, ScriptPlace, Visual};
use pirap_application::{DrawnByScript, SendProblem, WhyStopped};
use pirap_components::{Dropdown, Mark, PopupSide, Switch, SwitchChoice, words};
use pirap_domain::Snippet;
use pirap_text::Msg;
use pirap_themes::tokens;

use super::settings::toggle;
use super::{Shown, Tab, dot_when};
use crate::screens::request::RequestScreen;
use crate::screens::request::group::{GroupKind, hint};
use crate::screens::request::inputs::{CodeBox, Completes};
use crate::screens::request::model::{Page, RequestChange};
use crate::screens::request::outcome::Reply;

pub(super) struct Script {
    before: CodeBox,
    after: CodeBox,
    stage: ScriptMoment,
    fault: Option<(ScriptMoment, u32)>,
}

fn line_of_a_template(drawn: &DrawnByScript) -> Option<(&ScriptPlace, Option<u32>)> {
    match &drawn.visual {
        Visual::Problem(problem) => Some((&drawn.place, problem.line)),
        Visual::Page(_) | Visual::Cleared => None,
    }
}

fn fault_of(page: &Page) -> Option<(ScriptMoment, u32)> {
    let own = &page.item.path;
    let (place, line) = match &page.reply {
        Reply::Failed(SendProblem::ScriptStopped(stopped)) => match &stopped.why {
            WhyStopped::Failed(error) => (&stopped.place, error.line),
            WhyStopped::SkippedTheRequest => return None,
        },
        Reply::Answered(got) => {
            let problems = got.scripts.problems.iter();
            let problems = problems.map(|one| (&one.place, one.error.line));
            let template = got.scripts.visual.as_ref().and_then(line_of_a_template);
            let mut wrong = problems.chain(template);
            wrong.find(|(place, line)| place.document == *own && line.is_some())?
        }
        _ => return None,
    };
    line.filter(|_| place.document == *own)
        .map(|line| (place.moment, line))
}

impl Tab for Script {
    fn mark(page: &Page) -> Mark {
        dot_when(!page.request.scripts.is_empty())
    }

    fn new(page: &Page, window: &mut Window, cx: &mut Context<RequestScreen>) -> Self {
        let stage = match fault_of(page) {
            Some((moment, _)) => moment,
            None if page.request.scripts.before_request.is_empty() => ScriptMoment::AfterAnswer,
            None => ScriptMoment::BeforeRequest,
        };
        let mut tab = Self {
            before: CodeBox::of_a_script(
                "script-before",
                |request| &request.scripts.before_request,
                |script, _| RequestChange::BeforeRequest(script),
                page,
                window,
                cx,
            )
            .completing(Completes::Script(ScriptMoment::BeforeRequest), page, cx),
            after: CodeBox::of_a_script(
                "script-after",
                |request| &request.scripts.after_response,
                |script, _| RequestChange::AfterResponse(script),
                page,
                window,
                cx,
            )
            .completing(Completes::Script(ScriptMoment::AfterAnswer), page, cx),
            stage,
            fault: None,
        };
        tab.mark_fault(page, cx);
        tab
    }

    fn follow(&mut self, page: &Page, window: &mut Window, cx: &mut Context<RequestScreen>) {
        self.before.follow(page, window, cx);
        self.after.follow(page, window, cx);
        self.mark_fault(page, cx);
    }

    fn draw(
        &mut self,
        shown: Shown<'_>,
        _: &mut Window,
        cx: &mut Context<RequestScreen>,
    ) -> AnyElement {
        let page = shown.page;
        let editor = match self.stage {
            ScriptMoment::BeforeRequest => {
                self.before.editor(Msg::ScriptBefore.text(cx), shown.names)
            }
            ScriptMoment::AfterAnswer => self.after.editor(Msg::ScriptAfter.text(cx), shown.names),
        };
        let order = match GroupKind::of(&page.item.path) {
            Some(GroupKind::Collection) => hint(&Msg::GroupScriptOfACollection, cx),
            Some(GroupKind::Folder) => hint(&Msg::GroupScriptOfAFolder, cx),
            None => self.order(page, cx).into_any_element(),
        };
        div()
            .size_full()
            .flex()
            .flex_col()
            .min_h_0()
            .child(self.bar(cx))
            .child(order)
            .child(div().flex_1().min_h_0().child(editor))
            .into_any_element()
    }
}

impl Script {
    fn editor_of(&self, moment: ScriptMoment) -> &CodeBox {
        match moment {
            ScriptMoment::BeforeRequest => &self.before,
            ScriptMoment::AfterAnswer => &self.after,
        }
    }

    fn mark_fault(&mut self, page: &Page, cx: &mut App) {
        let fault = fault_of(page);
        if fault == self.fault {
            return;
        }
        self.fault = fault;
        for moment in [ScriptMoment::BeforeRequest, ScriptMoment::AfterAnswer] {
            let line = fault
                .filter(|(at, _)| *at == moment)
                .map(|(_, line)| line as usize);
            let code = self.editor_of(moment).code();
            code.update(cx, |code, cx| code.mark_line(line, cx));
        }
    }

    pub(super) fn jump(
        &mut self,
        moment: ScriptMoment,
        line: u32,
        window: &mut Window,
        cx: &mut App,
    ) {
        self.stage = moment;
        let code = self.editor_of(moment).code();
        code.update(cx, |code, cx| code.jump_to(line as usize, window, cx));
    }

    pub(super) fn point_at(&mut self, moment: ScriptMoment, line: u32, cx: &mut App) {
        let code = self.editor_of(moment).code();
        code.update(cx, |code, cx| code.mark_line(Some(line as usize), cx));
    }

    pub(super) fn forget_the_mark(&mut self, cx: &mut App) {
        for moment in [ScriptMoment::BeforeRequest, ScriptMoment::AfterAnswer] {
            let code = self.editor_of(moment).code();
            code.update(cx, |code, cx| code.mark_line(None, cx));
        }
        self.fault = None;
    }

    pub(super) fn add(
        &mut self,
        moment: ScriptMoment,
        lines: &str,
        window: &mut Window,
        cx: &mut App,
    ) {
        let code = self.editor_of(moment).code().clone();
        let first = code.read(cx).text(cx).lines().count() + 1;
        code.update(cx, |code, cx| code.append_lines(lines, window, cx));
        self.jump(moment, u32::try_from(first).unwrap_or(u32::MAX), window, cx);
    }

    fn insert(&self, snippet: Snippet, window: &mut Window, cx: &mut App) {
        let code = self.editor_of(self.stage).code();
        code.update(cx, |code, cx| {
            code.append_lines(snippet.code(), window, cx);
        });
    }

    fn bar(&self, cx: &mut Context<RequestScreen>) -> impl IntoElement + use<> {
        let screen = cx.entity();
        let stages = [
            (ScriptMoment::BeforeRequest, Msg::ScriptBefore),
            (ScriptMoment::AfterAnswer, Msg::ScriptAfter),
        ];
        let stages = stages.map(|(value, name)| SwitchChoice {
            value,
            name: name.text(cx),
        });
        let stages = Switch::new(
            "script-stage",
            Msg::ScriptStage.text(cx),
            stages.to_vec(),
            self.stage,
            move |stage: &ScriptMoment, window, cx| {
                let stage = *stage;
                screen.update(cx, |screen, cx| {
                    screen.in_script_tab(window, cx, |tab, _, _| tab.stage = stage);
                });
            },
        );
        let screen = cx.entity();
        let snippets = Dropdown::new(
            "script-snippet",
            Msg::ScriptSnippet.text(cx),
            snippets::choices(cx),
            Some(&None),
            move |picked: &Option<Snippet>, window, cx| {
                let Some(snippet) = *picked else {
                    return;
                };
                screen.update(cx, |screen, cx| {
                    screen.in_script_tab(window, cx, |tab, window, cx| {
                        tab.insert(snippet, window, cx);
                    });
                });
            },
        )
        .compact()
        .side(PopupSide::Right);
        div()
            .flex_none()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(8.))
            .px(px(16.))
            .py(px(8.))
            .child(div().flex().w(px(240.)).child(stages))
            .child(div().w(px(200.)).child(snippets))
    }

    fn order(&self, page: &Page, cx: &mut Context<RequestScreen>) -> impl IntoElement + use<> {
        let tokens = tokens(cx);
        let runs = page.request.settings.run_scripts;
        let above = match self.stage {
            ScriptMoment::BeforeRequest => &page.around.scripts_above.before_request,
            ScriptMoment::AfterAnswer => &page.around.scripts_above.after_response,
        };
        let order = if !runs {
            Msg::ScriptOff
        } else if above.is_empty() {
            Msg::ScriptOrderOwn
        } else {
            Msg::ScriptOrder {
                names: above.join(", "),
            }
        };
        let ink = if runs { tokens.muted } else { tokens.amber };
        let switch = toggle(
            "script-run",
            Msg::ScriptRun,
            runs,
            |settings, on| settings.run_scripts = on,
            cx,
        );
        div()
            .flex_none()
            .flex()
            .items_center()
            .gap(px(8.))
            .px(px(16.))
            .pb(px(8.))
            .text_size(px(12.))
            .child(
                words(order.text(cx))
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_color(ink),
            )
            .child(
                words(Msg::ScriptRun.text(cx))
                    .flex_none()
                    .text_color(tokens.muted),
            )
            .child(switch)
    }
}
