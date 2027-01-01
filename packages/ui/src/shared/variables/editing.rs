use gpui_kit::component::input::{InputEvent, InputState, TextareaState};
use gpui_kit::prelude::*;
use gpui_kit::{
    App, Context, Entity, Focusable as _, KeyDownEvent, ScrollStrategy, Subscription, Window,
};
use pirap_application::session::{EditPlace, WorkspaceSession};
use pirap_components::EnterKey;
use pirap_domain::{DocPath, SecretValue, VarName, WorkspaceRoot};

use super::{VariableTable, Variables, hide_what_is_revealed};
use crate::screens::environment::model::{
    Change, Edit, NewVariable, Shown, VariableEdit, VariableKind, VariableRow,
};
use crate::shared::{Command, Outbox};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Cell {
    Name(VarName),
    Value(VarName),
    New,
}

pub struct Editing {
    document: DocPath,
    place: Option<EditPlace>,
    cell: Cell,
    removed: Option<VarName>,
    is_secret: bool,
    names: Vec<VarName>,
    before: (String, String),
    pub name: Entity<InputState>,
    pub value: Entity<TextareaState>,
    pub is_wrong: bool,
    _typing: [Subscription; 2],
}

pub struct Unfinished;

impl VariableTable {
    pub fn follow_the_moves(&mut self, session: &WorkspaceSession) {
        let open = self.editing.iter_mut().chain(&mut self.finished);
        for editing in open.chain(&mut self.away) {
            let place = editing.place.as_ref();
            if let Some(moved) = place.and_then(|place| place.after_the_moves_of(session)) {
                editing.document = moved.path().clone();
                editing.place = Some(moved);
            }
        }
    }
}

fn names_in(rows: &[VariableRow]) -> Vec<VarName> {
    rows.iter().map(|row| row.name.clone()).collect()
}

fn known_text(shown: &Shown) -> Option<String> {
    match shown {
        Shown::Plain(value) => Some(value.to_string()),
        Shown::Revealed(value) => Some(value.expose().to_owned()),
        Shown::Hidden | Shown::Missing => None,
    }
}

impl Editing {
    fn typed(&self, cx: &App) -> (String, String) {
        let name = self.name.read(cx).value().trim().to_owned();
        (name, self.value.read(cx).value().to_string())
    }

    fn is_changed(&self, cx: &App) -> bool {
        self.typed(cx) != self.before
    }

    fn is_at_home(&self, shown: Variables<'_>) -> bool {
        let branch = |place: Option<&EditPlace>| place.map(|place| place.branch().clone());
        shown.document == Some(&self.document) && branch(self.place.as_ref()) == branch(shown.place)
    }

    fn row(&self) -> Option<&VarName> {
        match &self.cell {
            Cell::Name(name) | Cell::Value(name) => Some(name),
            Cell::New => None,
        }
    }

    fn become_a_new_row(
        &mut self,
        before: &[VariableRow],
        after: &[VariableRow],
        window: &mut Window,
        cx: &mut App,
    ) {
        let removed = match &self.cell {
            Cell::Value(name) => {
                let typed = name.to_string();
                self.name
                    .update(cx, |input, cx| input.set_value(typed, window, cx));
                name.clone()
            }
            Cell::Name(name) => {
                let mut rows = before.iter();
                let row = rows.find(|row| row.name == *name);
                if let Some(value) = row.and_then(|row| known_text(&row.value)) {
                    self.value
                        .update(cx, |text, cx| text.set_value(value, window, cx));
                }
                name.clone()
            }
            Cell::New => return,
        };
        self.cell = Cell::New;
        self.removed = Some(removed);
        self.names = names_in(after);
    }

    fn result(&self, cx: &App) -> Result<Edit, Unfinished> {
        let (typed_name, typed_value) = self.typed(cx);
        let value = SecretValue::new(typed_value);
        let free_name = || {
            let name = VarName::parse(&typed_name).map_err(|_| Unfinished)?;
            let is_free = !self.names.contains(&name);
            is_free.then_some(name).ok_or(Unfinished)
        };
        let change = match &self.cell {
            Cell::Name(name) => Change::Variable {
                name: name.clone(),
                edit: VariableEdit::Rename(free_name()?),
            },
            Cell::Value(name) => Change::Variable {
                name: name.clone(),
                edit: VariableEdit::Value(value),
            },
            Cell::New => {
                let name = free_name()?;
                let variable = NewVariable { name, value };
                match self.removed.clone() {
                    Some(removed) => Change::Restore {
                        removed,
                        variable,
                        is_secret: self.is_secret,
                    },
                    None => Change::Add(variable),
                }
            }
        };
        Ok(Edit {
            document: self.document.clone(),
            place: self.place.clone(),
            change,
        })
    }
}

