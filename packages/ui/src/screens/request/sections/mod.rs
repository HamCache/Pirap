mod auth;
mod body;
mod docs;
mod headers;
mod params;
mod script;
mod settings;

use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, Entity, FocusHandle, ScrollHandle, Window, div};
use pirap_application::ports::ScriptMoment;
#[cfg(feature = "perf")]
use pirap_components::CodeText;
use pirap_components::{KeyValues, KnownNames, Mark, RowId, TabChoice, TabRow};
use pirap_domain::{DocPath, HeaderEntry};
use pirap_text::{Msg, digits};

pub(super) use docs::written_text;

pub(super) use self::settings::{
    Followed, Note, ProxyFields, ProxyOf, noted_row, plain_row, proxy_row,
};
use super::RequestScreen;
use super::group::GroupTab;
use super::inputs::Secrets;
use super::model::{Page, RequestChange, RowIsGone, Spot};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Section {
    #[default]
    Params,
    Auth,
    Headers,
    Body,
    Script,
    Settings,
    Docs,
}

pub(super) struct Shown<'a> {
    pub page: &'a Page,
    pub names: &'a KnownNames,
    pub secrets: &'a mut Secrets,
}

pub(super) trait Tab: Sized {
    fn mark(page: &Page) -> Mark;

    fn new(page: &Page, window: &mut Window, cx: &mut Context<RequestScreen>) -> Self;

    fn follow(&mut self, page: &Page, window: &mut Window, cx: &mut Context<RequestScreen>);

    fn revert(&mut self) {}

    fn draw(
        &mut self,
        shown: Shown<'_>,
        window: &mut Window,
        cx: &mut Context<RequestScreen>,
    ) -> AnyElement;
}

#[derive(Default)]
pub(super) struct Sections {
    params: Option<params::Params>,
    auth: Option<auth::Auth>,
    headers: Option<headers::Headers>,
    body: Option<body::Body>,
    script: Option<script::Script>,
    settings: Option<settings::Settings>,
    docs: Option<docs::Docs>,
}

pub(super) fn follow_one<T: Tab>(
    tab: &mut Option<T>,
    page: &Page,
    window: &mut Window,
    cx: &mut Context<RequestScreen>,
) {
    if let Some(tab) = tab {
        tab.follow(page, window, cx);
    }
}

pub(super) fn draw_one<T: Tab>(
    tab: &mut Option<T>,
    shown: Shown<'_>,
    window: &mut Window,
    cx: &mut Context<RequestScreen>,
) -> AnyElement {
    tab.get_or_insert_with(|| T::new(shown.page, window, cx))
        .draw(shown, window, cx)
}

impl Sections {
    fn body(&self) -> Option<&body::Body> {
        self.body.as_ref()
    }

    #[cfg(feature = "perf")]
    pub fn body_code(&self) -> Option<&Entity<CodeText>> {
        self.body().map(body::Body::code)
    }

    pub fn revert(&mut self) {
        if let Some(auth) = &mut self.auth {
            auth.revert();
        }
        if let Some(settings) = &mut self.settings {
            settings.revert();
        }
    }

    pub fn follow(&mut self, page: &Page, window: &mut Window, cx: &mut Context<RequestScreen>) {
        follow_one(&mut self.params, page, window, cx);
        follow_one(&mut self.auth, page, window, cx);
        follow_one(&mut self.headers, page, window, cx);
        follow_one(&mut self.body, page, window, cx);
        follow_one(&mut self.script, page, window, cx);
        follow_one(&mut self.settings, page, window, cx);
        follow_one(&mut self.docs, page, window, cx);
    }

    pub fn is_writing_docs(&self) -> bool {
        self.docs.as_ref().is_some_and(docs::Docs::is_being_written)
    }

    fn script(&mut self) -> Option<&mut script::Script> {
        self.script.as_mut()
    }

    pub fn draw(
        &mut self,
        section: Section,
        shown: Shown<'_>,
        window: &mut Window,
        cx: &mut Context<RequestScreen>,
    ) -> AnyElement {
        match section {
            Section::Params => draw_one(&mut self.params, shown, window, cx),
            Section::Auth => draw_one(&mut self.auth, shown, window, cx),
            Section::Headers => draw_one(&mut self.headers, shown, window, cx),
            Section::Body => draw_one(&mut self.body, shown, window, cx),
            Section::Script => draw_one(&mut self.script, shown, window, cx),
            Section::Settings => draw_one(&mut self.settings, shown, window, cx),
            Section::Docs => draw_one(&mut self.docs, shown, window, cx),
        }
    }
}

