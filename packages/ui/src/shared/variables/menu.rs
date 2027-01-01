use gpui_kit::base::ElementExt as _;
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, Bounds, Context, ElementId, FocusHandle, Pixels, Point, SharedString, Size, Window,
    div,
};
use pirap_components::{ContextMenu, IconButton, MenuEvent, MenuItem, MenuTone, PopupSide};
use pirap_domain::VarName;
use pirap_icons::Icon;
use pirap_text::Msg;

use super::{Cell, EditsVariables};
use crate::screens::environment::model::{Change, Edit, VariableEdit, VariableKind};
use crate::shared::Command;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Place {
    Pointer(Point<Pixels>),
    Button(Option<Bounds<Pixels>>),
}

pub struct OpenMenu<Of> {
    of: Of,
    place: Place,
    highlighted: usize,
    focus: FocusHandle,
    before: Option<FocusHandle>,
}

pub struct Entry<Action> {
    pub action: Action,
    pub id: &'static str,
    pub title: Msg,
    pub about: Option<Msg>,
    pub tone: MenuTone,
    pub is_disabled: bool,
}

pub struct MenuEntries<Action> {
    pub name: SharedString,
    pub note: Option<Msg>,
    pub entries: Vec<Entry<Action>>,
}

pub trait OpensMenus: Sized + 'static {
    type Of: Clone + PartialEq + 'static;
    type Action: Copy + 'static;

    fn opened_menu(&self) -> Option<&OpenMenu<Self::Of>>;
    fn open_menu_mut(&mut self) -> &mut Option<OpenMenu<Self::Of>>;
    fn is_loading(&self) -> bool;
    fn side(of: &Self::Of) -> PopupSide;
    fn entries(&self, of: &Self::Of) -> Option<MenuEntries<Self::Action>>;
    fn act(
        &mut self,
        of: &Self::Of,
        action: Self::Action,
        window: &mut Window,
        cx: &mut Context<Self>,
    );

    fn open_menu_in(
        &mut self,
        of: Self::Of,
        place: Place,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.close_menu(window, cx);
        let Some(MenuEntries { entries, .. }) = self.entries(&of) else {
            return;
        };
        let before = window.focused(cx);
        let focus = cx.focus_handle();
        if matches!(place, Place::Pointer(_)) {
            focus.focus(window, cx);
        }
        *self.open_menu_mut() = Some(OpenMenu {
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

    fn open_menu(&mut self, of: Self::Of, window: &mut Window, cx: &mut Context<Self>) {
        self.open_menu_in(of, Place::Button(None), window, cx);
    }

    fn open_menu_at(
        &mut self,
        of: Self::Of,
        point: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_menu_in(of, Place::Pointer(point), window, cx);
    }

    fn close_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(menu) = self.open_menu_mut().take() else {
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

    fn keep_menu_open(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let is_gone =
            |menu: &OpenMenu<Self::Of>| self.is_loading() || self.entries(&menu.of).is_none();
        if self.opened_menu().is_some_and(is_gone) {
            self.close_menu(window, cx);
        }
    }

    fn more_button(
        &self,
        id: impl Into<ElementId>,
        of: &Self::Of,
        name: SharedString,
        is_disabled: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let menu = self.opened_menu().filter(|menu| menu.of == *of);
        let is_open = menu.is_some();
        let known = menu.and_then(|menu| match menu.place {
            Place::Button(bounds) => Some(bounds),
            Place::Pointer(_) => None,
        });
        let label = Msg::MenuOf {
            name: name.to_string(),
        };
        let is_small = Self::side(of) == PopupSide::Left;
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
                        let Some(menu) = screen.open_menu_mut() else {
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

    fn menu(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let menu = self.opened_menu()?;
        let place = match menu.place {
            Place::Pointer(point) => (Bounds::new(point, Size::default()), PopupSide::Left),
            Place::Button(bounds) => (bounds?, Self::side(&menu.of)),
        };
        let MenuEntries {
            name,
            note,
            entries,
        } = self.entries(&menu.of)?;
        let items = (entries.iter())
            .map(|entry| MenuItem {
                id: entry.id.into(),
                title: entry.title.text(cx),
                about: entry.about.as_ref().map(|about| about.text(cx)),
                tone: entry.tone,
                is_disabled: entry.is_disabled,
            })
            .collect();
        let label = Msg::MenuOf {
            name: name.to_string(),
        };
        let screen = cx.entity();
        let actions: Vec<Self::Action> = entries.iter().map(|entry| entry.action).collect();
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
                            if let Some(menu) = screen.open_menu_mut() {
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
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VariableAction {
    Rename,
    Enable(bool),
    Label(bool),
    ForgetScriptValue,
    Remove,
}

impl VariableAction {
    fn id(self) -> &'static str {
        match self {
            Self::Rename => "menu-rename",
            Self::Enable(true) => "menu-turn-on",
            Self::Enable(false) => "menu-turn-off",
            Self::Label(true) => "menu-label",
            Self::Label(false) => "menu-unlabel",
            Self::ForgetScriptValue => "menu-forget",
            Self::Remove => "menu-remove",
        }
    }

    fn words(self) -> (Msg, Option<Msg>) {
        match self {
            Self::Rename => (Msg::MenuRename, None),
            Self::Enable(true) => (Msg::MenuTurnOn, None),
            Self::Enable(false) => (Msg::MenuTurnOff, Some(Msg::MenuTurnOffAbout)),
            Self::Label(true) => (Msg::MenuLabel, Some(Msg::MenuLabelAbout)),
            Self::Label(false) => (Msg::MenuUnlabel, Some(Msg::MenuUnlabelAbout)),
            Self::ForgetScriptValue => (Msg::MenuForget, Some(Msg::MenuForgetAbout)),
            Self::Remove => (Msg::MenuDelete, Some(Msg::MenuRemoveAbout)),
        }
    }
}

pub fn entries_of_a_row<Action>(
    screen: &impl EditsVariables,
    name: &VarName,
    as_action: impl Fn(VariableAction) -> Action,
) -> Option<MenuEntries<Action>> {
    let shown = screen.variables();
    if shown.is_read_only {
        return None;
    }
    let row = shown.rows.iter().find(|row| row.name == *name)?;
    let mut actions = Vec::new();
    if row.is_in_the_file {
        actions.extend([
            VariableAction::Rename,
            VariableAction::Enable(row.is_off),
            VariableAction::Label(row.kind != VariableKind::Secret),
        ]);
    }
    if row.is_from_script {
        actions.push(VariableAction::ForgetScriptValue);
    }
    if row.is_in_the_file {
        actions.push(VariableAction::Remove);
    }
    let is_alone = actions.len() == 1;
    let entry = |action: VariableAction| {
        let (title, about) = action.words();
        let is_danger = match action {
            VariableAction::Remove => true,
            VariableAction::ForgetScriptValue => is_alone,
            _ => false,
        };
        Entry {
            action: as_action(action),
            id: action.id(),
            title,
            about,
            tone: if is_danger {
                MenuTone::Danger
            } else {
                MenuTone::Plain
            },
            is_disabled: false,
        }
    };
    Some(MenuEntries {
        name: name.to_string().into(),
        note: None,
        entries: actions.into_iter().map(entry).collect(),
    })
}

pub fn act_on_a_variable<Screen: EditsVariables>(
    screen: &mut Screen,
    name: &VarName,
    action: VariableAction,
    window: &mut Window,
    cx: &mut Context<Screen>,
) {
    let Some(document) = screen.variables().document.cloned() else {
        return;
    };
    let name = name.clone();
    let edit = match action {
        VariableAction::Rename => {
            screen.start_edit(document, Cell::Name(name), window, cx);
            return;
        }
        VariableAction::ForgetScriptValue => {
            let command = Command::ForgetScriptValue { document, name };
            screen.outbox().send(command, cx);
            return;
        }
        VariableAction::Enable(is_on) => VariableEdit::Enabled(is_on),
        VariableAction::Label(is_secret) => VariableEdit::Secret(is_secret),
        VariableAction::Remove => VariableEdit::Remove,
    };
    let edit = Edit {
        document,
        place: screen.variables().place.cloned(),
        change: Change::Variable { name, edit },
    };
    screen.outbox().send(Command::Edit(edit), cx);
}
