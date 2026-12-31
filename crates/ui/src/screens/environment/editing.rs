use gpui_kit::component::input::{InputEvent, InputState, TextareaState};
use gpui_kit::prelude::*;
use gpui_kit::{Context, Entity, Focusable as _, KeyDownEvent, Subscription, Window};
use pirap_application::session::EditPlace;
use pirap_domain::{DocPath, SecretValue, VarName};

use super::EnvironmentScreen;
use crate::model::{
    Change, Command, Edit, EnvironmentModel, NewVariable, Shown, VariableEdit, VariableKind,
};
use crate::parts::EnterKey;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Cell {
    Name(VarName),
    Value(VarName),
    New,
}

pub(super) struct Editing {
    document: DocPath,
    place: Option<EditPlace>,
    cell: Cell,
    is_secret: bool,
    names: Vec<VarName>,
    before: (String, String),
    pub name: Entity<InputState>,
    pub value: Entity<TextareaState>,
    pub is_wrong: bool,
    _typing: [Subscription; 2],
}

pub(super) struct Unfinished;

impl Editing {
    fn typed(&self, cx: &gpui_kit::App) -> (String, String) {
        let name = self.name.read(cx).value().trim().to_owned();
        (name, self.value.read(cx).value().to_string())
    }

    fn is_changed(&self, cx: &gpui_kit::App) -> bool {
        self.typed(cx) != self.before
    }

    fn is_at_home(&self, model: &EnvironmentModel) -> bool {
        let branch = |place: &Option<EditPlace>| place.as_ref().map(|place| place.branch().clone());
        model.shown.as_ref() == Some(&self.document) && branch(&self.place) == branch(&model.place)
    }

    fn row(&self) -> Option<&VarName> {
        match &self.cell {
            Cell::Name(name) | Cell::Value(name) => Some(name),
            Cell::New => None,
        }
    }

    fn result(&self, has_lost_its_row: bool, cx: &gpui_kit::App) -> Result<Edit, Unfinished> {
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
            Cell::Value(name) if has_lost_its_row => Change::Restore {
                variable: NewVariable {
                    name: name.clone(),
                    value,
                },
                is_secret: self.is_secret,
            },
            Cell::Value(name) => Change::Variable {
                name: name.clone(),
                edit: VariableEdit::Value(value),
            },
            Cell::New => Change::Add(NewVariable {
                name: free_name()?,
                value,
            }),
        };
        Ok(Edit {
            document: self.document.clone(),
            place: self.place.clone(),
            change,
        })
    }
}

impl EnvironmentScreen {
    pub(super) fn edited(&self, cell: &Cell) -> Option<&Editing> {
        self.editing
            .as_ref()
            .filter(|editing| editing.cell == *cell)
    }

    pub(super) fn has_typed_text(&self, cx: &gpui_kit::App) -> bool {
        self.editing
            .as_ref()
            .is_some_and(|editing| editing.is_changed(cx))
    }

    pub(super) fn start_edit(
        &mut self,
        document: DocPath,
        cell: Cell,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.finish_or_stay(window, cx) {
            return;
        }
        let row = match &cell {
            Cell::Name(name) | Cell::Value(name) => {
                let mut rows = self.model.rows.iter();
                rows.find(|row| row.name == *name)
            }
            Cell::New => None,
        };
        let name = match &cell {
            Cell::Name(name) => name.to_string(),
            Cell::Value(_) | Cell::New => String::new(),
        };
        let value = match (&cell, row.map(|row| &row.value)) {
            (Cell::Value(_), Some(Shown::Plain(value))) => value.to_string(),
            (Cell::Value(_), Some(Shown::Revealed(value))) => value.expose().to_owned(),
            _ => String::new(),
        };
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
            place: self.model.place.clone(),
            cell,
            is_secret,
            names: self.model.rows.iter().map(|row| row.name.clone()).collect(),
            before: Default::default(),
            name,
            value,
            is_wrong: false,
            _typing: typing,
        };
        editing.before = editing.typed(cx);
        self.editing = Some(editing);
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
                if let Some(editing) = &mut self.editing {
                    editing.is_wrong = false;
                    cx.notify();
                }
            }
            InputEvent::Blur => cx.on_next_frame(window, |screen, window, cx| {
                let is_inside = screen.editing.as_ref().is_some_and(|editing| {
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
        let Some(editing) = &self.editing else {
            return;
        };
        match editing.cell {
            Cell::Value(_) => editing.value.update(cx, |text, cx| text.focus(window, cx)),
            Cell::Name(_) | Cell::New => {
                editing.name.update(cx, |input, cx| input.focus(window, cx));
            }
        }
    }

    pub(super) fn finish_or_stay(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let is_finished = self.finish_edit(cx).is_ok();
        if !is_finished {
            self.focus_the_edit(window, cx);
        }
        is_finished
    }

    pub(super) fn finish_edit(&mut self, cx: &mut Context<Self>) -> Result<(), Unfinished> {
        if let Some(edit) = self.finished_edit(false, cx)? {
            self.outbox.send(Command::Edit(edit), cx);
        }
        Ok(())
    }

    fn finished_edit(
        &mut self,
        has_lost_its_row: bool,
        cx: &mut Context<Self>,
    ) -> Result<Option<Edit>, Unfinished> {
        let Some(mut editing) = self.editing.take() else {
            return Ok(None);
        };
        cx.notify();
        if !editing.is_changed(cx) {
            return Ok(None);
        }
        let edit = editing.result(has_lost_its_row, cx);
        editing.is_wrong = edit.is_err();
        if edit.is_ok() {
            self.finished = Some(editing);
        } else {
            self.editing = Some(editing);
        }
        edit.map(Some)
    }

    pub fn last_edit(&mut self, cx: &mut Context<Self>) -> Option<Edit> {
        self.finished_edit(false, cx).ok().flatten()
    }

    pub fn edit_is_kept(&mut self) {
        self.finished = None;
    }

    pub fn edit_is_refused(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(mut editing) = self.finished.take() else {
            return;
        };
        editing.is_wrong = true;
        if self.editing.is_none() && editing.is_at_home(&self.model) {
            self.editing = Some(editing);
            self.focus_the_edit(window, cx);
        } else {
            self.away.push(editing);
        }
        cx.notify();
    }

    pub(super) fn finish_what_the_new_model_ends(
        &mut self,
        model: &EnvironmentModel,
        cx: &mut Context<Self>,
    ) {
        let Some(editing) = &self.editing else {
            return;
        };
        let has_moved = !editing.is_at_home(model);
        let has_its_row = |name: &VarName| model.rows.iter().any(|row| row.name == *name);
        let has_lost_its_row =
            !has_moved && !model.is_loading && !editing.row().is_none_or(has_its_row);
        if has_moved || has_lost_its_row {
            match self.finished_edit(has_lost_its_row, cx) {
                Ok(Some(edit)) => self.outbox.send(Command::Edit(edit), cx),
                Ok(None) => {}
                Err(Unfinished) => self.away.extend(self.editing.take()),
            }
        }
    }

    pub(super) fn open_what_waited(&mut self) {
        let mut away = self.away.iter();
        if self.editing.is_none()
            && let Some(index) = away.position(|editing| editing.is_at_home(&self.model))
        {
            self.editing = Some(self.away.remove(index));
        }
    }

    pub(super) fn leave_edit(
        &mut self,
        event: &KeyDownEvent,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if event.keystroke.key == "escape" && self.editing.take().is_some() {
            cx.stop_propagation();
            cx.notify();
        }
    }
}
