use std::rc::Rc;

use gpui_kit::base::TestSupportExt as _;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, FocusHandle, Role, Task, Window, div, px};
use pirap_application::DrawnByScript;
use pirap_application::ports::{ScriptMoment, ScriptPlace, TemplateFault, Visual, VisualProblem};
use pirap_components::{Button, Named as _, Notice, code, focus_ring, rich, words};
use pirap_domain::DocPath;
use pirap_icons::Icon;
use pirap_text::{Msg, digits, size};
use pirap_themes::tokens;

use super::{AnswerPart, AnswerParts, centred, title};
use crate::desk::pages::{OpenedPage, PageEvent, PageToOpen, PageViews, WhyNoPage};
use crate::screens::request::RequestScreen;
use crate::screens::request::model::{Page, RequestCommand};
use crate::screens::request::outcome::{Got, Reply};

const WIDEST: f32 = 420.;
const LINES_BEFORE: u32 = 1;
const LINES_AFTER: u32 = 2;

const EXAMPLE: &str = r"pm.visualizer.set(`
<table>
  <tr><th>Name</th><th>Value</th></tr>
  {{#each rows}}
  <tr><td>{{name}}</td><td>{{value}}</td></tr>
  {{/each}}
</table>`, {
  rows: Object.entries(pm.response.json()).map(([name, value]) => ({
    name,
    value: JSON.stringify(value),
  })),
});";

#[derive(Default)]
pub(super) enum PageOnScreen {
    #[default]
    NotOpened,
    Open {
        draw: Box<dyn Fn() -> AnyElement>,
        stop: FocusHandle,
        is_offline: bool,
        _hearing: Task<()>,
    },
    Closed(WhyNoPage),
}

#[derive(Debug, PartialEq, Eq)]
struct TemplateLine<'a> {
    number: u32,
    text: &'a str,
    is_wrong: bool,
}

fn lines_around<'a>(
    script: &'a str,
    wrong_in_script: u32,
    wrong_in_template: u32,
    opened: Option<&str>,
) -> Vec<TemplateLine<'a>> {
    let Some(above) = wrong_in_script.checked_sub(wrong_in_template) else {
        return Vec::new();
    };
    let first = wrong_in_template.saturating_sub(LINES_BEFORE).max(1);
    let mut lines = Vec::new();
    for number in first..=wrong_in_template + LINES_AFTER {
        let Some(line) = script.lines().nth((above + number - 1) as usize) else {
            break;
        };
        let text = match line.split_once('`') {
            Some((_, text)) if number == 1 => text,
            _ => line,
        };
        let (text, is_last) = match text.split_once('`') {
            Some((text, _)) => (text, true),
            None => (text, false),
        };
        lines.push(TemplateLine {
            number,
            text,
            is_wrong: number == wrong_in_template,
        });
        if is_last {
            break;
        }
    }
    let wrong = lines.iter().find(|line| line.is_wrong);
    let is_still_there = wrong.is_some_and(|line| line.text.contains(opened.unwrap_or_default()));
    if is_still_there { lines } else { Vec::new() }
}

fn line_in_the_template(fault: &TemplateFault) -> Option<u32> {
    match fault {
        TemplateFault::Unclosed { template_line, .. } => Some(*template_line),
        TemplateFault::Wrong { template_line, .. } => *template_line,
        TemplateFault::TooLarge { .. } => None,
    }
}