pub(super) fn count_of(entries: &[HeaderEntry]) -> Mark {
    let sent = entries.iter();
    let sent = sent.filter(|entry| entry.enabled && !entry.name.trim().is_empty());
    match sent.count() {
        0 => Mark::Nothing,
        count => Mark::Count(digits(count as u64).into()),
    }
}

pub(super) fn dot_when(is_filled: bool) -> Mark {
    if is_filled { Mark::Dot } else { Mark::Nothing }
}

pub(super) fn marked_choice<T>(value: T, name: &Msg, mark: Mark, cx: &App) -> TabChoice<T> {
    let name = name.text(cx);
    let spoken = match &mark {
        Mark::Nothing => name.clone(),
        Mark::Count(count) => format!("{name} {count}").into(),
        Mark::Dot => Msg::RequestTabFilled {
            name: name.to_string(),
        }
        .text(cx),
    };
    TabChoice::new(value, name).mark(mark, spoken)
}

impl Section {
    const ALL: [Self; 7] = [
        Self::Params,
        Self::Auth,
        Self::Headers,
        Self::Body,
        Self::Script,
        Self::Settings,
        Self::Docs,
    ];

    fn name(self) -> Msg {
        match self {
            Self::Params => Msg::ParamsTab,
            Self::Auth => Msg::AuthTab,
            Self::Headers => Msg::HeadersTab,
            Self::Body => Msg::BodyTab,
            Self::Script => Msg::ScriptTab,
            Self::Settings => Msg::ConfigTab,
            Self::Docs => Msg::DocsTab,
        }
    }

    pub fn mark(self, page: &Page) -> Mark {
        match self {
            Self::Params => params::Params::mark(page),
            Self::Auth => auth::Auth::mark(page),
            Self::Headers => headers::Headers::mark(page),
            Self::Body => body::Body::mark(page),
            Self::Script => script::Script::mark(page),
            Self::Settings => settings::Settings::mark(page),
            Self::Docs => docs::Docs::mark(page),
        }
    }

    fn choice(self, page: &Page, cx: &App) -> TabChoice<Self> {
        marked_choice(self, &self.name(), self.mark(page), cx)
    }

    pub fn opens(self) -> Msg {
        match self {
            Self::Params => Msg::RequestOpenParams,
            Self::Auth => Msg::RequestOpenAuth,
            Self::Headers => Msg::RequestOpenHeaders,
            Self::Body => Msg::RequestOpenBody,
            Self::Script => Msg::RequestOpenScript,
            Self::Settings => Msg::RequestOpenSettings,
            Self::Docs => Msg::RequestOpenDocs,
        }
    }
}

impl RequestScreen {
    pub(crate) fn attach(
        &mut self,
        row: RowId,
        written: String,
        cx: &mut Context<Self>,
    ) -> Result<Option<RequestChange>, RowIsGone> {
        let editor = self.editor.as_mut();
        let body = editor.and_then(|editor| editor.sections.body.as_mut());
        let page = self.model.page.as_ref();
        let (body, page) = body.zip(page).ok_or(RowIsGone)?;
        body.attach(row, written, &page.request, cx)
    }

    pub(super) fn section_of(&self, path: &DocPath) -> Section {
        self.section.get(path).copied().unwrap_or_default()
    }

    pub(super) fn show_section(
        &mut self,
        section: Section,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.commit_typed(cx);
        let Some(page) = &self.model.page else {
            return;
        };
        self.section.insert(page.item.path.clone(), section);
        if let Some(editor) = &mut self.editor {
            editor.secrets.close_all(page, window, cx);
            editor.sections.revert();
            editor.sections.follow(page, window, cx);
        }
        cx.notify();
    }

    fn in_script_tab(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        act: impl FnOnce(&mut script::Script, &mut Window, &mut Context<Self>),
    ) {
        let editor = self.editor.as_mut();
        if let Some(tab) = editor.and_then(|editor| editor.sections.script()) {
            act(tab, window, cx);
            cx.notify();
        }
    }

    pub(crate) fn show_script_line(
        &mut self,
        moment: ScriptMoment,
        line: u32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.is_on_a_group() {
            self.show_group_tab(GroupTab::Script, window, cx);
        } else {
            self.show_section(Section::Script, window, cx);
        }
        let shown = self.model.page.as_ref().zip(self.editor.as_mut());
        if let Some((page, editor)) = shown {
            let tab = &mut editor.sections.script;
            tab.get_or_insert_with(|| script::Script::new(page, window, cx))
                .jump(moment, line, window, cx);
        }
    }

    pub(crate) fn add_to_script(
        &mut self,
        moment: ScriptMoment,
        lines: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.show_script_line(moment, 1, window, cx);
        self.in_script_tab(window, cx, |tab, window, cx| {
            tab.add(moment, lines, window, cx);
        });
    }

