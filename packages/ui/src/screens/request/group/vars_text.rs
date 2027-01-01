use std::collections::HashMap;

use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Context, Entity, FontWeight, SharedString, Subscription, Window, div, px,
};
use pirap_application::session::{EditPlace, VariablesText};
use pirap_components::{
    Button, CodeEditor, CodeEvent, CodeLanguage, CodeProblem, CodeText, Press, Tone, banner, words,
};
use pirap_domain::variable_text::{TextProblem, WhyUnreadable, write};
use pirap_domain::{BranchKey, DocPath, NameError, SecretValue, WorkspaceRoot};
use pirap_text::Msg;
use pirap_themes::tokens;

use super::{GroupTab, about_the_tab};
use crate::screens::request::RequestScreen;
use crate::screens::request::model::{GroupPage, Page, RequestCommand};
use crate::shared::variables::{EditsVariables as _, Variables};

const LOWEST: f32 = 84.;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum WhyRefused {
    Line(TextProblem),
    ChangedMeanwhile,
    NotKept,
}

struct OpenText {
    path: DocPath,
    before: Option<VariablesText>,
    shown: SharedString,
    code: Entity<CodeText>,
    refused: Option<WhyRefused>,
    is_settled: bool,
    is_leaving: bool,
    is_gone: bool,
    _typing: Subscription,
}

#[derive(Default)]
pub(in crate::screens::request) struct OpenTexts {
    here: Vec<OpenText>,
    waiting: HashMap<WorkspaceRoot, Vec<OpenText>>,
}

fn text_of(group: &GroupPage) -> SharedString {
    match &group.as_text {
        Some(text) => text.as_str().to_owned().into(),
        None => write(&group.group.variables).into(),
    }
}

fn reason(why: WhyUnreadable) -> Msg {
    match why {
        WhyUnreadable::NoColon => Msg::GroupTextNoColon,
        WhyUnreadable::BrokenQuotes => Msg::GroupTextBrokenQuotes,
        WhyUnreadable::Name(NameError::Empty) => Msg::GroupTextNoName,
        WhyUnreadable::Name(
            NameError::TooLong { .. }
            | NameError::Character(_)
            | NameError::LeadingDot
            | NameError::OuterSpace
            | NameError::ReservedEnding(_),
        ) => Msg::GroupTextBadName,
        WhyUnreadable::RepeatedName => Msg::GroupTextRepeatedName,
        WhyUnreadable::NothingIsHidden => Msg::GroupTextNothingHidden,
    }
}

impl OpenText {
    fn is_changed(&self, cx: &App) -> bool {
        !self.is_settled && self.code.read(cx).text(cx) != self.shown
    }

    fn is_waiting(&self, cx: &App) -> bool {
        !self.is_gone && self.is_changed(cx)
    }

    fn was_written_on(&self, branch: &BranchKey) -> bool {
        let before = self.before.as_ref();
        before.is_some_and(|before| before.place().branch() == branch)
    }

    fn is_on_the_branch_of(&self, place: Option<&EditPlace>) -> bool {
        self.before.as_ref().map(|text| text.place().branch()) == place.map(EditPlace::branch)
    }

    fn is_at_home(&self, shown: Variables<'_>) -> bool {
        shown.document == Some(&self.path) && self.is_on_the_branch_of(shown.place)
    }

    fn refuse(&mut self, why: WhyRefused, cx: &mut App) {
        self.refused = Some(why);
        let problems = match why {
            WhyRefused::Line(problem) => {
                let message = reason(problem.reason).text(cx);
                vec![CodeProblem::at_line(problem.line, message)]
            }
            WhyRefused::ChangedMeanwhile | WhyRefused::NotKept => Vec::new(),
        };
        self.code
            .update(cx, |code, cx| code.set_problems(problems, cx));
    }