fn excerpt(
    page: &Page,
    place: &ScriptPlace,
    problem: &VisualProblem,
    cx: &App,
) -> Option<AnyElement> {
    let scripts = &page.request.scripts;
    let script = match place.moment {
        ScriptMoment::BeforeRequest => &scripts.before_request,
        ScriptMoment::AfterAnswer => &scripts.after_response,
    };
    let opened = match &problem.fault {
        TemplateFault::Unclosed { opened, .. } => Some(opened.as_str()),
        TemplateFault::Wrong { .. } | TemplateFault::TooLarge { .. } => None,
    };
    let wrong = line_in_the_template(&problem.fault)?;
    let lines = lines_around(script, problem.line?, wrong, opened);
    if lines.is_empty() {
        return None;
    }
    let tokens = tokens(cx);
    let rows = lines.into_iter().map(|line| {
        div()
            .flex()
            .gap(px(12.))
            .pl(px(9.))
            .pr(px(12.))
            .border_l_3()
            .when(line.is_wrong, |row| {
                row.bg(tokens.amber_bg).border_color(tokens.amber)
            })
            .child(
                code(digits(line.number))
                    .flex_none()
                    .w(px(24.))
                    .text_right()
                    .text_color(tokens.muted),
            )
            .child(
                code(line.text.to_owned())
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .when(line.is_wrong, |text| text.text_color(tokens.accent)),
            )
    });
    let label = Msg::RequestTemplate.text(cx);
    let block = div()
        .id("template-lines")
        .test_support()
        .role(Role::Group)
        .named(label)
        .w_full()
        .max_w(px(WIDEST))
        .py(px(8.))
        .rounded(px(8.))
        .border_1()
        .border_color(tokens.line)
        .overflow_hidden()
        .bg(tokens.sunk)
        .text_left()
        .text_size(px(12.5))
        .line_height(px(20.))
        .text_color(tokens.ink)
        .children(rows);
    Some(block.into_any_element())
}

fn title_of(fault: &TemplateFault) -> Msg {
    match fault {
        TemplateFault::TooLarge { .. } => Msg::RequestPageTooLarge,
        TemplateFault::Unclosed { .. } | TemplateFault::Wrong { .. } => {
            match line_in_the_template(fault) {
                Some(line) => Msg::RequestTemplateWrongAt { line: digits(line) },
                None => Msg::RequestTemplateWrong,
            }
        }
    }
}

fn about(fault: &TemplateFault, cx: &App) -> AnyElement {
    let said = match fault {
        TemplateFault::Unclosed {
            opened,
            missing,
            after_line,
            ..
        } => Msg::RequestTemplateUnclosed {
            opened: opened.clone(),
            missing: missing.clone(),
            line: digits(*after_line),
        },
        TemplateFault::Wrong { message, .. } => {
            return code(message.clone()).max_w(px(WIDEST)).into_any_element();
        }
        TemplateFault::TooLarge { most_bytes } => Msg::RequestPageTooLargeAbout {
            size: size(*most_bytes as u64),
        },
    };
    rich(&said, cx).max_w(px(WIDEST)).into_any_element()
}

fn warned(name: Msg, cx: &App) -> AnyElement {
    let name = name.text(cx);
    div()
        .id("no-page-title")
        .test_support()
        .role(Role::Alert)
        .named(name.clone())
        .child(title(name, cx))
        .into_any_element()
}

fn scrolled(content: impl IntoElement) -> AnyElement {
    div()
        .id("answer-visualize")
        .flex_1()
        .min_h_0()
        .flex()
        .flex_col()
        .overflow_y_scroll()
        .child(div().my_auto().flex_none().child(content))
        .into_any_element()
}

fn wrong_template(
    page: &Page,
    place: &ScriptPlace,
    problem: &VisualProblem,
    cx: &mut Context<RequestScreen>,
) -> AnyElement {
    let is_own = place.document == page.item.path;
    let moment = place.moment;
    let elsewhere = (!is_own).then(|| Msg::RequestTemplateOf {
        title: place.title.clone(),
    });
    let lines = is_own.then(|| excerpt(page, place, problem, cx)).flatten();
    let jump = problem.line.filter(|_| is_own).map(|line| {
        Button::new("template-line", Msg::RequestTemplateGoToLine.text(cx)).on_click(cx.listener(
            move |screen, _, window, cx| screen.show_script_line(moment, line, window, cx),
        ))
    });
    let content = centred(cx)
        .child(Icon::Warning.sized(28.).text_color(tokens(cx).red))
        .child(warned(title_of(&problem.fault), cx))
        .child(about(&problem.fault, cx))
        .children(elsewhere.map(|said| words(said.text(cx)).max_w(px(WIDEST))))
        .children(lines)
        .children(jump);
    scrolled(content)
}

fn no_page(cx: &mut Context<RequestScreen>) -> AnyElement {
    let insert = Button::new("insert-example", Msg::RequestInsertExample.text(cx)).on_click(
        cx.listener(|screen, _, window, cx| {
            screen.add_to_script(ScriptMoment::AfterAnswer, EXAMPLE, window, cx);
        }),
    );
    scrolled(Notice::new(Msg::RequestNoPage.text(cx), Msg::RequestNoPageAbout).action(insert))
}