    pub(super) fn point_at(&mut self, spot: Spot, window: &mut Window, cx: &mut Context<Self>) {
        let (section, row) = match spot {
            Spot::Script { moment, line } => {
                self.show_script_line(moment, line, window, cx);
                if let Some(script) = self.editor.as_mut().and_then(|it| it.sections.script()) {
                    script.point_at(moment, line, cx);
                }
                return;
            }
            Spot::Docs { line } => return self.point_at_docs(line, window, cx),
            Spot::HeaderNote { row } if self.is_on_a_group() => {
                return self.point_at_header_of_a_group(row, window, cx);
            }
            Spot::HeaderNote { row } => (Section::Headers, row),
            Spot::ParamNote { row } => (Section::Params, row),
            Spot::BodyNote { row } => (Section::Body, row),
        };
        self.show_section(section, window, cx);
        let Some((page, editor)) = self.model.page.as_ref().zip(self.editor.as_mut()) else {
            return;
        };
        let sections = &mut editor.sections;
        match section {
            Section::Headers => sections
                .headers
                .get_or_insert_with(|| headers::Headers::new(page, window, cx))
                .point_at(row, window, cx),
            Section::Params => sections
                .params
                .get_or_insert_with(|| params::Params::new(page, window, cx))
                .point_at(row, window, cx),
            Section::Body => sections
                .body
                .get_or_insert_with(|| body::Body::new(page, window, cx))
                .point_at(&page.request.body, row, window, cx),
            Section::Auth | Section::Script | Section::Settings | Section::Docs => {}
        }
    }

    pub(super) fn forget_the_mark(&mut self, cx: &mut Context<Self>) {
        let Some(editor) = &mut self.editor else {
            return;
        };
        if let Some(script) = editor.sections.script() {
            script.forget_the_mark(cx);
        }
        if let Some(docs) = &editor.sections.docs {
            docs.forget_the_mark(cx);
        }
    }

    pub(super) fn sections(
        &mut self,
        page: &Page,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let section = self.section_of(&page.item.path);
        let screen = cx.entity();
        let tabs = TabRow::new(
            "request-section",
            Msg::RequestSections.text(cx),
            Section::ALL.map(|one| one.choice(page, cx)).to_vec(),
            section,
            move |section: &Section, window, cx| {
                screen.update(cx, |screen, cx| screen.show_section(*section, window, cx));
            },
        );
        let shown = self.editor.as_mut().map(|editor| {
            let shown = Shown {
                page,
                names: &editor.names,
                secrets: &mut editor.secrets,
            };
            editor.sections.draw(section, shown, window, cx)
        });
        div()
            .size_full()
            .flex()
            .flex_col()
            .min_w_0()
            .min_h_0()
            .child(tabs)
            .child(div().flex_1().min_h_0().flex().flex_col().children(shown))
            .into_any_element()
    }
}

#[derive(Default)]
pub(super) struct Revealed {
    pub scroll: ScrollHandle,
    rows: Vec<FocusHandle>,
    focused: Option<FocusHandle>,
}

impl Revealed {
    pub fn around(
        &mut self,
        (table, place): (&Entity<KeyValues>, usize),
        rows: Vec<AnyElement>,
        window: &Window,
        cx: &mut App,
    ) -> Vec<AnyElement> {
        self.rows.resize_with(rows.len(), || cx.focus_handle());
        self.reveal(table, place, window, cx);
        let tracked = self.rows.iter().zip(rows);
        let rows =
            tracked.map(|(focus, row)| div().w_full().flex_none().track_focus(focus).child(row));
        rows.map(IntoElement::into_any_element).collect()
    }

    fn reveal(&mut self, table: &Entity<KeyValues>, item: usize, window: &Window, cx: &App) {
        let focused = window.focused(cx);
        if self.focused == focused {
            return;
        }
        self.focused = focused;
        if !window.last_input_was_keyboard() {
            return;
        }
        let holds = |row: &FocusHandle| row.contains_focused(window, cx);
        let holder = self.rows.iter().position(holds);
        if let Some(holder) = holder.filter(|holder| *holder != item) {
            self.scroll.scroll_to_item(holder);
            return;
        }
        let row = table.read(cx).focused_row_span(window, cx);
        let (Some(row), Some(table)) = (row, self.scroll.bounds_for_item(item)) else {
            return;
        };
        let (view, mut offset) = (self.scroll.bounds(), self.scroll.offset());
        let top = table.top() + row.start + offset.y;
        let bottom = table.top() + row.end + offset.y;
        if top < view.top() {
            offset.y += view.top() - top;
        } else if bottom > view.bottom() {
            offset.y -= bottom - view.bottom();
        }
        self.scroll.set_offset(offset);
    }
}
