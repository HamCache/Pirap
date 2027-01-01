use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, Entity, FontWeight, SharedString, Subscription, Window};
use gpui_kit::{div, px};
use pirap_components::{
    KeyValue, KeyValueColumns, KeyValues, KeyValuesEvent, KnownNames, RowValue, text_switch, words,
};
use pirap_domain::HeaderEntry;
use pirap_domain::request::Request;
use pirap_text::Msg;

use crate::screens::request::RequestScreen;
use crate::screens::request::model::{Page, RequestChange};

fn row_of(entry: &HeaderEntry) -> KeyValue {
    KeyValue {
        is_on: entry.enabled,
        key: entry.name.clone(),
        value: RowValue::Text(entry.value.clone()),
        description: entry.description.clone(),
        extra: entry.extra.clone(),
        ..KeyValue::default()
    }
}

fn entries_of(rows: Vec<KeyValue>) -> Vec<HeaderEntry> {
    rows.into_iter()
        .map(|row| HeaderEntry {
            extra: row.extra,
            enabled: row.is_on,
            name: row.key,
            value: match row.value {
                RowValue::Text(text) => text,
                RowValue::Attached(file) => file.unwrap_or_default(),
            },
            description: row.description,
        })
        .collect()
}

pub(in crate::screens::request) struct EntryTable {
    pub table: Entity<KeyValues>,
    read: fn(&Request) -> &[HeaderEntry],
    _typing: Subscription,
}

impl EntryTable {
    pub fn new(
        id: &'static str,
        label: Msg,
        read: fn(&Request) -> &[HeaderEntry],
        write: fn(Vec<HeaderEntry>, &Request) -> RequestChange,
        page: &Page,
        cx: &mut Context<RequestScreen>,
    ) -> Self {
        let rows = read(&page.request).iter().map(row_of).collect();
        let label = label.text(cx);
        let table = cx.new(|_| KeyValues::new(id, label, KeyValueColumns::WithDescription, rows));
        let typing = cx.subscribe(&table, move |screen, table, event, cx| match event {
            KeyValuesEvent::Changed => {
                let rows = table.read(cx).rows();
                let request = screen.model.page.as_ref().map(|page| &page.request);
                let change = request.and_then(|request| {
                    let before = read(request);
                    let after = entries_of(rows);
                    (after != before).then(|| write(after, request))
                });
                if let Some(change) = change {
                    screen.change(change, cx);
                }
            }
            KeyValuesEvent::EnterPressed { with_command: true } => screen.send_now(cx),
            KeyValuesEvent::EnterPressed {
                with_command: false,
            }
            | KeyValuesEvent::Variable { .. }
            | KeyValuesEvent::AttachmentAsked(_) => {}
        });
        Self {
            table,
            read,
            _typing: typing,
        }
    }

    pub fn follow(&mut self, page: &Page, window: &mut Window, cx: &mut Context<RequestScreen>) {
        let rows = (self.read)(&page.request).iter().map(row_of).collect();
        self.table
            .update(cx, |table, cx| table.set_rows(rows, window, cx));
    }

    pub fn point_at_description(
        &self,
        row: usize,
        window: &mut Window,
        cx: &mut Context<RequestScreen>,
    ) {
        self.table
            .update(cx, |table, cx| table.focus_description(row, window, cx));
    }

    pub fn element(
        &self,
        label: Msg,
        names: &KnownNames,
        cx: &mut Context<RequestScreen>,
    ) -> Entity<KeyValues> {
        let label = label.text(cx);
        self.table.update(cx, |table, cx| {
            table.set_names(names, cx);
            table.set_label(label, cx);
        });
        self.table.clone()
    }

    pub fn append(
        table: &Entity<KeyValues>,
        entries: &[HeaderEntry],
        window: &mut Window,
        cx: &mut App,
    ) {
        let rows = entries.iter().map(row_of).collect();
        table.update(cx, |table, cx| table.append(rows, window, cx));
    }

    pub fn switch(&self, cx: &App) -> Option<AnyElement> {
        Some(text_switch(&self.table, cx)?.into_any_element())
    }
}

pub(in crate::screens::request) fn head(
    title: impl Into<SharedString>,
    actions: impl IntoIterator<Item = AnyElement>,
) -> AnyElement {
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_between()
        .gap(px(12.))
        .min_h(px(46.))
        .px(px(16.))
        .child(
            words(title)
                .min_w_0()
                .truncate()
                .font_weight(FontWeight::BOLD),
        )
        .child(
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(8.))
                .children(actions),
        )
        .into_any_element()
}
