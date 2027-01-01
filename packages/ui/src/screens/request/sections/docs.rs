use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, Entity, KeyDownEvent, Subscription, Window, div, px};
use pirap_components::{
    Button, Mark, MarkdownEditor, MarkdownEvent, MarkdownStatus, MarkdownView, rich, words,
};
use pirap_text::Msg;
use pirap_themes::tokens;

use super::{Shown, Tab, dot_when};
use crate::screens::request::RequestScreen;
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
            Some(editing) => editing.editor.clone().into_any_element(),
            None if page.request.docs.trim().is_empty() => nothing_written(cx),
            None => reading(page, cx),
        };
        let path = page.item.path.clone();
        let has_draft = page.item.draft.is_some();
        div()
            .id("docs-page")
            .size_full()
            .min_h_0()
            .on_key_down(cx.listener(move |screen, event: &KeyDownEvent, _, cx| {
                let pressed = &event.keystroke;
                if has_draft && pressed.modifiers.platform && pressed.key == "s" {
                    screen.send(RequestCommand::Save(path.clone()), cx);
                    cx.stop_propagation();
                }
            }))
            .child(content)
            .into_any_element()
    }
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
    let screen = cx.entity().downgrade();
    let text = MarkdownView::new(
        "docs",
        title.clone(),
        page.request.docs.clone(),
        move |link, _, cx: &mut App| {
            let _ = screen.update(cx, |screen, cx| open_link(screen, link, cx));
        },
    );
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
    fn edit_docs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(page) = self.model.page.clone() else {
            return;
        };
        let title = Msg::DocsTitle.text(cx);
        let docs = page.request.docs.clone();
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