    fn show_the_latest(&mut self, group: &GroupPage, window: &mut Window, cx: &mut App) {
        self.before.clone_from(&group.as_text);
        self.shown = text_of(group);
        self.is_settled = false;
        self.refused = None;
        if self.code.read(cx).text(cx) != self.shown {
            let shown = self.shown.clone();
            self.code
                .update(cx, |code, cx| code.set_text(shown, window, cx));
        }
    }

    fn point_at_the_problem(&self, window: &mut Window, cx: &mut App) {
        self.code.update(cx, |code, cx| {
            if let Some(WhyRefused::Line(problem)) = self.refused {
                code.jump_to(problem.line, window, cx);
            }
            code.focus(window, cx);
        });
    }
}

impl RequestScreen {
    fn text_at_home(&self) -> Option<&OpenText> {
        let shown = self.variables();
        self.texts.here.iter().find(|text| text.is_at_home(shown))
    }

    fn text_at_home_mut(&mut self) -> Option<&mut OpenText> {
        let shown = self.model.variables();
        let mut here = self.texts.here.iter_mut();
        here.find(|text| text.is_at_home(shown))
    }

    fn close_the_text(&mut self) {
        let shown = self.model.variables();
        self.texts.here.retain(|text| !text.is_at_home(shown));
    }

    pub(in crate::screens::request) fn has_typed_variables(&self, cx: &App) -> bool {
        self.has_typed_text(cx) || self.text_at_home().is_some_and(|text| text.is_changed(cx))
    }

    pub(in crate::screens::request) fn has_unfinished_variables_of(
        &self,
        path: &DocPath,
        cx: &App,
    ) -> bool {
        let text = self.text_at_home().filter(|text| text.path == *path);
        self.has_unfinished_text_of(path) || text.is_some_and(|text| text.is_changed(cx))
    }

    pub(crate) fn typed_texts(&self, cx: &App) -> Vec<(VariablesText, SecretValue)> {
        let typed = self.texts.here.iter().filter(|text| text.is_waiting(cx));
        typed
            .filter_map(|text| {
                let value = text.code.read(cx).text(cx).to_string();
                Some((text.before.clone()?, SecretValue::new(value)))
            })
            .collect()
    }

    pub(crate) fn document_of_a_refused_text(&self, cx: &App) -> Option<&DocPath> {
        let waiting = self.texts.waiting.values().flatten();
        let mut texts = self.texts.here.iter().chain(waiting);
        let refused = texts.find(|text| text.is_waiting(cx))?;
        Some(&refused.path)
    }

    pub(crate) fn text_is_answered(
        &mut self,
        place: &EditPlace,
        answer: Result<Option<VariablesText>, WhyRefused>,
        cx: &mut Context<Self>,
    ) {
        let mut here = self.texts.here.iter_mut();
        let Some(index) = here
            .position(|text| text.path == *place.path() && text.is_on_the_branch_of(Some(place)))
        else {
            return;
        };
        match answer {
            Ok(Some(latest)) => {
                let text = &mut self.texts.here[index];
                text.before = Some(latest);
                text.is_settled = true;
                text.refused = None;
            }
            Ok(None) => {
                self.texts.here.remove(index);
            }
            Err(why) => self.texts.here[index].refuse(why, cx),
        }
        cx.notify();
    }

    pub(crate) fn set_aside_the_texts_of_the_gone(
        &mut self,
        branch: &BranchKey,
        is_there: impl Fn(&DocPath) -> bool,
    ) {
        let here = self.texts.here.iter_mut();
        for text in here.filter(|text| text.was_written_on(branch)) {
            text.is_gone = !is_there(&text.path);
        }
    }

    pub(crate) fn drop_the_texts_in(&mut self, branch: &BranchKey, deleted: &DocPath) {
        self.texts.here.retain(|text| {
            let is_inside = text.path == *deleted || deleted.holds(&text.path);
            !(is_inside && text.was_written_on(branch))
        });
    }

