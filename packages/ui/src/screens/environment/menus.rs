use gpui_kit::base::ElementExt as _;
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, Bounds, Context, ElementId, FocusHandle, Pixels, Point, SharedString, Size, Window,
    div,
};
use pirap_components::{ContextMenu, IconButton, MenuEvent, MenuItem, MenuTone, PopupSide};
use pirap_domain::{DocPath, VarName};
use pirap_icons::Icon;
use pirap_text::Msg;

use super::editing::Cell;
use super::{EnvironmentScreen, NameFor};
use crate::screens::environment::model::{Access, Change, Edit, VariableEdit, VariableKind};
use crate::shared::Command;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum MenuOf {
    Variable(VarName),
    Environment(DocPath),
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Place {
    Pointer(Point<Pixels>),
    Button(Option<Bounds<Pixels>>),
}

pub(super) struct OpenMenu {
    pub of: MenuOf,
    place: Place,
    highlighted: usize,
    focus: FocusHandle,
    before: Option<FocusHandle>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Action {
    Rename,
    Enable(bool),
    Label(bool),
    ForgetScriptValue,
    Remove,
    RenameEnvironment,
    Duplicate,
    Delete,
}

struct Entry {
    action: Action,
    is_disabled: bool,
}

impl Action {
    fn id(self) -> &'static str {
        match self {
            Self::Rename => "menu-rename",
            Self::Enable(true) => "menu-turn-on",
            Self::Enable(false) => "menu-turn-off",
            Self::Label(true) => "menu-label",
            Self::Label(false) => "menu-unlabel",
            Self::ForgetScriptValue => "menu-forget",
            Self::Remove => "menu-remove",
            Self::RenameEnvironment => "menu-rename-environment",
            Self::Duplicate => "menu-duplicate",
            Self::Delete => "menu-delete",
        }
    }

    fn words(self) -> (Msg, Option<Msg>) {
        match self {
            Self::Rename | Self::RenameEnvironment => (Msg::MenuRename, None),
            Self::Enable(true) => (Msg::MenuTurnOn, None),
            Self::Enable(false) => (Msg::MenuTurnOff, Some(Msg::MenuTurnOffAbout)),
            Self::Label(true) => (Msg::MenuLabel, Some(Msg::MenuLabelAbout)),
            Self::Label(false) => (Msg::MenuUnlabel, Some(Msg::MenuUnlabelAbout)),
            Self::ForgetScriptValue => (Msg::MenuForget, Some(Msg::MenuForgetAbout)),
            Self::Remove => (Msg::MenuDelete, Some(Msg::MenuRemoveAbout)),
            Self::Duplicate => (Msg::MenuDuplicate, None),
            Self::Delete => (Msg::MenuDelete, None),
        }
    }
}

impl EnvironmentScreen {
    fn entries(&self, of: &MenuOf) -> Option<(SharedString, Option<Msg>, Vec<Entry>)> {
        let open = |action| Entry {
            action,
            is_disabled: false,
        };
        match of {
            MenuOf::Variable(name) => {
                if self.model.is_read_only() {
                    return None;
                }
                let row = self.model.rows.iter().find(|row| row.name == *name)?;
                let mut entries = Vec::new();
                if row.is_in_the_file {
                    entries.extend([
                        open(Action::Rename),
                        open(Action::Enable(row.is_off)),
                        open(Action::Label(row.kind != VariableKind::Secret)),
                    ]);
                }
                if row.is_from_script {
                    entries.push(open(Action::ForgetScriptValue));
                }
                if row.is_in_the_file {
                    entries.push(open(Action::Remove));
                }
                Some((name.to_string().into(), None, entries))
            }
            MenuOf::Environment(document) => {
                let item = self
                    .model
                    .items
                    .iter()
                    .find(|item| item.path == *document)?;
                let entry = |action, is_disabled| Entry {
                    action,
                    is_disabled,
                };
                let (is_closed, is_unreadable) = (
                    item.access != Access::Free,
                    item.access == Access::Unreadable,
                );
                let note = match item.access {
                    Access::Free => None,
                    Access::NewerDraft => Some(Msg::MenuNewerDraft),
                    Access::Unreadable => Some(Msg::MenuUnreadable),
                };
                let entries = vec![
                    entry(Action::RenameEnvironment, is_closed),
                    entry(Action::Duplicate, is_unreadable),
                    entry(Action::Delete, is_closed),
                ];
                Some((item.title.clone(), note, entries))
            }
        }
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

    fn open_menu_in(
        &mut self,
        of: MenuOf,
        place: Place,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.close_menu(window, cx);
        let Some((_, _, entries)) = self.entries(&of) else {
            return;
        };
        let before = window.focused(cx);
        let focus = cx.focus_handle();
        if matches!(place, Place::Pointer(_)) {
            focus.focus(window, cx);
        }
        self.menu = Some(OpenMenu {
            of,
            place,
            highlighted: (entries.iter())
                .position(|entry| !entry.is_disabled)
                .unwrap_or(0),
            focus,
            before,
        });
        cx.notify();
    }

    pub(super) fn open_menu(&mut self, of: MenuOf, window: &mut Window, cx: &mut Context<Self>) {
        self.open_menu_in(of, Place::Button(None), window, cx);
    }

    pub(super) fn open_menu_at(
        &mut self,
        of: MenuOf,
        point: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_menu_in(of, Place::Pointer(point), window, cx);
    }

    fn close_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(menu) = self.menu.take() else {
            return;
        };
        if menu.focus.is_focused(window) {
            match menu.before {
                Some(before) => before.focus(window, cx),
                None => window.blur(cx),
            }
        }
        cx.notify();
    }

    pub(super) fn keep_menu_open(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let is_gone = |menu: &OpenMenu| self.model.is_loading || self.entries(&menu.of).is_none();
        if self.menu.as_ref().is_some_and(is_gone) {
            self.close_menu(window, cx);
        }
    }

    pub(super) fn more_button(
        &self,
        id: impl Into<ElementId>,
        of: &MenuOf,
        name: SharedString,
        is_disabled: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let menu = self.menu.as_ref().filter(|menu| menu.of == *of);
        let is_open = menu.is_some();
        let known = menu.and_then(|menu| match menu.place {
            Place::Button(bounds) => Some(bounds),
            Place::Pointer(_) => None,
        });
        let label = Msg::MenuOf {
            name: name.to_string(),
        };
        let is_small = matches!(of, MenuOf::Environment(_));
        let of = of.clone();
        let button = IconButton::new(id, Icon::More, label.text(cx))
            .map(|button| if is_small { button.small() } else { button })
            .disabled(is_disabled)
            .opens_a_menu(is_open)
            .on_click(cx.listener(move |screen, _, window, cx| {
                cx.stop_propagation();
                if is_open {
                    screen.close_menu(window, cx);
                } else {
                    screen.open_menu(of.clone(), window, cx);
                }
            }));
        let screen = cx.entity();
        div()
            .child(button)
            .when_some(known, |frame, known| {
                frame.on_prepaint(move |bounds, window, cx| {
                    if known == Some(bounds) {
                        return;
                    }
                    screen.update(cx, |screen, cx| {
                        let Some(menu) = &mut screen.menu else {
                            return;
                        };
                        menu.place = Place::Button(Some(bounds));
                        cx.notify();
                        if known.is_none() {
                            let focus = menu.focus.clone();
                            window.defer(cx, move |window, cx| focus.focus(window, cx));
                        }
                    });
                })
            })
            .into_any_element()
    }

    pub(super) fn menu(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let menu = self.menu.as_ref()?;
        let place = match menu.place {
            Place::Pointer(point) => (Bounds::new(point, Size::default()), PopupSide::Left),
            Place::Button(bounds) => {
                let side = match menu.of {
                    MenuOf::Variable(_) => PopupSide::Right,
                    MenuOf::Environment(_) => PopupSide::Left,
                };
                (bounds?, side)
            }
        };
        let (name, note, entries) = self.entries(&menu.of)?;
        let items = (entries.iter())
            .map(|entry| {
                let (title, about) = entry.action.words();
                MenuItem {
                    id: entry.action.id().into(),
                    title: title.text(cx),
                    about: about.map(|about| about.text(cx)),
                    tone: match entry.action {
                        Action::Remove | Action::Delete => MenuTone::Danger,
                        Action::ForgetScriptValue if entries.len() == 1 => MenuTone::Danger,
                        _ => MenuTone::Plain,
                    },
                    is_disabled: entry.is_disabled,
                }
            })
            .collect();
        let label = Msg::MenuOf {
            name: name.to_string(),
        };
        let screen = cx.entity();
        let actions: Vec<Action> = entries.iter().map(|entry| entry.action).collect();
        let of = menu.of.clone();
        Some(
            ContextMenu::new(
                label.text(cx),
                items,
                menu.highlighted,
                place,
                &menu.focus,
                move |event, window, cx| {
                    screen.update(cx, |screen, cx| match event {
                        MenuEvent::Highlight(index) => {
                            if let Some(menu) = &mut screen.menu {
                                menu.highlighted = index;
                                cx.notify();
                            }
                        }
                        MenuEvent::Close => screen.close_menu(window, cx),
                        MenuEvent::Pick(index) => {
                            screen.close_menu(window, cx);
                            if let Some(action) = actions.get(index) {
                                screen.act(&of, *action, window, cx);
                            }
                        }
                    });
                },
            )
            .note(note.map(|note| note.text(cx)))
            .into_any_element(),
        )
    }

    fn act(&mut self, of: &MenuOf, action: Action, window: &mut Window, cx: &mut Context<Self>) {
        let command = match of {
            MenuOf::Variable(name) => {
                let Some(document) = self.model.shown.clone() else {
                    return;
                };
                let name = name.clone();
                let edit = match action {
                    Action::Rename => {
                        self.start_edit(document, Cell::Name(name), window, cx);
                        return;
                    }
                    Action::Enable(is_on) => VariableEdit::Enabled(is_on),
                    Action::Label(is_secret) => VariableEdit::Secret(is_secret),
                    Action::Remove => VariableEdit::Remove,
                    Action::ForgetScriptValue => {
                        let command = Command::ForgetScriptValue { document, name };
                        self.outbox.send(command, cx);
                        return;
                    }
                    Action::RenameEnvironment | Action::Duplicate | Action::Delete => return,
                };
                Command::Edit(Edit {
                    document,
                    place: self.model.place.clone(),
                    change: Change::Variable { name, edit },
                })
            }
            MenuOf::Environment(document) => match action {
                Action::RenameEnvironment => {
                    self.start_naming(NameFor::Rename(document.clone()), window, cx);
                    return;
                }
                Action::Duplicate => {
                    self.start_naming(NameFor::Copy(document.clone()), window, cx);
                    return;
                }
                Action::Delete => Command::AskToDelete(document.clone()),
                Action::Rename
                | Action::Enable(_)
                | Action::Label(_)
                | Action::ForgetScriptValue
                | Action::Remove => return,
            },
        };
        self.outbox.send(command, cx);
    }
}
