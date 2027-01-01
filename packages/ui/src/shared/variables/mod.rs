mod cells;
mod editing;
mod menu;

use std::collections::HashMap;
use std::time::Duration;

use gpui_kit::{Context, Task, UniformListScrollHandle};
use pirap_application::session::EditPlace;
use pirap_components::Reach;
use pirap_domain::{DocPath, SecretValue, VarName, WorkspaceRoot};

use crate::screens::environment::model::{Shown, VariableRow};

pub use cells::{
    HIDDEN_VALUE, ROW_OF_A_VARIABLE, ShowsVariables, ValueLook, code_text, marked, secret_label,
    this_mac_label, with_space_after,
};
pub use editing::{Cell, Editing, EditsVariables, Unfinished};
pub use menu::{
    Entry, MenuEntries, OpenMenu, OpensMenus, VariableAction, act_on_a_variable, entries_of_a_row,
};

pub const COPIED_FOR: Duration = Duration::from_secs(2);

#[derive(Debug, Clone, Copy)]
pub struct Variables<'a> {
    pub document: Option<&'a DocPath>,
    pub place: Option<&'a EditPlace>,
    pub rows: &'a [VariableRow],
    pub is_loading: bool,
    pub is_read_only: bool,
}

#[derive(Default)]
pub struct VariableTable {
    editing: Option<Editing>,
    finished: Option<Editing>,
    added: Option<VarName>,
    away: Vec<Editing>,
    waiting: HashMap<WorkspaceRoot, Vec<Editing>>,
    copied: Option<(VarName, bool)>,
    copied_until: Option<Task<()>>,
    scroll: UniformListScrollHandle,
    reach: Reach,
    visit: usize,
}

impl VariableTable {
    pub fn show_another_document(&mut self) {
        self.visit += 1;
        self.added = None;
        self.scroll = UniformListScrollHandle::new();
        self.reach = Reach::default();
    }

    pub fn is_at_rest(&self) -> bool {
        self.editing.is_none()
    }

    pub fn visit(&self) -> usize {
        self.visit
    }

    pub fn scroll(&self) -> &UniformListScrollHandle {
        &self.scroll
    }

    pub fn reach(&self) -> &Reach {
        &self.reach
    }
}

fn hide_what_is_revealed(rows: &mut [VariableRow]) {
    for row in rows {
        if matches!(row.value, Shown::Revealed(_)) {
            row.value = Shown::Hidden;
        }
    }
}

pub trait AnswersVariables: EditsVariables {
    fn reveal(
        &mut self,
        document: &DocPath,
        name: &VarName,
        value: SecretValue,
        visit: usize,
        cx: &mut Context<Self>,
    ) {
        let is_same_visit =
            self.table().visit == visit && self.variables().document == Some(document);
        let mut rows = self.rows_of_variables().iter_mut();
        let row = rows.find(|row| row.name == *name);
        if let Some(row) = row.filter(|_| is_same_visit) {
            row.value = Shown::Revealed(value);
            cx.notify();
        }
    }

    fn copied(&mut self, name: VarName, is_done: bool, cx: &mut Context<Self>) {
        let until = cx.spawn(async move |screen, cx| {
            cx.background_executor().timer(COPIED_FOR).await;
            let _ = screen.update(cx, |screen, cx| {
                screen.table_mut().copied = None;
                cx.notify();
            });
        });
        let table = self.table_mut();
        (table.copied, table.copied_until) = (Some((name, is_done)), Some(until));
        cx.notify();
    }
}

impl<Screen: EditsVariables> AnswersVariables for Screen {}
