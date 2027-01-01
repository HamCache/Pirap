use std::rc::Rc;

use gpui_kit::prelude::*;
use gpui_kit::{Context, Entity, Focusable as _, Subscription, Window};

use super::{KeyValue, KeyValues, KeyValuesEvent, Removal, RowId, RowValue, text_form};
use crate::{VariableEvent, VariableText};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Column {
    Key,
    Value,
    Description,
    ContentType,
}

const COLUMNS: [Column; 4] = [
    Column::Key,
    Column::Value,
    Column::Description,
    Column::ContentType,
];

pub(super) struct Cells {
    pub(super) texts: [Entity<VariableText>; 4],
    _typing: [Subscription; 4],
}

impl Cells {
    pub(super) fn text(&self, column: Column) -> &Entity<VariableText> {
        &self.texts[column as usize]
    }
}

pub(super) struct Row {
    pub(super) id: RowId,
    pub(super) data: KeyValue,
    pub(super) cells: Option<Rc<Cells>>,
    pub(super) put_aside: Option<RowValue>,
    was_given_blank: bool,
}

impl Row {
    pub(super) fn new(id: RowId, data: KeyValue) -> Self {
        Self {
            was_given_blank: data.origin.is_some() && data.is_blank(),
            id,
            data,
            cells: None,
            put_aside: None,
        }
    }

    pub(super) fn take_put_aside(&mut self, old: &mut Self) {
        let is_of_the_same_kind =
            std::mem::discriminant(&self.data.value) == std::mem::discriminant(&old.data.value);
        if self.data.key == old.data.key && is_of_the_same_kind {
            self.put_aside = old.put_aside.take();
        }
    }

    pub(super) fn is_given_out(&self) -> bool {
        self.was_given_blank || !self.data.is_blank()
    }

    fn content(&self, column: Column) -> &str {
        match column {
            Column::Key => &self.data.key,
            Column::Value => match &self.data.value {
                RowValue::Text(text) => text,
                RowValue::Attached(_) => "",
            },
            Column::Description => &self.data.description,
            Column::ContentType => &self.data.content_type,
        }
    }

    fn write(&mut self, column: Column, text: String) {
        match column {
            Column::Key => self.data.key = text,
            Column::Value => self.data.value = RowValue::Text(text),
            Column::Description => self.data.description = text,
            Column::ContentType => self.data.content_type = text,
        }
    }
}

