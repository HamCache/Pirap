use gpui_kit::{Context, Window};
use pirap_components::{MenuTone, PopupSide};
use pirap_domain::{DocPath, VarName};
use pirap_text::Msg;

use super::{EnvironmentScreen, NameFor};
use crate::screens::environment::model::Access;
use crate::shared::Command;
#[cfg(any(feature = "dev", debug_assertions))]
use crate::shared::variables::{Cell, EditsVariables as _};
use crate::shared::variables::{
    Entry, MenuEntries, OpenMenu, OpensMenus, VariableAction, act_on_a_variable, entries_of_a_row,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MenuOf {
    Variable(VarName),
    Environment(DocPath),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    OfAVariable(VariableAction),
    Rename,
    Duplicate,
    Delete,
}

impl EnvironmentScreen {
    fn entries_of_an_environment(&self, document: &DocPath) -> Option<MenuEntries<Action>> {
        let mut items = self.model.items.iter();
        let item = items.find(|item| item.path == *document)?;
        let (is_closed, is_unreadable) = (
            item.access != Access::Free,
            item.access == Access::Unreadable,
        );
        let entry = |action, id, title, is_disabled| Entry {
            action,
            id,
            title,
            about: None,
            tone: if action == Action::Delete {
                MenuTone::Danger
            } else {
                MenuTone::Plain
            },
            is_disabled,
        };
        Some(MenuEntries {
            name: item.title.clone(),
            note: match item.access {
                Access::Free => None,
                Access::NewerDraft => Some(Msg::MenuNewerDraft),
                Access::Unreadable => Some(Msg::MenuUnreadable),
            },
            entries: vec![
                entry(
                    Action::Rename,
                    "menu-rename-environment",
                    Msg::MenuRename,
                    is_closed,
                ),
                entry(
                    Action::Duplicate,
                    "menu-duplicate",
                    Msg::MenuDuplicate,
                    is_unreadable,
                ),
                entry(Action::Delete, "menu-delete", Msg::MenuDelete, is_closed),
            ],
        })
    }

    #[cfg(any(feature = "dev", debug_assertions))]
    pub fn show_state(&mut self, state: &str, window: &mut Window, cx: &mut Context<Self>) {
        let row = |index: usize| {
            let row = self.model.rows.get(index);
            row.map(|row| MenuOf::Variable(row.name.clone()))
        };
        let menu = match state {
            "row-menu" => row(0),
            "row-menu-secret" => row(3),
            "row-menu-local" => row(1),
            "env-menu" => self.model.shown.clone().map(MenuOf::Environment),
            _ => None,
        };
        let naming = self.model.shown.clone().and_then(|shown| match state {
            "rename" => Some(NameFor::Rename(shown)),
            "duplicate" => Some(NameFor::Copy(shown)),
            _ => None,
        });
        if let Some(menu) = menu {
            self.open_menu(menu, window, cx);
        }
        if let Some(naming) = naming {
            self.start_naming(naming, window, cx);
        }
        let value = (state == "lines").then(|| self.model.rows.get(2)).flatten();
        if let Some((shown, row)) = self.model.shown.clone().zip(value) {
            let cell = Cell::Value(row.name.clone());
            self.start_edit(shown, cell, window, cx);
        }
    }
}

impl OpensMenus for EnvironmentScreen {
    type Of = MenuOf;
    type Action = Action;

    fn opened_menu(&self) -> Option<&OpenMenu<MenuOf>> {
        self.menu.as_ref()
    }

    fn open_menu_mut(&mut self) -> &mut Option<OpenMenu<MenuOf>> {
        &mut self.menu
    }

    fn is_loading(&self) -> bool {
        self.model.is_loading
    }

    fn side(of: &MenuOf) -> PopupSide {
        match of {
            MenuOf::Variable(_) => PopupSide::Right,
            MenuOf::Environment(_) => PopupSide::Left,
        }
    }

    fn entries(&self, of: &MenuOf) -> Option<MenuEntries<Action>> {
        match of {
            MenuOf::Variable(name) => entries_of_a_row(self, name, Action::OfAVariable),
            MenuOf::Environment(document) => self.entries_of_an_environment(document),
        }
    }

    fn act(&mut self, of: &MenuOf, action: Action, window: &mut Window, cx: &mut Context<Self>) {
        match (of, action) {
            (MenuOf::Variable(name), Action::OfAVariable(action)) => {
                act_on_a_variable(self, name, action, window, cx);
            }
            (MenuOf::Environment(document), Action::Rename) => {
                self.start_naming(NameFor::Rename(document.clone()), window, cx);
            }
            (MenuOf::Environment(document), Action::Duplicate) => {
                self.start_naming(NameFor::Copy(document.clone()), window, cx);
            }
            (MenuOf::Environment(document), Action::Delete) => {
                self.outbox.send(Command::AskToDelete(document.clone()), cx);
            }
            (MenuOf::Variable(_), Action::Rename | Action::Duplicate | Action::Delete)
            | (MenuOf::Environment(_), Action::OfAVariable(_)) => {}
        }
    }
}
