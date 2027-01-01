use gpui_kit::base::ElementExt as _;
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Bounds, Context, Entity, FocusHandle, Pixels, SharedString, Window, div, px,
};
use pirap_components::{
    Choice, ContextMenu, Dropdown, IconButton, KeyValues, MenuEvent, MenuItem, MenuTone, PopupSide,
};
use pirap_domain::HeaderSet;
use pirap_icons::Icon;
use pirap_text::Msg;

use crate::screens::request::RequestScreen;
use crate::screens::request::inputs::EntryTable;
use crate::screens::request::model::{Page, RequestCommand, chosen_for_a_set};

#[derive(Clone, PartialEq)]
enum Picked {
    Set(usize),
    SaveRows,
}

struct Open {
    highlighted: usize,
    place: Option<Bounds<Pixels>>,
    before: Option<FocusHandle>,
}

struct Managing {
    open: Option<Open>,
    focus: FocusHandle,
}

impl Managing {
    fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(open) = self.open.take() else {
            return;
        };
        if self.focus.is_focused(window) {
            match open.before {
                Some(before) => before.focus(window, cx),
                None => window.blur(cx),
            }
        }
        cx.notify();
    }
}

pub(super) struct Sets {
    managing: Entity<Managing>,
}

impl Sets {
    pub fn new(cx: &mut Context<RequestScreen>) -> Self {
        let managing = cx.new(|cx| Managing {
            open: None,
            focus: cx.focus_handle(),
        });
        cx.observe(&managing, |_, _, cx| cx.notify()).detach();
        Self { managing }
    }

    pub fn draw(
        &self,
        page: &Page,
        table: &Entity<KeyValues>,
        cx: &mut Context<RequestScreen>,
    ) -> AnyElement {
        let sets = &page.around.header_sets;
        let dropdown = div()
            .flex_1()
            .min_w_0()
            .child(dropdown(page, table.clone(), cx));
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(8.))
            .px(px(16.))
            .pt(px(4.))
            .pb(px(8.))
            .child(dropdown)
            .when(!sets.is_empty(), |row| row.child(self.button(cx)))
            .children(self.menu(page, cx))
            .into_any_element()
    }

    fn button(&self, cx: &mut Context<RequestScreen>) -> AnyElement {
        let managing = self.managing.clone();
        let open = managing.read(cx).open.as_ref();
        let is_open = open.is_some();
        let known = open.map(|open| open.place);
        let button = IconButton::new(
            "manage-header-sets",
            Icon::More,
            Msg::HeadersSetManage.text(cx),
        )
        .opens_a_menu(is_open)
        .on_click({
            let managing = managing.clone();
            move |_, window, cx| {
                cx.stop_propagation();
                let before = window.focused(cx);
                managing.update(cx, |managing, cx| {
                    if managing.open.is_some() {
                        managing.close(window, cx);
                    } else {
                        managing.open = Some(Open {
                            highlighted: 0,
                            place: None,
                            before,
                        });
                        cx.notify();
                    }
                });
            }
        });
        div()
            .child(button)
            .when_some(known, |frame, known| {
                frame.on_prepaint(move |bounds, window, cx| {
                    if known == Some(bounds) {
                        return;
                    }
                    managing.update(cx, |managing, cx| {
                        let Some(open) = &mut managing.open else {
                            return;
                        };
                        open.place = Some(bounds);
                        cx.notify();
                        if known.is_none() {
                            let focus = managing.focus.clone();
                            window.defer(cx, move |window, cx| focus.focus(window, cx));
                        }
                    });
                })
            })
            .into_any_element()
    }

    fn menu(&self, page: &Page, cx: &mut Context<RequestScreen>) -> Option<AnyElement> {
        let managing = self.managing.read(cx);
        let open = managing.open.as_ref()?;
        let place = (open.place?, PopupSide::Left);
        let (highlighted, focus) = (open.highlighted, managing.focus.clone());
        let sets = &page.around.header_sets;
        let item = |id: String, title: Msg, cx: &App| MenuItem {
            id: id.into(),
            title: title.text(cx),
            about: None,
            tone: MenuTone::Plain,
            is_disabled: false,
        };
        let renames = sets.iter().enumerate().map(|(index, set)| {
            let name = set.name.clone();
            let title = Msg::HeadersSetRenameItem { name };
            item(format!("rename-set-{index}"), title, cx)
        });
        let deletes = sets.iter().enumerate().map(|(index, set)| {
            let name = set.name.clone();
            let title = Msg::HeadersSetDeleteItem { name };
            item(format!("delete-set-{index}"), title, cx)
        });
        let items = renames.chain(deletes).collect();
        let names: Vec<String> = sets.iter().map(|set| set.name.clone()).collect();
        let managing = self.managing.clone();
        let screen = cx.entity();
        let path = page.item.path.clone();
        let label = Msg::HeadersSetManage.text(cx);
        let menu = ContextMenu::new(
            label,
            items,
            highlighted,
            place,
            &focus,
            move |event, window, cx| match event {
                MenuEvent::Highlight(index) => managing.update(cx, |managing, cx| {
                    if let Some(open) = &mut managing.open {
                        open.highlighted = index;
                        cx.notify();
                    }
                }),
                MenuEvent::Close => {
                    managing.update(cx, |managing, cx| managing.close(window, cx));
                }
                MenuEvent::Pick(index) => {
                    managing.update(cx, |managing, cx| managing.close(window, cx));
                    let path = path.clone();
                    let command = match index.checked_sub(names.len()) {
                        Some(index) => {
                            names
                                .get(index)
                                .map(|name| RequestCommand::AskToDeleteHeaderSet {
                                    path,
                                    name: name.clone(),
                                })
                        }
                        None => names
                            .get(index)
                            .map(|name| RequestCommand::AskHeaderSetName {
                                path,
                                of: Some(name.clone()),
                            }),
                    };
                    if let Some(command) = command {
                        screen.update(cx, |screen, cx| screen.send(command, cx));
                    }
                }
            },
        );
        Some(menu.group_from(sets.len()).into_any_element())
    }
}

