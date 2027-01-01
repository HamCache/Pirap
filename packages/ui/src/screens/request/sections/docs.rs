use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, Entity, Subscription, Window, div, px};
use pirap_components::{
    Button, Mark, MarkdownEditor, MarkdownEvent, MarkdownPanes, MarkdownStatus, MarkdownView, rich,
    words,
};
use pirap_text::Msg;
use pirap_themes::tokens;

use super::{Section, Shown, Tab, dot_when};
use crate::screens::request::RequestScreen;
use crate::screens::request::group::{GroupKind, GroupTab, docs as group_docs};
use crate::screens::request::inputs::head;
use crate::screens::request::model::{Page, RequestChange, RequestCommand};

const WIDEST: f32 = 420.;

#[derive(Default)]
pub(super) struct Docs {
    editing: Option<Editing>,
}

struct Editing {
    editor: Entity<MarkdownEditor>,
    _events: Subscription,
}

fn status_of(page: &Page) -> Option<MarkdownStatus> {
    Some(if page.item.draft.is_some() {
        MarkdownStatus::NotSaved
    } else {
        MarkdownStatus::Saved
    })
}

fn open_link(screen: &mut RequestScreen, link: &str, cx: &mut Context<RequestScreen>) {
    screen.send(RequestCommand::OpenLink(link.to_owned()), cx);
}

impl Docs {
    pub(super) fn is_being_written(&self) -> bool {
        self.editing.is_some()
    }

    pub(super) fn forget_the_mark(&self, cx: &mut gpui_kit::App) {
        if let Some(editing) = &self.editing {
            let code = editing.editor.read(cx).code().clone();
            code.update(cx, |code, cx| code.mark_line(None, cx));
        }
    }
}

impl Tab for Docs {
    fn mark(page: &Page) -> Mark {
        dot_when(!page.request.docs.trim().is_empty())
    }

    fn new(_: &Page, _: &mut Window, _: &mut Context<RequestScreen>) -> Self {
        Self::default()
    }

    fn follow(&mut self, page: &Page, window: &mut Window, cx: &mut Context<RequestScreen>) {
        let Some(editing) = &self.editing else {
            return;
        };
        editing.editor.update(cx, |editor, cx| {
            if editor.text(cx).as_ref() != page.request.docs {
                editor.set_text(page.request.docs.clone(), window, cx);
            }
            editor.set_status(status_of(page), cx);
        });
    }

    fn draw(
        &mut self,
        shown: Shown<'_>,
        _: &mut Window,
        cx: &mut Context<RequestScreen>,
    ) -> AnyElement {
        let page = shown.page;
        let content = match &self.editing {
            Some(editing) => {
                let title = Msg::DocsTitle.text(cx);
                editing
                    .editor
                    .update(cx, |editor, cx| editor.set_label(title, cx));
                editing.editor.clone().into_any_element()
            }
            None => match GroupKind::of(&page.item.path) {
                Some(kind) => group_docs::shown(kind, page, cx),
                None if page.request.docs.trim().is_empty() => nothing_written(cx),
                None => reading(page, cx),
            },
        };
        div()
            .id("docs-page")
            .size_full()
            .min_h_0()
            .child(content)
            .into_any_element()
    }
}

pub(in crate::screens::request) fn written_text(
    page: &Page,
    cx: &mut Context<RequestScreen>,
) -> MarkdownView {
    let screen = cx.entity().downgrade();
    MarkdownView::new(
        "docs",
        Msg::DocsTitle.text(cx),
        page.request.docs.clone(),
        move |link, _, cx: &mut App| {
            let _ = screen.update(cx, |screen, cx| open_link(screen, link, cx));
        },
    )
}

fn edit_button(id: &'static str, label: Msg, cx: &mut Context<RequestScreen>) -> AnyElement {
    Button::new(id, label.text(cx))
        .on_click(cx.listener(|screen, _, window, cx| screen.edit_docs(window, cx)))
        .into_any_element()
}

fn nothing_written(cx: &mut Context<RequestScreen>) -> AnyElement {
    let muted = tokens(cx).muted;
    let start = edit_button("docs-start", Msg::DocsStart, cx);
    div()
        .id("docs-empty")
        .size_full()
        .overflow_y_scroll()
        .flex()
        .flex_col()
        .items_center()
        .gap(px(10.))
        .px(px(16.))
        .py(px(16.))
        .text_center()
        .child(words(Msg::DocsNone.text(cx)))
        .child(
            rich(&Msg::DocsNoneAbout, cx)
                .max_w(px(WIDEST))
                .text_color(muted),
        )
        .child(start)
        .into_any_element()
}

