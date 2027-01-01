use gpui_kit::base::ElementExt as _;
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, Bounds, Context, FocusHandle, Pixels, Point, SharedString, Size, Window, div, px,
};
use pirap_application::session::{NewName, Place, TreeItem, TreeKind};
use pirap_components::{ContextMenu, MenuEvent, MenuItem, MenuTone, PopupSide, Press};
use pirap_domain::DocPath;
use pirap_icons::Icon;
use pirap_text::Msg;
use pirap_themes::tokens;

use super::naming::{NameFor, free_name};
use crate::screens::request::RequestScreen;
use crate::screens::request::model::{Moving, RequestCommand, TreeCommand};

const LEVEL: &str = "\u{2003}";

#[derive(Debug, Clone, Copy, PartialEq)]
enum Anchor {
    Pointer(Point<Pixels>),
    Button(Option<Bounds<Pixels>>),
}

pub(super) struct OpenTreeMenu {
    of: DocPath,
    anchor: Anchor,
    is_choosing_a_place: bool,
    is_copying: bool,
    highlighted: Option<usize>,
    focus: FocusHandle,
    before: Option<FocusHandle>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Action {
    Open,
    NewRequest,
    NewFolder,
    Rename,
    Duplicate,
    MoveTo,
    DuplicateTo,
    Delete,
}

impl Action {
    fn of(kind: &TreeKind) -> &'static [Self] {
        match kind {
            TreeKind::Collection => &[
                Self::Open,
                Self::NewRequest,
                Self::NewFolder,
                Self::Rename,
                Self::Duplicate,
                Self::Delete,
            ],
            TreeKind::Folder => &[
                Self::Open,
                Self::NewRequest,
                Self::NewFolder,
                Self::Rename,
                Self::MoveTo,
                Self::Delete,
            ],
            TreeKind::Request { .. } => &[
                Self::Open,
                Self::Rename,
                Self::Duplicate,
                Self::MoveTo,
                Self::DuplicateTo,
                Self::Delete,
            ],
        }
    }

    fn id(self) -> &'static str {
        match self {
            Self::Open => "tree-open",
            Self::NewRequest => "tree-new-request",
            Self::NewFolder => "tree-new-folder",
            Self::Rename => "tree-rename",
            Self::Duplicate => "tree-duplicate",
            Self::MoveTo => "tree-move-to",
            Self::DuplicateTo => "tree-duplicate-to",
            Self::Delete => "tree-delete",
        }
    }

    fn title(self) -> Msg {
        match self {
            Self::Open => Msg::TreeOpen,
            Self::NewRequest => Msg::RequestNewRequest,
            Self::NewFolder => Msg::TreeNewFolder,
            Self::Rename => Msg::MenuRename,
            Self::Duplicate => Msg::MenuDuplicate,
            Self::MoveTo => Msg::TreeMoveTo,
            Self::DuplicateTo => Msg::TreeDuplicateTo,
            Self::Delete => Msg::MenuDelete,
        }
    }

    fn starts_a_group(self, kind: &TreeKind) -> bool {
        match self {
            Self::Rename => !matches!(kind, TreeKind::Request { .. }),
            Self::MoveTo => true,
            _ => false,
        }
    }
}

impl RequestScreen {
    fn item_of_the_menu(&self, path: &DocPath) -> Option<&TreeItem> {
        self.model.menu.tree.iter().find(|item| item.path == *path)
    }

    fn open_tree_menu(
        &mut self,
        of: DocPath,
        anchor: Anchor,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.close_tree_menu(window, cx);
        let before = window.focused(cx);
        let focus = cx.focus_handle();
        if matches!(anchor, Anchor::Pointer(_)) {
            focus.focus(window, cx);
        }
        self.tree.menu = Some(OpenTreeMenu {
            of,
            anchor,
            is_choosing_a_place: false,
            is_copying: false,
            highlighted: None,
            focus,
            before,
        });
        cx.notify();
    }

    pub(super) fn open_tree_menu_by_key(
        &mut self,
        of: DocPath,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_tree_menu(of, Anchor::Button(None), window, cx);
    }

    pub(super) fn open_tree_menu_at(
        &mut self,
        of: DocPath,
        point: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_tree_menu(of, Anchor::Pointer(point), window, cx);
    }

