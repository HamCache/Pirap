mod row;
mod table;
mod text_form;

use std::sync::atomic::{AtomicUsize, Ordering};

use gpui_kit::component::input::{InputEvent, TextareaState};
use gpui_kit::prelude::*;
use gpui_kit::{
    Context, Entity, EventEmitter, SharedString, Subscription, UniformListScrollHandle, Window,
};

use pirap_domain::Extra;

use crate::utilities::WayOut;
use crate::{KnownNames, Reach, VariableEvent, VariableText};
use row::Row;

pub use table::text_switch;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RowValue {
    Text(String),
    Attached(Option<String>),
}

impl Default for RowValue {
    fn default() -> Self {
        Self::Text(String::new())
    }
}

impl RowValue {
    fn shown(&self) -> &str {
        match self {
            Self::Text(text) => text,
            Self::Attached(path) => path.as_deref().unwrap_or_default(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyValue {
    pub is_on: bool,
    pub key: String,
    pub value: RowValue,
    pub description: String,
    pub content_type: String,
    pub origin: Option<usize>,
    pub extra: Extra,
}

impl Default for KeyValue {
    fn default() -> Self {
        Self {
            is_on: true,
            key: String::new(),
            value: RowValue::default(),
            description: String::new(),
            content_type: String::new(),
            origin: None,
            extra: Extra::new(),
        }
    }
}

impl KeyValue {
    pub fn new(key: impl Into<String>, value: impl Into<String>) -> Self {
        Self {
            key: key.into(),
            value: RowValue::Text(value.into()),
            ..Self::default()
        }
    }

    fn is_blank(&self) -> bool {
        let is_text_empty = matches!(&self.value, RowValue::Text(text) if text.is_empty());
        is_text_empty
            && self.key.is_empty()
            && self.description.is_empty()
            && self.content_type.is_empty()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyValueColumns {
    KeyAndValue,
    WithDescription,
    Form,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct RowId {
    table: usize,
    row: usize,
}

static NEXT_TABLE: AtomicUsize = AtomicUsize::new(0);

#[derive(Clone)]
pub enum KeyValuesEvent {
    Changed,
    EnterPressed {
        with_command: bool,
    },
    Variable {
        text: Entity<VariableText>,
        event: VariableEvent,
    },
    AttachmentAsked(RowId),
}

enum Removal {
    Deleted { at: usize, row: Box<Row> },
    Pasted { first: RowId, count: usize },
}

struct TextMode {
    state: Entity<TextareaState>,
    rows: Vec<KeyValue>,
    opened: Vec<KeyValue>,
    matched: Vec<Option<usize>>,
    lines: usize,
    way_out: WayOut,
    _typing: Subscription,
}

impl TextMode {
    fn adopt_origins(&mut self, rows: &[KeyValue]) {
        for row in &mut self.opened {
            row.origin = None;
        }
        for (old, new) in self.matched.iter().zip(rows) {
            if let Some(row) = old.and_then(|old| self.opened.get_mut(old)) {
                row.origin = new.origin;
                row.extra.clone_from(&new.extra);
            }
        }
        self.rows = rows.to_vec();
    }
}

pub struct KeyValues {
    id: SharedString,
    label: SharedString,
    columns: KeyValueColumns,
    names: KnownNames,
    rows: Vec<Row>,
    serial: usize,
    next_id: usize,
    text: Option<TextMode>,
    removal: Option<Removal>,
    is_disabled: bool,
    scroll: UniformListScrollHandle,
    reach: Reach,
}

impl EventEmitter<KeyValuesEvent> for KeyValues {}

fn count_lines(text: &str) -> usize {
    text.matches('\n').count() + 1
}

fn with_origins(rows: Vec<KeyValue>) -> Vec<KeyValue> {
    let rows = rows.into_iter().enumerate();
    rows.map(|(index, row)| KeyValue {
        origin: Some(index),
        ..row
    })
    .collect()
}

fn have_the_same_content(one: &KeyValue, other: &KeyValue) -> bool {
    one.is_on == other.is_on
        && one.key == other.key
        && one.value == other.value
        && one.description == other.description
        && one.content_type == other.content_type
}

impl KeyValues {
    pub fn new(
        id: impl Into<SharedString>,
        label: impl Into<SharedString>,
        columns: KeyValueColumns,
        rows: Vec<KeyValue>,
    ) -> Self {
        let mut table = Self {
            id: id.into(),
            label: label.into(),
            columns,
            names: KnownNames::default(),
            rows: Vec::new(),
            serial: NEXT_TABLE.fetch_add(1, Ordering::Relaxed),
            next_id: 0,
            text: None,
            removal: None,
            is_disabled: false,
            scroll: UniformListScrollHandle::new(),
            reach: Reach::default(),
        };
        table.fill(with_origins(rows));
        table
    }

    pub fn rows(&self) -> Vec<KeyValue> {
        match &self.text {
            Some(text) => text.rows.clone(),
            None => self.table_rows(),
        }
    }

    pub fn set_rows(&mut self, rows: Vec<KeyValue>, window: &mut Window, cx: &mut Context<Self>) {
        let rows = with_origins(rows);
        let shown = self.rows();
        let is_same = shown.len() == rows.len()
            && (shown.iter().zip(&rows)).all(|(one, other)| have_the_same_content(one, other));
        if is_same {
            self.adopt_origins(&rows);
            return;
        }
        self.refill(rows);
        if self.text.take().is_some() {
            self.start_text(window, cx);
        }
        cx.notify();
    }

    pub fn append(&mut self, rows: Vec<KeyValue>, window: &mut Window, cx: &mut Context<Self>) {
        let mut all = self.rows();
        all.extend(rows.into_iter().map(|row| KeyValue {
            origin: None,
            ..row
        }));
        if self.text.take().is_some() {
            self.fill(all);
            self.start_text(window, cx);
        } else {
            let added = all.split_off(self.table_rows().len());
            let at = self.rows.len() - 1;
            self.insert(at, added);
        }
        self.changed(cx);
    }

    pub fn set_names(&mut self, names: &KnownNames, cx: &mut Context<Self>) {
        if !self.names.is_same(names) {
            self.names = names.clone();
            cx.notify();
        }
    }

    pub fn set_label(&mut self, label: impl Into<SharedString>, cx: &mut Context<Self>) {
        let label = label.into();
        if self.label != label {
            self.label = label;
            cx.notify();
        }
    }

    pub fn set_disabled(&mut self, is_disabled: bool, cx: &mut Context<Self>) {
        if self.is_disabled != is_disabled {
            self.is_disabled = is_disabled;
            cx.notify();
        }
    }

    pub fn set_attached(
        &mut self,
        row: RowId,
        path: impl Into<String>,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(row) = self.row_mut(row) else {
            return false;
        };
        let attached = RowValue::Attached(Some(path.into()));
        let before = std::mem::replace(&mut row.data.value, attached);
        if matches!(before, RowValue::Text(_)) {
            row.put_aside = Some(before);
        }
        self.grow();
        self.changed(cx);
        true
    }

    pub fn can_be_text(&self) -> bool {
        self.columns != KeyValueColumns::Form
    }

    pub fn is_text(&self) -> bool {
        self.text.is_some()
    }

    pub fn show_as_text(&mut self, is_text: bool, window: &mut Window, cx: &mut Context<Self>) {
        if is_text == self.is_text() || !self.can_be_text() {
            return;
        }
        if let Some(text) = self.text.take() {
            if text.rows != self.table_rows() {
                self.fill(text.rows);
            }
        } else {
            self.start_text(window, cx);
        }
        cx.notify();
    }

    fn start_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.removal = None;
        let rows = self.table_rows();
        let written = text_form::as_text(&rows);
        let lines = count_lines(&written);
        let state = cx.new(|cx| {
            TextareaState::new(window, cx)
                .indent_with_tab(false)
                .default_value(written)
        });
        let typing = cx.subscribe(&state, |table, state, event, cx| match event {
            InputEvent::Change => {
                let typed = state.read(cx).value();
                if let Some(text) = &mut table.text {
                    text.way_out.close();
                    let read = text_form::with_text(&text.opened, &typed);
                    text.rows = read.rows;
                    text.matched = read.matched;
                    text.lines = count_lines(&typed);
                }
                cx.emit(KeyValuesEvent::Changed);
            }
            InputEvent::PressEnter {
                secondary: true, ..
            } => cx.emit(KeyValuesEvent::EnterPressed { with_command: true }),
            InputEvent::Blur => {
                if let Some(text) = &table.text {
                    text.way_out.close();
                }
            }
            InputEvent::PressEnter { .. } | InputEvent::Focus => {}
        });
        self.text = Some(TextMode {
            state,
            opened: rows.clone(),
            matched: (0..rows.len()).map(Some).collect(),
            rows,
            lines,
            way_out: WayOut::new(cx),
            _typing: typing,
        });
    }

    fn table_rows(&self) -> Vec<KeyValue> {
        let filled = self.rows.len().saturating_sub(1);
        self.rows[..filled]
            .iter()
            .filter(|row| row.is_given_out())
            .map(|row| row.data.clone())
            .collect()
    }

    fn adopt_origins(&mut self, rows: &[KeyValue]) {
        if let Some(text) = &mut self.text {
            text.adopt_origins(rows);
            return;
        }
        let filled = self.rows.len() - 1;
        if let Some(Removal::Deleted { row, .. }) = &mut self.removal {
            row.data.origin = None;
        }
        let mut new = rows.iter();
        for row in &mut self.rows[..filled] {
            let new = row.is_given_out().then(|| new.next()).flatten();
            row.data.origin = new.and_then(|row| row.origin);
            if let Some(new) = new {
                row.data.extra.clone_from(&new.extra);
            }
        }
    }

    fn fill(&mut self, rows: Vec<KeyValue>) {
        self.rows.clear();
        self.insert(0, rows);
        let blank = Row::new(self.new_id(), KeyValue::default());
        self.rows.push(blank);
        self.removal = None;
        self.reach = Reach::default();
    }

    fn refill(&mut self, rows: Vec<KeyValue>) {
        let filled = self.rows.len() - 1;
        let is_as_long = filled == rows.len();
        let mut before = std::mem::take(&mut self.rows);
        self.fill(rows);
        if !is_as_long {
            return;
        }
        for (new, old) in self.rows.iter_mut().zip(&mut before) {
            new.take_put_aside(old);
        }
    }

    fn new_id(&mut self) -> RowId {
        let row = self.next_id;
        self.next_id += 1;
        RowId {
            table: self.serial,
            row,
        }
    }

    fn insert(&mut self, at: usize, rows: Vec<KeyValue>) {
        let rows: Vec<Row> = rows
            .into_iter()
            .map(|data| Row::new(self.new_id(), data))
            .collect();
        self.rows.splice(at..at, rows);
    }

    fn grow(&mut self) {
        let needs_a_row = self.rows.last().is_none_or(|row| !row.data.is_blank());
        if needs_a_row {
            let blank = Row::new(self.new_id(), KeyValue::default());
            self.rows.push(blank);
        }
    }

    fn index_of(&self, id: RowId) -> Option<usize> {
        self.rows.iter().position(|row| row.id == id)
    }

    fn row_mut(&mut self, id: RowId) -> Option<&mut Row> {
        self.rows.iter_mut().find(|row| row.id == id)
    }

    fn changed(&mut self, cx: &mut Context<Self>) {
        self.removal = None;
        cx.emit(KeyValuesEvent::Changed);
        cx.notify();
    }
}