    pub(in crate::screens::request) fn give_up_the_text_of(&mut self, path: &DocPath) {
        if let Some(text) = self.text_at_home_mut().filter(|text| text.path == *path) {
            text.is_settled = true;
        }
    }

    pub(crate) fn leave_typed_variables(&mut self, cx: &mut Context<Self>) {
        self.leave_variables(cx);
        self.keep_the_typed_text(cx);
    }

    fn keep_the_typed_text(&self, cx: &mut Context<Self>) {
        if self.texts.here.iter().any(|text| text.is_waiting(cx)) {
            self.send(RequestCommand::KeepTyped, cx);
        }
    }

    pub(in crate::screens::request) fn take_the_texts_along(
        &mut self,
        before: Option<&WorkspaceRoot>,
        root: &WorkspaceRoot,
        cx: &App,
    ) {
        let mut typed = std::mem::take(&mut self.texts.here);
        typed.retain(|text| text.is_changed(cx));
        if let Some(before) = before {
            self.texts.waiting.insert(before.clone(), typed);
        }
        self.texts.here = self.texts.waiting.remove(root).unwrap_or_default();
    }

    pub(in crate::screens::request) fn take_the_variables_along(
        &mut self,
        branch: &BranchKey,
        item: &DocPath,
        to: &DocPath,
    ) {
        self.variables.follow_a_move(branch, item, to);
        for text in &mut self.texts.here {
            let before = text.before.as_ref();
            let before = before.filter(|before| before.place().branch() == branch);
            if let Some(moved) = before.and_then(|before| before.moved_with(item, to)) {
                text.path = moved.place().path().clone();
                text.before = Some(moved);
            }
        }
    }

    pub(in crate::screens::request) fn follow_the_texts(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (tabs, page) = (&self.model.menu.tabs, self.model.page.as_ref());
        let place = page.and_then(|page| page.place.as_ref());
        self.texts.here.retain(|text| {
            let is_open = tabs.iter().any(|tab| tab.path == text.path);
            let is_still_shown = is_open && text.is_on_the_branch_of(place) && !text.is_leaving;
            is_still_shown || text.is_changed(cx)
        });
        let shown = self.model.variables();
        let mut here = self.texts.here.iter_mut();
        let Some(text) = here.find(|text| text.is_at_home(shown)) else {
            return;
        };
        if !text.is_changed(cx) {
            if let Some(group) = page.and_then(|page| page.group.as_ref()) {
                text.show_the_latest(group, window, cx);
            }
        } else if std::mem::take(&mut text.is_leaving) {
            text.point_at_the_problem(window, cx);
        }
    }

    pub(in crate::screens::request) fn show_as_text(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.finish_or_stay(window, cx) {
            return;
        }
        self.leave_variables(cx);
        let Some(page) = &self.model.page else {
            return;
        };
        let Some(group) = &page.group else {
            return;
        };
        let (path, before, shown) = (
            page.item.path.clone(),
            group.as_text.clone(),
            text_of(group),
        );
        let code = cx
            .new(|cx| CodeText::without_variables(CodeLanguage::Plain, shown.clone(), window, cx));
        let typing = cx.subscribe(&code, |screen, code, event: &CodeEvent, cx| match event {
            CodeEvent::Changed => {
                let mut here = screen.texts.here.iter_mut();
                if let Some(text) = here.find(|text| text.code == code) {
                    text.refused = None;
                    text.is_settled = false;
                    text.is_leaving = false;
                }
                cx.notify();
            }
            CodeEvent::Blurred => screen.keep_the_typed_text(cx),
            CodeEvent::Focused | CodeEvent::CommandEnterPressed => {}
        });
        self.close_the_text();
        self.texts.here.push(OpenText {
            path,
            before,
            shown,
            code,
            refused: None,
            is_settled: false,
            is_leaving: false,
            is_gone: false,
            _typing: typing,
        });
        cx.notify();
    }

