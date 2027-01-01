use std::rc::Rc;

use gpui_kit::base::TestSupportExt as _;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, FocusHandle, Role, Task, Window, div, px};
use pirap_application::DrawnByScript;
use pirap_application::ports::{
    PageHost, PageScript, ScriptMoment, ScriptPlace, TemplateFault, Visual, VisualProblem,
};
use pirap_components::{Button, Named as _, Notice, code, focus_ring, rich, words};
use pirap_domain::DocPath;
use pirap_icons::Icon;
use pirap_text::{Msg, digits, size};
use pirap_themes::tokens;

use super::{AnswerPart, AnswerParts, centred, title};
use crate::desk::pages::{OpenedPage, PageEvent, PageToOpen, PageViews, WhyNoPage};
use crate::screens::request::RequestScreen;
use crate::screens::request::model::{DrawnPage, Page, RequestCommand};
use crate::screens::request::outcome::{Got, Reply};
use crate::screens::request::page_question::name_of;

const WIDEST: f32 = 420.;
const MOST_NAMED: usize = 3;
const MOST_KEPT: usize = 1000;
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
        opened: Rc<PageToOpen>,
        blocked: Vec<PageHost>,
        _hearing: Task<()>,
    },
    Closed {
        why: WhyNoPage,
        opened: Rc<PageToOpen>,
    },
}

#[derive(Clone, Copy)]
enum BarTone {
    Quiet,
    Warning,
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

fn bar(said: Option<Msg>, button: Option<Button>, tone: BarTone, cx: &App) -> AnyElement {
    let tokens = tokens(cx);
    let (icon, icon_ink, ink, ground) = match tone {
        BarTone::Quiet => (Icon::Lock, tokens.muted, tokens.muted, None),
        BarTone::Warning => (
            Icon::Warning,
            tokens.amber,
            tokens.ink,
            Some(tokens.amber_bg),
        ),
    };
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(8.))
        .min_h(px(40.))
        .px(px(16.))
        .py(px(5.))
        .border_b_1()
        .border_color(tokens.line)
        .text_color(ink)
        .when_some(ground, |bar, ground| bar.bg(ground))
        .child(icon.sized(16.).flex_none().text_color(icon_ink))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .children(said.map(|said| rich(&said, cx))),
        )
        .children(button.map(|button| div().flex_none().child(button)))
        .into_any_element()
}

fn named<'a>(
    hosts: impl IntoIterator<Item = &'a PageHost>,
    all: fn(String) -> Msg,
    some: fn(String, String) -> Msg,
) -> Option<Msg> {
    let names: Vec<&str> = hosts.into_iter().map(name_of).collect();
    let shown = names.len().min(MOST_NAMED);
    let hosts = names[..shown].join(", ");
    match names.len() - shown {
        _ if names.is_empty() => None,
        0 => Some(all(hosts)),
        more => Some(some(hosts, digits(more as u64))),
    }
}

fn not_connected<'a>(hosts: impl IntoIterator<Item = &'a PageHost>) -> Option<Msg> {
    named(
        hosts,
        |hosts| Msg::RequestPageBlocked { hosts },
        |hosts, count| Msg::RequestPageBlockedMore { hosts, count },
    )
}

fn only_connected<'a>(hosts: impl IntoIterator<Item = &'a PageHost>) -> Option<Msg> {
    named(
        hosts,
        |hosts| Msg::RequestPageAllowed { hosts },
        |hosts, count| Msg::RequestPageAllowedMore { hosts, count },
    )
}

fn bars(page: &Page, blocked: &[PageHost], cx: &mut Context<RequestScreen>) -> Vec<AnyElement> {
    let Some(DrawnPage { access, .. }) = &page.drawn else {
        return vec![bar(None, None, BarTone::Quiet, cx)];
    };
    if !access.waiting.is_empty() {
        return vec![bar(Some(Msg::RequestPageWaits), None, BarTone::Quiet, cx)];
    }
    let path = &page.item.path;
    let (mut bars, mut buttons) = (Vec::new(), 0_usize);
    let mut change = |label: Msg, command: RequestCommand, cx: &mut Context<RequestScreen>| {
        let button = Button::new(("page-hosts", buttons), label.text(cx));
        buttons += 1;
        button.on_click(cx.listener(move |screen, _, _, cx| screen.send(command.clone(), cx)))
    };
    if let Some(said) = only_connected(&access.allowed) {
        let command = RequestCommand::StopPageHosts(path.clone());
        let stop = change(Msg::RequestPageStopAllowing, command, cx);
        bars.push(bar(Some(said), Some(stop), BarTone::Quiet, cx));
    }
    if let Some(said) = not_connected(&access.denied) {
        let command = RequestCommand::ChoosePageHostsAgain(path.clone());
        let again = change(Msg::RequestPageChooseAgain, command, cx);
        bars.push(bar(Some(said), Some(again), BarTone::Warning, cx));
    }
    let is_answered =
        |host: &&PageHost| access.allowed.contains(host) || access.denied.contains(host);
    let others = blocked.iter().filter(|host| !is_answered(host));
    if let Some(said) = not_connected(others) {
        bars.push(bar(Some(said), None, BarTone::Warning, cx));
    }
    if bars.is_empty() {
        let offline = Msg::RequestPageIsOffline;
        bars.push(bar(Some(offline), None, BarTone::Quiet, cx));
    }
    bars
}