impl KeyValues {
    pub(super) fn cells(
        &mut self,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Rc<Cells> {
        if let Some(cells) = &self.rows[index].cells {
            return cells.clone();
        }
        let id = self.rows[index].id;
        let texts = COLUMNS.map(|column| {
            let content = self.rows[index].content(column).to_owned();
            cx.new(|cx| match column {
                Column::Key | Column::Value => VariableText::new(content, window, cx),
                Column::Description | Column::ContentType => {
                    VariableText::without_variables(content, window, cx)
                }
            })
        });
        let typing = [0, 1, 2, 3].map(|at| {
            let column = COLUMNS[at];
            cx.subscribe(&texts[at], move |table, text, event: &VariableEvent, cx| {
                table.hear(id, column, &text, event, cx);
            })
        });
        let cells = Rc::new(Cells {
            texts,
            _typing: typing,
        });
        self.rows[index].cells = Some(cells.clone());
        cells
    }

    fn hear(
        &mut self,
        id: RowId,
        column: Column,
        text: &Entity<VariableText>,
        event: &VariableEvent,
        cx: &mut Context<Self>,
    ) {
        match event {
            VariableEvent::Changed => {
                let typed = text.read(cx).text(cx).to_string();
                let Some(row) = self.row_mut(id) else { return };
                row.write(column, typed);
                self.grow();
                if let Some(index) = self.index_of(id) {
                    self.scroll
                        .scroll_to_item(index, gpui_kit::ScrollStrategy::Nearest);
                }
                self.changed(cx);
            }
            VariableEvent::EnterPressed { with_command } => {
                cx.emit(KeyValuesEvent::EnterPressed {
                    with_command: *with_command,
                });
            }
            VariableEvent::Pointed(_)
            | VariableEvent::Reached(_)
            | VariableEvent::Entered(_)
            | VariableEvent::Focused
            | VariableEvent::Blurred => cx.emit(KeyValuesEvent::Variable {
                text: text.clone(),
                event: event.clone(),
            }),
        }
    }

    pub(super) fn turn(&mut self, id: RowId, is_on: bool, cx: &mut Context<Self>) {
        if let Some(row) = self.row_mut(id) {
            row.data.is_on = is_on;
            self.changed(cx);
        }
    }

    pub(super) fn attach(&mut self, id: RowId, is_attached: bool, cx: &mut Context<Self>) {
        if self.is_disabled {
            return;
        }
        let Some(row) = self.row_mut(id) else { return };
        if matches!(row.data.value, RowValue::Attached(_)) == is_attached {
            return;
        }
        let other = row.put_aside.take().unwrap_or(if is_attached {
            RowValue::Attached(None)
        } else {
            RowValue::default()
        });
        row.put_aside = Some(std::mem::replace(&mut row.data.value, other));
        let is_stale = !is_attached
            && row.cells.as_ref().is_some_and(|cells| {
                let shown = cells.text(Column::Value).read(cx).text(cx);
                shown.as_ref() != row.content(Column::Value)
            });
        if is_stale {
            row.cells = None;
        }
        self.grow();
        self.changed(cx);
    }

    pub(super) fn delete(&mut self, id: RowId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(index) = self.index_of(id) else {
            return;
        };
        let row = Box::new(self.rows.remove(index));
        self.grow();
        self.focus_key(index.min(self.rows.len() - 1), window, cx);
        self.changed(cx);
        self.removal = Some(Removal::Deleted { at: index, row });
    }

    fn focus_key(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let cells = self.cells(index, window, cx);
        let key = cells.text(Column::Key).read(cx).focus_handle(cx);
        key.focus(window, cx);
        self.scroll
            .scroll_to_item(index, gpui_kit::ScrollStrategy::Nearest);
    }

    pub fn focus_description(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        if index >= self.rows.len() {
            return;
        }
        let cells = self.cells(index, window, cx);
        let description = cells.text(Column::Description).read(cx).focus_handle(cx);
        description.focus(window, cx);
        self.scroll
            .scroll_to_item(index, gpui_kit::ScrollStrategy::Nearest);
    }

    pub(super) fn undo_removal(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.is_disabled {
            return false;
        }
        let index = match self.removal.take() {
            None => return false,
            Some(Removal::Deleted { at, row }) => {
                let at = at.min(self.rows.len() - 1);
                self.rows.insert(at, *row);
                at
            }
            Some(Removal::Pasted { first, count }) => {
                let Some(at) = self.index_of(first) else {
                    return false;
                };
                self.rows.drain(at..at + count);
                at.saturating_sub(1)
            }
        };
        self.focus_key(index, window, cx);
        self.changed(cx);
        true
    }

    pub(super) fn move_row(&mut self, id: RowId, down: bool, cx: &mut Context<Self>) -> bool {
        if self.is_disabled {
            return false;
        }
        let Some(index) = self.index_of(id) else {
            return false;
        };
        let filled = self.rows.len() - 1;
        let target = if down {
            index + 1
        } else {
            index.wrapping_sub(1)
        };
        if index >= filled || target >= filled {
            return false;
        }
        self.rows.swap(index, target);
        self.scroll
            .scroll_to_item(target, gpui_kit::ScrollStrategy::Nearest);
        self.changed(cx);
        true
    }

    pub(super) fn paste_rows(
        &mut self,
        id: RowId,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let pasted = text_form::pasted(text);
        let Some(index) = self.index_of(id).filter(|_| pasted.len() > 1) else {
            return false;
        };
        let is_new = index + 1 == self.rows.len();
        let at = if is_new { index } else { index + 1 };
        let count = pasted.len();
        self.insert(at, pasted);
        let first = self.rows[at].id;
        self.focus_key(at + count - 1, window, cx);
        self.changed(cx);
        self.removal = Some(Removal::Pasted { first, count });
        true
    }
}
