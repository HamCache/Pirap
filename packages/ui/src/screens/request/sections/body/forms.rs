use std::path::PathBuf;

use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, Entity, SharedString, Subscription, Window, div, px};
use pirap_application::FileUse;
use pirap_application::session::UnreadyFile;
use pirap_components::{Button, KeyValue, KeyValueColumns, KeyValues, KeyValuesEvent};
use pirap_components::{KnownNames, RowId, RowValue, words};
use pirap_domain::request::{Body, FormRow, FormValue, Request};
use pirap_domain::{Extra, HeaderEntry};
use pirap_text::Msg;
use pirap_themes::tokens;

use crate::screens::request::RequestScreen;
use crate::screens::request::card::follow_with_the_card;
use crate::screens::request::inputs::EntryTable;
use crate::screens::request::model::{FilePlace, Page, RequestChange, RowIsGone};

fn rows_of(request: &Request) -> &[FormRow] {
    match &request.body {
        Body::FormData { rows, .. } => rows,
        _ => &[],
    }
}

fn shown(row: &FormRow) -> KeyValue {
    KeyValue {
        is_on: row.enabled,
        key: row.name.clone(),
        value: match &row.value {
            FormValue::Value(text) => RowValue::Text(text.clone()),
            FormValue::Attached(file) => {
                RowValue::Attached((!file.is_empty()).then(|| file.clone()))
            }
        },
        description: row.description.clone(),
        content_type: row.content_type.clone(),
        origin: None,
        extra: row.extra.clone(),
    }
}

fn written(rows: Vec<KeyValue>) -> Vec<FormRow> {
    rows.into_iter()
        .map(|row| FormRow {
            extra: row.extra,
            name: row.key,
            value: match row.value {
                RowValue::Text(text) => FormValue::Value(text),
                RowValue::Attached(file) => FormValue::Attached(file.unwrap_or_default()),
            },
            content_type: row.content_type,
            enabled: row.is_on,
            description: row.description,
        })
        .collect()
}

fn form_change(rows: Vec<KeyValue>, request: &Request) -> Option<RequestChange> {
    let Body::FormData {
        rows: before,
        extra,
    } = &request.body
    else {
        return None;
    };
    let after = written(rows);
    (after != *before).then(|| {
        RequestChange::Body(Body::FormData {
            rows: after,
            extra: extra.clone(),
        })
    })
}

pub(super) struct FormTable {
    table: Entity<KeyValues>,
    _typing: Subscription,
}

impl FormTable {
    pub fn point_at_description(
        &self,
        row: usize,
        window: &mut Window,
        cx: &mut Context<RequestScreen>,
    ) {
        self.table
            .update(cx, |table, cx| table.focus_description(row, window, cx));
    }

    pub fn new(page: &Page, window: &mut Window, cx: &mut Context<RequestScreen>) -> Self {
        let rows = rows_of(&page.request).iter().map(shown).collect();
        let table =
            cx.new(|_| KeyValues::new("body-form", "form-data", KeyValueColumns::Form, rows));
        follow_with_the_card(&table, window, cx);
        let typing = cx.subscribe_in(
            &table,
            window,
            |screen, table, event, window, cx| match event {
                KeyValuesEvent::Changed => {
                    let rows = table.read(cx).rows();
                    let request = screen.model.page.as_ref().map(|page| &page.request);
                    let change = request.and_then(|request| form_change(rows, request));
                    if let Some(change) = change {
                        screen.change(change, cx);
                    }
                }
                KeyValuesEvent::EnterPressed { with_command: true } => screen.send_now(cx),
                KeyValuesEvent::AttachmentAsked(row) => {
                    screen.choose_file(FilePlace::Row(*row), window, cx);
                }
                KeyValuesEvent::EnterPressed {
                    with_command: false,
                }
                | KeyValuesEvent::Variable { .. } => {}
            },
        );
        Self {
            table,
            _typing: typing,
        }
    }

    pub fn follow(&mut self, page: &Page, window: &mut Window, cx: &mut Context<RequestScreen>) {
        let rows = rows_of(&page.request).iter().map(shown).collect();
        self.table
            .update(cx, |table, cx| table.set_rows(rows, window, cx));
    }

    pub fn attach(
        &mut self,
        row: RowId,
        file: String,
        request: &Request,
        cx: &mut Context<RequestScreen>,
    ) -> Result<Option<RequestChange>, RowIsGone> {
        let is_form = matches!(request.body, Body::FormData { .. });
        let is_attached = is_form
            && self
                .table
                .update(cx, |table, cx| table.set_attached(row, file, cx));
        if !is_attached {
            return Err(RowIsGone);
        }
        Ok(form_change(self.table.read(cx).rows(), request))
    }