fn closed(why: WhyNoPage, cx: &mut Context<RequestScreen>) -> AnyElement {
    let about = match why {
        WhyNoPage::CannotBeLocked => Msg::RequestPageCannotBeLocked,
        WhyNoPage::NoPlace => Msg::RequestPageHasNoPlace,
    };
    let again = Button::new("open-page-again", Msg::RequestPageOpenAgain.text(cx)).on_click(
        cx.listener(|screen, _, window, cx| {
            if let Some(shown) = screen.page_on_screen() {
                *shown = PageOnScreen::NotOpened;
            }
            screen.see_to_the_page(window, cx);
        }),
    );
    let content = centred(cx)
        .child(Icon::Warning.sized(28.).text_color(tokens(cx).amber))
        .child(warned(Msg::RequestPageClosed, cx))
        .child(words(about.text(cx)).max_w(px(WIDEST)))
        .child(again);
    scrolled(content)
}

fn lock_bar(cx: &App) -> AnyElement {
    let tokens = tokens(cx);
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(8.))
        .px(px(16.))
        .py(px(8.))
        .border_b_1()
        .border_color(tokens.line)
        .text_color(tokens.muted)
        .child(Icon::Lock.sized(16.).text_color(tokens.muted))
        .child(words(Msg::RequestPageIsOffline.text(cx)).flex_1().min_w_0())
        .into_any_element()
}

impl PageOnScreen {
    fn is_offline(&self) -> bool {
        match self {
            Self::Open { is_offline, .. } => *is_offline,
            Self::NotOpened | Self::Closed(_) => true,
        }
    }

    fn draw(&self, window: &mut Window, cx: &mut Context<RequestScreen>) -> AnyElement {
        let page = match self {
            Self::Closed(why) => return closed(*why, cx),
            Self::NotOpened => None,
            Self::Open { draw, stop, .. } => Some(
                div()
                    .id("script-page")
                    .test_support()
                    .role(Role::Document)
                    .named(Msg::RequestPageOfAScript.text(cx))
                    .track_focus(stop)
                    .relative()
                    .size_full()
                    .child(draw())
                    .children(focus_ring(stop, 0., -2., window, cx)),
            ),
        };
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .children(self.is_offline().then(|| lock_bar(cx)))
            .child(div().flex_1().min_h_0().overflow_hidden().children(page))
            .into_any_element()
    }
}

pub(super) fn draw(
    shown: &PageOnScreen,
    got: &Got,
    page: &Page,
    window: &mut Window,
    cx: &mut Context<RequestScreen>,
) -> AnyElement {
    match &got.scripts.visual {
        Some(DrawnByScript {
            visual: Visual::Page(_),
            ..
        }) => shown.draw(window, cx),
        Some(DrawnByScript {
            place,
            visual: Visual::Problem(problem),
        }) => wrong_template(page, place, problem, cx),
        Some(DrawnByScript {
            visual: Visual::Cleared,
            ..
        })
        | None => no_page(cx),
    }
}

fn has_a_page(got: &Got) -> bool {
    let drawn = got.scripts.visual.as_ref();
    drawn.is_some_and(|drawn| matches!(drawn.visual, Visual::Page(_)))
}

impl RequestScreen {
    pub(crate) fn show_pages_with(&mut self, pages: Rc<dyn PageViews>) {
        self.pages = Some(pages);
    }

    fn page_on_screen(&mut self) -> Option<&mut PageOnScreen> {
        let path = &self.model.page.as_ref()?.item.path;
        Some(&mut self.answer_parts.get_mut(path)?.visualize)
    }

    pub(in crate::screens::request) fn ask_for_the_page(&self, cx: &mut Context<Self>) {
        let Some(page) = &self.model.page else {
            return;
        };
        let is_wanted = match &page.reply {
            Reply::Answered(got) => has_a_page(got) && self.part(page) == AnswerPart::Visualize,
            _ => false,
        };
        let parts = self.answer_parts.get(&page.item.path);
        let is_settled =
            parts.is_some_and(|parts| !matches!(parts.visualize, PageOnScreen::NotOpened));
        if is_wanted && !is_settled {
            self.send(RequestCommand::LookAtThePage(page.item.path.clone()), cx);
        }
    }