fn last_stop(page: &FocusHandle) -> AnyElement {
    let stop = page.clone().tab_stop(true);
    div().absolute().track_focus(&stop).into_any_element()
}

impl PageOnScreen {
    fn is_of(&self, drawn: &Rc<PageToOpen>) -> bool {
        match self {
            Self::NotOpened => false,
            Self::Open { opened, .. } | Self::Closed { opened, .. } => Rc::ptr_eq(opened, drawn),
        }
    }

    fn draw(
        &self,
        page: &Page,
        window: &mut Window,
        cx: &mut Context<RequestScreen>,
    ) -> AnyElement {
        let (shown, blocked) = match self {
            Self::Closed { why, .. } => return closed(*why, cx),
            Self::NotOpened => (None, &[][..]),
            Self::Open {
                draw,
                stop,
                blocked,
                ..
            } => {
                let shown = div()
                    .id("script-page")
                    .test_support()
                    .role(Role::Document)
                    .named(Msg::RequestPageOfAScript.text(cx))
                    .track_focus(&stop.clone().tab_stop(false))
                    .relative()
                    .size_full()
                    .child(draw())
                    .child(last_stop(stop))
                    .children(focus_ring(stop, 0., -2., window, cx));
                (Some(shown), &blocked[..])
            }
        };
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .children(bars(page, blocked, cx))
            .child(div().flex_1().min_h_0().overflow_hidden().children(shown))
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
        }) => shown.draw(page, window, cx),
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

    pub(super) fn turn_to_the_page(&self, before: AnswerPart, cx: &mut Context<Self>) {
        let Some(page) = &self.model.page else {
            return;
        };
        let has_a_page = matches!(&page.reply, Reply::Answered(got) if has_a_page(got));
        let now = self.part(page);
        if !has_a_page || now == before {
            return;
        }
        let path = page.item.path.clone();
        if now == AnswerPart::Visualize {
            self.send(RequestCommand::LookAtThePage(path), cx);
        } else if before == AnswerPart::Visualize {
            self.send(RequestCommand::LookAwayFromThePage(path), cx);
        }
    }

    pub(in crate::screens::request) fn leave_the_pages_of(
        &mut self,
        script: &PageScript,
        but: &DocPath,
    ) {
        for (path, parts) in &mut self.answer_parts {
            let drawn = parts.got.scripts.visual.as_ref();
            if path != but && drawn.is_some_and(|drawn| drawn.script() == *script) {
                parts.visualize = PageOnScreen::NotOpened;
            }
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
        let shown = &mut self.parts_of(&path, &got).visualize;
        let Some(drawn) = drawn else {
            *shown = PageOnScreen::NotOpened;
            self.send(RequestCommand::LookAtThePage(path), cx);
            return;
        };
        let Some(drawn) = drawn.to_open else {
            *shown = PageOnScreen::NotOpened;
            return;
        };
        if shown.is_of(&drawn) {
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
        drawn: &Rc<PageToOpen>,
        got: &Got,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> PageOnScreen {
        let OpenedPage {
            draw,
            focus,
            mut events,
        } = match pages.open(PageToOpen::clone(drawn), window, cx) {
            Ok(page) => page,
            Err(why) => {
                let opened = drawn.clone();
                return PageOnScreen::Closed { why, opened };
            }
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
            stop: focus,
            opened: drawn.clone(),
            blocked: Vec::new(),
            _hearing: hearing,
        }
    }

    fn hear_a_page(&mut self, got: &Got, event: PageEvent, cx: &mut Context<Self>) {
        let parts = self.answer_parts.values_mut();
        let Some(parts) = parts.into_iter().find(|parts| parts.got == *got) else {
            return;
        };
        let PageOnScreen::Open {
            opened, blocked, ..
        } = &mut parts.visualize
        else {
            return;
        };
        match event {
            PageEvent::Blocked(host) => {
                if blocked.len() == MOST_KEPT || blocked.contains(&host) {
                    return;
                }
                blocked.push(host);
            }
            PageEvent::Closed(why) => {
                let opened = opened.clone();
                parts.visualize = PageOnScreen::Closed { why, opened };
            }
        }
        cx.notify();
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