    fn show_as_table(&mut self, cx: &mut Context<Self>) {
        let Some(text) = self.text_at_home_mut() else {
            return;
        };
        if text.is_changed(cx) {
            text.is_leaving = true;
            self.keep_the_typed_text(cx);
        } else {
            self.close_the_text();
        }
        cx.notify();
    }

    fn use_my_text(&mut self, cx: &mut Context<Self>) {
        let page = self.model.page.as_ref();
        let latest = page.and_then(|page| page.group.as_ref()?.as_text.clone());
        if let Some(text) = self.text_at_home_mut() {
            text.before = latest;
            text.refused = None;
        }
        self.keep_the_typed_text(cx);
        cx.notify();
    }

    fn use_the_new_values(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(text) = self.text_at_home_mut() {
            text.is_settled = true;
        }
        self.follow_the_texts(window, cx);
        cx.notify();
    }

    fn who_wins(&self, cx: &mut Context<Self>) -> AnyElement {
        let mine = Button::new("use-typed-text", Msg::GroupTextUseMine.text(cx))
            .on_click(cx.listener(|screen, _, _, cx| screen.use_my_text(cx)));
        let new = Button::new("use-new-values", Msg::GroupTextUseNew.text(cx))
            .on_click(cx.listener(|screen, _, window, cx| screen.use_the_new_values(window, cx)));
        banner(
            "text-changed",
            Tone::Notice,
            &Msg::GroupTextChanged,
            vec![new.into_any_element(), mine.into_any_element()],
            cx,
        )
        .into_any_element()
    }

    pub(super) fn text_or_table_switch(&self, cx: &mut Context<Self>) -> AnyElement {
        let is_text = self.text_at_home().is_some();
        let label = if is_text {
            Msg::TableAsTable.text(cx)
        } else {
            Msg::TableAsText.text(cx)
        };
        Press::new("variables-switch", label.clone())
            .radius(4.)
            .flex_none()
            .text_color(tokens(cx).accent)
            .font_weight(FontWeight::SEMIBOLD)
            .on_click(cx.listener(move |screen, _, window, cx| {
                if is_text {
                    screen.show_as_table(cx);
                } else {
                    screen.show_as_text(window, cx);
                }
            }))
            .child(words(label))
            .into_any_element()
    }

    pub(super) fn variables_as_text(
        &self,
        page: &Page,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let text = self
            .text_at_home()
            .filter(|text| text.path == page.item.path)?;
        let label = Msg::TableTextLabel {
            label: Msg::GroupVars.text(cx).to_string(),
        };
        let editor = CodeEditor::new("variables-text", label.text(cx), &text.code);
        let has_moved = text.refused == Some(WhyRefused::ChangedMeanwhile);
        let choice = has_moved.then(|| self.who_wins(cx));
        let switch = self.text_or_table_switch(cx);
        let view = div()
            .flex()
            .flex_col()
            .size_full()
            .min_h_0()
            .child(about_the_tab(&Msg::GroupTextHint, cx))
            .children(choice)
            .child(
                div()
                    .flex_1()
                    .min_h(px(LOWEST))
                    .rounded(px(8.))
                    .border_1()
                    .border_color(tokens(cx).line)
                    .bg(tokens(cx).sunk)
                    .overflow_hidden()
                    .child(editor),
            )
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_end()
                    .px(px(16.))
                    .py(px(10.))
                    .child(switch),
            );
        Some(view.into_any_element())
    }

    pub(in crate::screens::request) fn show_the_unfinished_variable(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.show_group_tab(GroupTab::Vars, window, cx);
        let typed = self.text_at_home().filter(|text| text.is_changed(cx));
        if let Some(text) = typed {
            text.point_at_the_problem(window, cx);
            return;
        }
        self.close_the_text();
        self.open_what_waited();
        self.focus_the_edit(window, cx);
    }
}