    pub(in crate::screens::request) fn see_to_the_page(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(page) = &self.model.page else {
            return;
        };
        let path = page.item.path.clone();
        let Reply::Answered(got) = page.reply.clone() else {
            self.answer_parts.remove(&path);
            return;
        };
        let drawn = page.drawn.clone();
        if self.part(page) != AnswerPart::Visualize || !has_a_page(&got) {
            return;
        }
        let Some(drawn) = drawn else {
            self.parts_of(&path, &got);
            self.ask_for_the_page(cx);
            return;
        };
        if !matches!(
            self.parts_of(&path, &got).visualize,
            PageOnScreen::NotOpened
        ) {
            return;
        }
        let Some(pages) = self.pages.clone() else {
            return;
        };
        let opened = Self::opened(&*pages, &drawn, &got, window, cx);
        self.parts_of(&path, &got).visualize = opened;
        cx.notify();
    }

    fn opened(
        pages: &dyn PageViews,
        drawn: &PageToOpen,
        got: &Got,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> PageOnScreen {
        let OpenedPage {
            draw,
            focus,
            mut events,
        } = match pages.open(drawn.clone(), window, cx) {
            Ok(page) => page,
            Err(why) => return PageOnScreen::Closed(why),
        };
        let got = got.clone();
        let hearing = cx.spawn(async move |screen, cx| {
            while let Ok(event) = events.recv().await {
                let heard = screen.update(cx, |screen, cx| screen.hear_a_page(&got, event, cx));
                if heard.is_err() {
                    return;
                }
            }
        });
        PageOnScreen::Open {
            draw,
            stop: focus.tab_stop(true),
            is_offline: drawn.allowed.is_empty(),
            _hearing: hearing,
        }
    }

    fn hear_a_page(&mut self, got: &Got, event: PageEvent, cx: &mut Context<Self>) {
        let parts = self.answer_parts.values_mut();
        let Some(parts) = parts.into_iter().find(|parts| parts.got == *got) else {
            return;
        };
        match event {
            PageEvent::Blocked(_) => {}
            PageEvent::Closed(why) => {
                parts.visualize = PageOnScreen::Closed(why);
                cx.notify();
            }
        }
    }

    fn parts_of(&mut self, path: &DocPath, got: &Got) -> &mut AnswerParts {
        let parts = self.answer_parts.entry(path.clone());
        let parts = parts.or_insert_with(|| AnswerParts::of(got));
        if parts.got != *got {
            *parts = AnswerParts::of(got);
        }
        parts
    }
}

#[cfg(test)]
mod unit {
    use super::*;

    const SCRIPT: &str = "const order = 1;\nconst page = `\n<table>\n  <tr></tr>\n  {{#each items}}\n  <tr><td>{{sku}}</td></tr>\n</table>`;\n\npm.visualizer.set(page, order);";

    fn shown(script: &str, line: u32, template: u32, opened: Option<&str>) -> Vec<(u32, String)> {
        let lines = lines_around(script, line, template, opened);
        let lines = lines.into_iter();
        lines
            .map(|line| (line.number, line.text.to_owned()))
            .collect()
    }

    #[test]
    fn the_lines_around_a_wrong_one_end_where_the_template_ends() {
        let lines = shown(SCRIPT, 5, 4, Some("{{#each items}}"));
        let expected = [
            (3, "  <tr></tr>"),
            (4, "  {{#each items}}"),
            (5, "  <tr><td>{{sku}}</td></tr>"),
            (6, "</table>"),
        ];
        assert_eq!(lines, expected.map(|(at, text)| (at, text.to_owned())));
    }

    #[test]
    fn a_template_of_one_line_starts_after_its_quote() {
        let script = "pm.visualizer.set(`{{#if a}}`, {});";
        let lines = shown(script, 1, 1, Some("{{#if a}}"));
        assert_eq!(lines, [(1, "{{#if a}}".to_owned())]);
    }

    #[test]
    fn a_script_that_was_edited_since_shows_no_lines() {
        let edited = SCRIPT.replace("{{#each items}}", "{{total}}");
        assert!(shown(&edited, 5, 4, Some("{{#each items}}")).is_empty());
        assert!(shown("", 5, 4, None).is_empty());
        assert!(shown(SCRIPT, 1, 4, None).is_empty());
    }
}