fn names_in(set: &HeaderSet) -> SharedString {
    let names: Vec<&str> = set
        .headers
        .iter()
        .map(|header| header.name.as_str())
        .collect();
    names.join(", ").into()
}

fn dropdown(
    page: &Page,
    table: Entity<KeyValues>,
    cx: &mut Context<RequestScreen>,
) -> Dropdown<Picked> {
    let sets = page.around.header_sets.clone();
    let has_rows = !chosen_for_a_set(&page.request.headers).is_empty();
    let about = if has_rows {
        Msg::HeadersSetSaveAbout
    } else {
        Msg::HeadersSetNoneChosen
    };
    let save = Choice::new(
        Picked::SaveRows,
        Msg::HeadersSetSave.text(cx),
        about.text(cx),
    );
    let choices = sets
        .iter()
        .enumerate()
        .map(|(index, set)| Choice::new(Picked::Set(index), set.name.clone(), names_in(set)))
        .chain([save])
        .collect();
    let screen = cx.entity();
    let path = page.item.path.clone();
    Dropdown::new(
        "header-sets",
        Msg::HeadersSet.text(cx),
        choices,
        None,
        move |picked: &Picked, window, cx| match picked {
            Picked::Set(index) => {
                if let Some(set) = sets.get(*index) {
                    EntryTable::append(&table, &set.headers, window, cx);
                }
            }
            Picked::SaveRows if has_rows => {
                let path = path.clone();
                let command = RequestCommand::AskHeaderSetName { path, of: None };
                screen.update(cx, |screen, cx| screen.send(command, cx));
            }
            Picked::SaveRows => {}
        },
    )
    .when_empty(Msg::HeadersSetAdd.text(cx))
}