fn reading(page: &Page, cx: &mut Context<RequestScreen>) -> AnyElement {
    let title = Msg::DocsTitle.text(cx);
    let text = written_text(page, cx);
    let edit = edit_button("docs-edit", Msg::DocsEdit, cx);
    div()
        .id("docs-read")
        .size_full()
        .overflow_y_scroll()
        .child(head(title, [edit]))
        .child(div().px(px(16.)).pb(px(16.)).child(text))
        .into_any_element()
}

impl RequestScreen {
    fn show_the_docs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let page = self.model.page.as_ref();
        match page.and_then(|page| GroupKind::of(&page.item.path)) {
            Some(GroupKind::Collection) => self.show_group_tab(GroupTab::Overview, window, cx),
            Some(GroupKind::Folder) => self.show_group_tab(GroupTab::Docs, window, cx),
            None => self.show_section(Section::Docs, window, cx),
        }
    }

    pub(in crate::screens::request) fn open_the_docs_editor(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.show_the_docs(window, cx);
        let Some(page) = &self.model.page else {
            return;
        };
        if let Some(editor) = &mut self.editor {
            let tab = &mut editor.sections.docs;
            tab.get_or_insert_with(|| Docs::new(page, window, cx));
        }
        if self.docs_tab().is_some_and(|docs| docs.editing.is_none()) {
            self.edit_docs(window, cx);
        }
    }

    pub(super) fn point_at_docs(
        &mut self,
        line: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_the_docs_editor(window, cx);
        let Some(editing) = self.docs_tab().and_then(|docs| docs.editing.as_ref()) else {
            return;
        };
        editing.editor.clone().update(cx, |editor, cx| {
            if editor.panes() == MarkdownPanes::Result {
                editor.set_panes(MarkdownPanes::Write, cx);
            }
            editor.code().update(cx, |code, cx| {
                code.jump_to(line, window, cx);
                code.mark_line(Some(line), cx);
            });
            editor.focus(window, cx);
        });
    }

    pub(in crate::screens::request) fn edit_docs(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(page) = &self.model.page {
            self.write_docs(page.request.docs.clone(), window, cx);
        }
    }

    pub(in crate::screens::request) fn start_docs_with(
        &mut self,
        words: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.write_docs(words.clone(), window, cx);
        self.change(RequestChange::Docs(words), cx);
    }

    fn write_docs(&mut self, docs: String, window: &mut Window, cx: &mut Context<Self>) {
        let Some(page) = self.model.page.clone() else {
            return;
        };
        let title = Msg::DocsTitle.text(cx);
        let editor = cx.new(|cx| MarkdownEditor::new("docs-editor", title, docs, window, cx));
        editor.update(cx, |editor, cx| {
            editor.set_status(status_of(&page), cx);
            editor.focus(window, cx);
        });
        let events =
            cx.subscribe_in(
                &editor,
                window,
                |screen, editor, event, window, cx| match event {
                    MarkdownEvent::Changed => {
                        let typed = editor.read(cx).text(cx).to_string();
                        let page = screen.model.page.as_ref();
                        if page.is_some_and(|page| page.request.docs != typed) {
                            screen.change(RequestChange::Docs(typed), cx);
                        }
                    }
                    MarkdownEvent::DonePressed => screen.read_docs(window, cx),
                    MarkdownEvent::LinkPressed(link) => open_link(screen, link, cx),
                    MarkdownEvent::PanesPicked(_) => {}
                },
            );
        if let Some(docs) = self.docs_tab() {
            docs.editing = Some(Editing {
                editor,
                _events: events,
            });
            cx.notify();
        }
    }

    fn read_docs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(docs) = self.docs_tab() {
            docs.editing = None;
        }
        let page = self.model.page.as_ref();
        if let Some(focus) = page.and_then(|page| self.tab_focus.get(&page.item.path)) {
            focus.focus(window, cx);
        }
        cx.notify();
    }

    fn docs_tab(&mut self) -> Option<&mut Docs> {
        self.editor.as_mut()?.sections.docs.as_mut()
    }
}