    pub fn element(
        &self,
        names: &KnownNames,
        cx: &mut Context<RequestScreen>,
    ) -> Entity<KeyValues> {
        self.table
            .update(cx, |table, cx| table.set_names(names, cx));
        self.table.clone()
    }
}

pub(super) fn urlencoded_table(page: &Page, cx: &mut Context<RequestScreen>) -> EntryTable {
    EntryTable::new(
        "body-urlencoded",
        Msg::BodyUrlencoded,
        urlencoded_rows,
        urlencoded_change,
        page,
        cx,
    )
}

fn urlencoded_rows(request: &Request) -> &[HeaderEntry] {
    match &request.body {
        Body::Urlencoded { rows, .. } => rows,
        _ => &[],
    }
}

fn urlencoded_change(rows: Vec<HeaderEntry>, request: &Request) -> RequestChange {
    let extra = match &request.body {
        Body::Urlencoded { extra, .. } => extra.clone(),
        _ => Extra::new(),
    };
    RequestChange::Body(Body::Urlencoded { rows, extra })
}

fn name_of(file: &str) -> String {
    let path = std::path::Path::new(file);
    match path.file_name() {
        Some(name) if path.is_absolute() => name.to_string_lossy().into_owned(),
        _ => file.to_owned(),
    }
}

fn why_not(file: &str, trouble: UnreadyFile) -> Msg {
    let file = name_of(file);
    match trouble {
        UnreadyFile::NotChosen => Msg::BodyNotChosen { file },
        UnreadyFile::Missing => Msg::BodyMissing { file },
    }
}

fn notices(page: &Page, cx: &mut Context<RequestScreen>) -> Vec<AnyElement> {
    let amber = tokens(cx).amber;
    let troubles = page.around.unready_files.iter().enumerate();
    troubles
        .map(|(index, (file, &trouble))| {
            let said = why_not(file, trouble).text(cx);
            let again = PathBuf::from(file);
            let spoken: SharedString = format!("{}: {said}", Msg::BodyChoose.text(cx)).into();
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(12.))
                .px(px(16.))
                .py(px(6.))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_color(amber)
                        .child(words(said)),
                )
                .child(
                    Button::new(("body-file", index), Msg::BodyChoose.text(cx))
                        .accessibility_label(spoken)
                        .on_click(cx.listener(move |screen, _, window, cx| {
                            screen.choose_again(FileUse::Body, again.clone(), window, cx);
                        })),
                )
                .into_any_element()
        })
        .collect()
}

pub(super) fn form_view(
    table: Entity<KeyValues>,
    page: &Page,
    cx: &mut Context<RequestScreen>,
) -> AnyElement {
    div()
        .id("body-form-view")
        .size_full()
        .flex()
        .flex_col()
        .overflow_y_scroll()
        .child(div().flex_none().child(table))
        .children(notices(page, cx))
        .child(hint(Msg::BodyPaths, cx))
        .into_any_element()
}

fn hint(said: Msg, cx: &App) -> impl IntoElement + use<> {
    div()
        .flex_none()
        .px(px(16.))
        .py(px(10.))
        .text_size(px(12.5))
        .text_color(tokens(cx).muted)
        .child(words(said.text(cx)))
}

pub(super) fn binary_view(file: &str, page: &Page, cx: &mut Context<RequestScreen>) -> AnyElement {
    let trouble = page.around.unready_files.get(file);
    let title = if file.is_empty() {
        Msg::BodyChooseTitle.text(cx)
    } else {
        SharedString::from(name_of(file))
    };
    let button = if file.is_empty() || trouble.is_some() {
        Msg::BodyChoose
    } else {
        Msg::BodyChooseOther
    };
    let said = trouble.map(|&trouble| why_not(file, trouble).text(cx));
    let tokens = tokens(cx);
    let (amber, muted) = (tokens.amber, tokens.muted);
    let wanted = trouble.map(|_| PathBuf::from(file));
    div()
        .id("body-binary")
        .size_full()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(10.))
        .px(px(24.))
        .text_center()
        .overflow_y_scroll()
        .child(
            div()
                .font_weight(gpui_kit::FontWeight::BOLD)
                .child(words(title)),
        )
        .children(said.map(|said| div().text_color(amber).child(words(said))))
        .child(
            div()
                .text_color(muted)
                .child(words(Msg::BodyBinaryType.text(cx))),
        )
        .child(
            Button::new("body-binary-choose", button.text(cx)).on_click(cx.listener(
                move |screen, _, window, cx| match &wanted {
                    Some(file) => {
                        screen.choose_again(FileUse::Body, file.clone(), window, cx);
                    }
                    None => screen.choose_file(FilePlace::Body, window, cx),
                },
            )),
        )
        .into_any_element()
}