pub trait EditsVariables: Sized + 'static {
    fn variables(&self) -> Variables<'_>;
    fn rows_of_variables(&mut self) -> &mut [VariableRow];
    fn table(&self) -> &VariableTable;
    fn table_mut(&mut self) -> &mut VariableTable;
    fn outbox(&self) -> &Outbox;

    fn edited(&self, cell: &Cell) -> Option<&Editing> {
        self.table()
            .editing
            .as_ref()
            .filter(|editing| editing.cell == *cell)
    }

    fn has_typed_text(&self, cx: &App) -> bool {
        self.table()
            .editing
            .as_ref()
            .is_some_and(|editing| editing.is_changed(cx))
    }

    fn start_edit(
        &mut self,
        document: DocPath,
        cell: Cell,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.finish_or_stay(window, cx) {
            return;
        }
        let index = match &cell {
            Cell::Name(name) | Cell::Value(name) => {
                let mut rows = self.variables().rows.iter();
                rows.position(|row| row.name == *name)
            }
            Cell::New => None,
        };
        let row = index.and_then(|index| self.variables().rows.get(index));
        let name = match &cell {
            Cell::Name(name) => name.to_string(),
            Cell::Value(_) | Cell::New => String::new(),
        };
        let value = match &cell {
            Cell::Value(_) => row.and_then(|row| known_text(&row.value)),
            Cell::Name(_) | Cell::New => None,
        };
        let value = value.unwrap_or_default();
        let is_secret = row.is_some_and(|row| row.kind == VariableKind::Secret);
        let name = cx.new(|cx| InputState::new(window, cx).default_value(name));
        let value = cx.new(|cx| EnterKey::Finishes.text(value, window, cx));
        let typing = [
            cx.subscribe_in(&name, window, |screen, _, event, window, cx| {
                let is_done = matches!(event, InputEvent::PressEnter { .. });
                screen.on_typing(event, is_done, window, cx);
            }),
            cx.subscribe_in(&value, window, |screen, text, event, window, cx| {
                let is_done = EnterKey::Finishes.finishes(event, text.read(cx));
                screen.on_typing(event, is_done, window, cx);
            }),
        ];
        let mut editing = Editing {
            document,
            place: self.variables().place.cloned(),
            cell,
            removed: None,
            is_secret,
            names: names_in(self.variables().rows),
            before: Default::default(),
            name,
            value,
            is_wrong: false,
            _typing: typing,
        };
        editing.before = editing.typed(cx);
        self.table_mut().editing = Some(editing);
        if let Some(index) = index {
            self.table()
                .scroll
                .scroll_to_item(index, ScrollStrategy::Nearest);
        }
        self.focus_the_edit(window, cx);
        cx.notify();
    }

    fn on_typing(
        &mut self,
        event: &InputEvent,
        is_done: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            InputEvent::PressEnter { .. } => {
                if is_done {
                    self.finish_or_stay(window, cx);
                }
            }
            InputEvent::Change => {
                if let Some(editing) = &mut self.table_mut().editing {
                    editing.is_wrong = false;
                    cx.notify();
                }
            }
            InputEvent::Blur => cx.on_next_frame(window, |screen, window, cx| {
                let is_inside = screen.table().editing.as_ref().is_some_and(|editing| {
                    let handles = [
                        editing.name.focus_handle(cx),
                        editing.value.focus_handle(cx),
                    ];
                    handles.iter().any(|handle| handle.is_focused(window))
                });
                if !is_inside {
                    let _ = screen.finish_edit(cx);
                }
            }),
            InputEvent::Focus => {}
        }
    }

    fn focus_the_edit(&self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(editing) = &self.table().editing else {
            return;
        };
        match editing.cell {
            Cell::Value(_) => editing.value.update(cx, |text, cx| text.focus(window, cx)),
            Cell::Name(_) | Cell::New => {
                editing.name.update(cx, |input, cx| input.focus(window, cx));
            }
        }
    }

    fn finish_or_stay(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let is_finished = self.finish_edit(cx).is_ok();
        if !is_finished {
            self.focus_the_edit(window, cx);
        }
        is_finished
    }

    fn finish_edit(&mut self, cx: &mut Context<Self>) -> Result<(), Unfinished> {
        if let Some(edit) = self.finished_edit(cx)? {
            self.outbox().send(Command::Edit(edit), cx);
        }
        Ok(())
    }

    fn finished_edit(&mut self, cx: &mut Context<Self>) -> Result<Option<Edit>, Unfinished> {
        let Some(mut editing) = self.table_mut().editing.take() else {
            return Ok(None);
        };
        cx.notify();
        if !editing.is_changed(cx) {
            return Ok(None);
        }
        let edit = editing.result(cx);
        editing.is_wrong = edit.is_err();
        if let Ok(edit) = &edit {
            self.table_mut().added = match &edit.change {
                Change::Add(variable) | Change::Restore { variable, .. } => {
                    Some(variable.name.clone())
                }
                _ => None,
            };
            self.table_mut().finished = Some(editing);
        } else {
            self.table_mut().editing = Some(editing);
        }
        edit.map(Some)
    }

    fn last_edit(&mut self, cx: &mut Context<Self>) -> Option<Edit> {
        self.finished_edit(cx).ok().flatten()
    }

    fn edit_is_kept(&mut self) {
        self.table_mut().finished = None;
    }

    fn edit_waits(&mut self) {
        if let Some(mut editing) = self.table_mut().finished.take() {
            editing.is_wrong = true;
            self.table_mut().away.push(editing);
        }
    }

    fn text_without_a_name(&self) -> Option<&DocPath> {
        let table = self.table();
        let elsewhere = table.waiting.values().flatten();
        let mut typed = table.editing.iter().chain(&table.away).chain(elsewhere);
        typed.next().map(|editing| &editing.document)
    }

    fn has_unfinished_text_of(&self, document: &DocPath) -> bool {
        let table = self.table();
        let mut typed = table.editing.iter().chain(&table.away);
        typed.any(|editing| editing.document == *document && editing.is_at_home(self.variables()))
    }

    fn edit_is_refused(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(mut editing) = self.table_mut().finished.take() else {
            return;
        };
        self.table_mut().added = None;
        editing.is_wrong = true;
        if self.table().editing.is_none() && editing.is_at_home(self.variables()) {
            self.table_mut().editing = Some(editing);
            self.focus_the_edit(window, cx);
        } else {
            self.table_mut().away.push(editing);
        }
        cx.notify();
    }

    fn show_what_was_added(&mut self, rows: &[VariableRow]) {
        let table = self.table_mut();
        let added = table.added.as_ref();
        let Some(index) = added.and_then(|name| rows.iter().position(|row| row.name == *name))
        else {
            return;
        };
        table.added = None;
        let open_row = table.editing.as_ref().and_then(Editing::row);
        if open_row.is_none() {
            table.scroll.scroll_to_item(index, ScrollStrategy::Nearest);
        }
    }

    fn finish_what_the_new_rows_end(
        &mut self,
        new: Variables<'_>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.show_what_was_added(new.rows);
        let Some(mut editing) = self.table_mut().editing.take() else {
            return;
        };
        let has_moved = !editing.is_at_home(new);
        let has_its_row = |name: &VarName| new.rows.iter().any(|row| row.name == *name);
        let has_lost_its_row =
            !has_moved && !new.is_loading && !editing.row().is_none_or(has_its_row);
        if has_lost_its_row && editing.is_changed(cx) {
            editing.become_a_new_row(self.variables().rows, new.rows, window, cx);
        }
        self.table_mut().editing = Some(editing);
        if has_moved || has_lost_its_row {
            match self.finished_edit(cx) {
                Ok(Some(edit)) => self.outbox().send(Command::Edit(edit), cx),
                Ok(None) => {}
                Err(Unfinished) => {
                    let table = self.table_mut();
                    table.away.extend(table.editing.take());
                }
            }
        }
    }

    fn open_what_waited(&mut self) {
        if self.table().editing.is_some() {
            return;
        }
        let mut away = self.table().away.iter();
        if let Some(index) = away.position(|editing| editing.is_at_home(self.variables())) {
            let table = self.table_mut();
            table.editing = Some(table.away.remove(index));
        }
    }

    fn enter_variables(&mut self, before: Option<&WorkspaceRoot>, root: &WorkspaceRoot) {
        let table = self.table_mut();
        table.finished = None;
        table.away.extend(table.editing.take());
        let typed = std::mem::take(&mut table.away);
        if let Some(before) = before {
            table.waiting.insert(before.clone(), typed);
        }
        table.away = table.waiting.remove(root).unwrap_or_default();
    }

    fn leave_variables(&mut self, cx: &mut Context<Self>) {
        let _ = self.finish_edit(cx);
        self.table_mut().visit += 1;
        hide_what_is_revealed(self.rows_of_variables());
        cx.notify();
    }

    fn leave_edit(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        if event.keystroke.key == "escape" && self.table_mut().editing.take().is_some() {
            cx.stop_propagation();
            cx.notify();
        }
    }
}