    pub(super) fn close_tree_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(menu) = self.tree.menu.take() else {
            return;
        };
        if menu.is_choosing_a_place {
            self.send(RequestCommand::Tree(TreeCommand::LeaveTheMove), cx);
        }
        if menu.focus.is_focused(window) {
            match menu.before {
                Some(before) => before.focus(window, cx),
                None => window.blur(cx),
            }
        }
        cx.notify();
    }

    pub(in crate::screens::request) fn keep_the_tree_menu_open(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let menu = self.tree.menu.as_ref();
        if menu.is_some_and(|menu| self.item_of_the_menu(&menu.of).is_none()) {
            self.close_tree_menu(window, cx);
        }
    }

    pub(super) fn row_menu_button(
        &self,
        index: usize,
        of: &DocPath,
        name: &str,
        has_keys: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let tokens = tokens(cx);
        let menu = self.tree.menu.as_ref().filter(|menu| menu.of == *of);
        let is_open = menu.is_some();
        let known = menu.and_then(|menu| match menu.anchor {
            Anchor::Button(bounds) => Some(bounds),
            Anchor::Pointer(_) => None,
        });
        let label = Msg::MenuOf {
            name: name.to_owned(),
        };
        let path = of.clone();
        let button = Press::new(("row-menu", index), label.text(cx))
            .radius(7.)
            .tab_stop(false)
            .aria_expanded(is_open)
            .flex_none()
            .size(px(24.))
            .border_1()
            .border_color(tokens.line)
            .bg(tokens.button)
            .child(Icon::More.sized(16.).text_color(tokens.muted))
            .on_click(cx.listener(move |screen, _, window, cx| {
                cx.stop_propagation();
                if is_open {
                    screen.close_tree_menu(window, cx);
                } else {
                    screen.open_tree_menu(path.clone(), Anchor::Button(None), window, cx);
                }
            }));
        let screen = cx.entity();
        div()
            .absolute()
            .top(px(3.))
            .right(px(4.))
            .occlude()
            .when(!is_open && !has_keys, |frame| {
                frame
                    .opacity(0.)
                    .group_hover("tree-row", |style| style.opacity(1.))
                    .hover(|style| style.opacity(1.))
            })
            .child(button)
            .when_some(known, |frame, known| {
                frame.on_prepaint(move |bounds, window, cx| {
                    if known == Some(bounds) {
                        return;
                    }
                    screen.update(cx, |screen, cx| {
                        let Some(menu) = &mut screen.tree.menu else {
                            return;
                        };
                        menu.anchor = Anchor::Button(Some(bounds));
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

    pub(super) fn tree_menu(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let menu = self.tree.menu.as_ref()?;
        let anchor = match menu.anchor {
            Anchor::Pointer(point) => (Bounds::new(point, Size::default()), PopupSide::Left),
            Anchor::Button(bounds) => (bounds?, PopupSide::Left),
        };
        let item = self.item_of_the_menu(&menu.of)?;
        let moving = (self.model.from_tree.moving.as_ref())
            .filter(|moving| menu.is_choosing_a_place && moving.item == menu.of);
        if let Some(moving) = moving {
            return Some(self.places_menu(menu, moving, anchor, cx));
        }
        let kind = item.kind.clone();
        let actions = Action::of(&kind);
        let items = (actions.iter())
            .map(|action| MenuItem {
                id: action.id().into(),
                title: action.title().text(cx),
                about: None,
                tone: match action {
                    Action::Delete => MenuTone::Danger,
                    _ => MenuTone::Plain,
                },
                is_disabled: false,
            })
            .collect();
        let label = Msg::MenuOf {
            name: item.name.clone(),
        };
        let screen = cx.entity();
        let of = menu.of.clone();
        let mut context = ContextMenu::new(
            label.text(cx),
            items,
            menu.highlighted.unwrap_or(0),
            anchor,
            &menu.focus,
            move |event, window, cx| {
                screen.update(cx, |screen, cx| match event {
                    MenuEvent::Highlight(index) => screen.highlight_in_the_tree_menu(index, cx),
                    MenuEvent::Close => screen.close_tree_menu(window, cx),
                    MenuEvent::Pick(index) => {
                        if let Some(action) = actions.get(index) {
                            screen.act_on_the_tree(of.clone(), *action, window, cx);
                        }
                    }
                });
            },
        );
        for (index, action) in actions.iter().enumerate() {
            if action.starts_a_group(&kind) {
                context = context.group_from(index);
            }
        }
        Some(context.into_any_element())
    }

    fn places_menu(
        &self,
        menu: &OpenTreeMenu,
        moving: &Moving,
        anchor: (Bounds<Pixels>, PopupSide),
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let is_copying = menu.is_copying;
        let items: Vec<MenuItem> = (moving.places.iter().enumerate())
            .map(|(index, place)| MenuItem {
                id: SharedString::from(format!("destination-{index}")),
                title: format!("{}{}", LEVEL.repeat(place.level), place.name).into(),
                about: place.is_here.then(|| Msg::TreeHere.text(cx)),
                tone: MenuTone::Plain,
                is_disabled: place.is_here && !is_copying,
            })
            .collect();
        let first_free = (moving.places.iter()).position(|place| is_copying || !place.is_here);
        let name = moving.name.to_string();
        let header = if is_copying {
            Msg::TreeCopyHeader { name }
        } else {
            Msg::TreeMoveHeader { name }
        }
        .text(cx);
        let screen = cx.entity();
        let places: Vec<DocPath> = (moving.places.iter())
            .map(|place| place.path.clone())
            .collect();
        let item = moving.item.clone();
        ContextMenu::new(
            header.clone(),
            items,
            menu.highlighted.or(first_free).unwrap_or(0),
            anchor,
            &menu.focus,
            move |event, window, cx| {
                screen.update(cx, |screen, cx| match event {
                    MenuEvent::Highlight(index) => screen.highlight_in_the_tree_menu(index, cx),
                    MenuEvent::Close => screen.close_tree_menu(window, cx),
                    MenuEvent::Pick(index) => {
                        let Some(into) = places.get(index).cloned() else {
                            return;
                        };
                        let item = item.clone();
                        screen.close_tree_menu(window, cx);
                        let command = if is_copying {
                            screen.command_of_a_copy(item, into)
                        } else {
                            let place = Place::at_the_end_of(&into);
                            Some(TreeCommand::Move { item, place })
                        };
                        if let Some(command) = command {
                            screen.send(RequestCommand::Tree(command), cx);
                        }
                    }
                });
            },
        )
        .note(Some(header))
        .into_any_element()
    }

    fn command_of_a_copy(&self, item: DocPath, into: DocPath) -> Option<TreeCommand> {
        let tree = &self.model.menu.tree;
        let current = tree.iter().find(|one| one.path == item)?.name.clone();
        let taken: Vec<String> = (tree.iter())
            .filter(|one| one.path.kind() == item.kind())
            .filter(|one| one.path.enclosing_group().as_ref() == Some(&into))
            .map(|one| one.name.to_lowercase())
            .collect();
        let name = if taken.contains(&current.to_lowercase()) {
            free_name(&current, &taken)
        } else {
            current
        };
        let name = NewName::parse(&name).ok()?;
        Some(TreeCommand::DuplicateInto { item, name, into })
    }

    fn highlight_in_the_tree_menu(&mut self, index: usize, cx: &mut Context<Self>) {
        if let Some(menu) = &mut self.tree.menu {
            menu.highlighted = Some(index);
            cx.notify();
        }
    }

    fn act_on_the_tree(
        &mut self,
        of: DocPath,
        action: Action,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if matches!(action, Action::MoveTo | Action::DuplicateTo) {
            if let Some(menu) = &mut self.tree.menu {
                menu.is_choosing_a_place = true;
                menu.is_copying = action == Action::DuplicateTo;
                menu.highlighted = None;
            }
            self.send(RequestCommand::Tree(TreeCommand::ChooseWhereToMove(of)), cx);
            cx.notify();
            return;
        }
        let before = self.tree.menu.as_ref().and_then(|menu| menu.before.clone());
        self.close_tree_menu(window, cx);
        match action {
            Action::Open => self.send(RequestCommand::Keep(of), cx),
            Action::Delete => {
                self.send(RequestCommand::Tree(TreeCommand::AskToDelete(of)), cx);
            }
            Action::NewRequest => {
                self.start_naming_in_the_tree(NameFor::NewRequest(of), before, window, cx);
            }
            Action::NewFolder => {
                self.start_naming_in_the_tree(NameFor::NewFolder(of), before, window, cx);
            }
            Action::Rename => {
                self.start_naming_in_the_tree(NameFor::Rename(of), before, window, cx);
            }
            Action::Duplicate => {
                self.start_naming_in_the_tree(NameFor::Duplicate(of), before, window, cx);
            }
            Action::MoveTo | Action::DuplicateTo => {}
        }
    }
}

#[cfg(any(feature = "dev", debug_assertions))]
fn receipt_beside(request: &DocPath) -> Option<DocPath> {
    let stem = "receipt".parse().ok()?;
    request.enclosing_group()?.request_in(&stem).ok()
}

#[cfg(any(feature = "dev", debug_assertions))]
impl RequestScreen {
    pub(in crate::screens::request) fn preview_the_tree(
        &mut self,
        name: &str,
        of: DocPath,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match name {
            "tree-rename" => {
                self.start_naming_in_the_tree(NameFor::Rename(of), None, window, cx);
            }
            "tree-menu" => self.open_tree_menu_by_key(of, window, cx),
            "tree-drag" => {
                if let Some(receipt) = receipt_beside(&of) {
                    self.preview_the_drag(receipt, 3, 0.2);
                }
            }
            "tree-into" => self.preview_the_drag(of, 8, 0.5),
            "tree-nodrop" => {
                let folder = of.enclosing_group().and_then(|group| {
                    let stem = "realtime".parse().ok()?;
                    group.folder_in(&stem).ok()
                });
                if let Some(folder) = folder {
                    self.preview_the_drag(folder, 7, 0.5);
                }
            }
            "tree-move" => {
                self.open_tree_menu_by_key(of, window, cx);
                if let Some(menu) = &mut self.tree.menu {
                    menu.is_choosing_a_place = true;
                }
            }
            _ => {}
        }
    }
}
