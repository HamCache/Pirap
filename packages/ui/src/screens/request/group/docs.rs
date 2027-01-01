use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, FontWeight, div, px};
use pirap_components::{Button, Notice, words};
use pirap_icons::Icon;
use pirap_text::{Msg, without_word_ends};
use pirap_themes::tokens;

use super::GroupKind;
use crate::screens::request::RequestScreen;
use crate::screens::request::model::Page;
use crate::screens::request::sections::written_text;

pub(in crate::screens::request) fn shown(
    kind: GroupKind,
    page: &Page,
    cx: &mut Context<RequestScreen>,
) -> AnyElement {
    if page.request.docs.trim().is_empty() {
        nothing_written(kind, page, cx)
    } else {
        reading(page, cx)
    }
}

fn head(edit: Option<Button>, cx: &App) -> AnyElement {
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(9.))
        .min_h(px(34.))
        .child(Icon::Document.sized(16.).text_color(tokens(cx).ink))
        .child(
            words(Msg::DocsTitle.text(cx))
                .flex_1()
                .min_w_0()
                .truncate()
                .text_size(px(15.))
                .font_weight(FontWeight::BOLD),
        )
        .children(edit)
        .into_any_element()
}

fn writes_own(id: &'static str, label: &Msg, cx: &mut Context<RequestScreen>) -> Button {
    Button::new(id, label.text(cx))
        .on_click(cx.listener(|screen, _, window, cx| screen.edit_docs(window, cx)))
}

fn reading(page: &Page, cx: &mut Context<RequestScreen>) -> AnyElement {
    let edit = writes_own("docs-edit", &Msg::DocsEdit, cx).icon(Icon::Pencil);
    div()
        .id("docs-read")
        .size_full()
        .overflow_y_scroll()
        .px(px(20.))
        .py(px(16.))
        .child(head(Some(edit), cx))
        .child(div().pt(px(8.)).child(written_text(page, cx)))
        .into_any_element()
}

fn nothing_written(kind: GroupKind, page: &Page, cx: &mut Context<RequestScreen>) -> AnyElement {
    let title = Msg::DocsNone.text(cx);
    let notice = match kind {
        GroupKind::Collection => Notice::new(title, Msg::DocsNoneAboutCollection)
            .action(starts_from_the_template(&page.item.name, cx))
            .action(writes_own("docs-start", &Msg::DocsOwn, cx)),
        GroupKind::Folder => Notice::new(title, Msg::DocsNoneAboutFolder).action(writes_own(
            "docs-start",
            &Msg::DocsStart,
            cx,
        )),
    };
    div()
        .id("docs-empty")
        .size_full()
        .overflow_y_scroll()
        .flex()
        .flex_col()
        .px(px(20.))
        .py(px(16.))
        .child(head(None, cx))
        .child(notice)
        .into_any_element()
}

fn starts_from_the_template(name: &str, cx: &mut Context<RequestScreen>) -> Button {
    let name = name.to_owned();
    Button::new("docs-template", Msg::DocsFromTemplate.text(cx))
        .primary()
        .on_click(cx.listener(move |screen, _, window, cx| {
            let template = Msg::DocsTemplate { name: name.clone() }.text(cx);
            let template = without_word_ends(&template).to_string();
            screen.start_docs_with(template, window, cx);
        }))
}
