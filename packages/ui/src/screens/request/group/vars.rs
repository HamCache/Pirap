use std::collections::BTreeSet;

use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, Context, MouseButton, MouseDownEvent, Role, SharedString, Window, div, px,
};
use pirap_components::{
    Button, ButtonKind, Check, Columns, Mark, Named as _, PopupSide, Track, chip, words,
};
use pirap_domain::{DocPath, VarName};
use pirap_text::{Msg, digits};
use pirap_themes::tokens;

use super::{GroupKind, about_the_tab};
use crate::screens::environment::model::{Change, Edit, VariableEdit, VariableKind, VariableRow};
use crate::screens::request::RequestScreen;
use crate::screens::request::model::Page;
use crate::shared::variables::{
    EditsVariables, MenuEntries, OpenMenu, OpensMenus, ROW_OF_A_VARIABLE, ShowsVariables as _,
    ValueLook, VariableAction, VariableTable, Variables, act_on_a_variable, entries_of_a_row,
    secret_label, this_mac_label, with_space_after,
};
use crate::shared::{Command, Outbox};

const HEADER: f32 = 32.;
const CHECK: usize = 0;
const KEY: usize = 1;
const VALUE: usize = 2;
const MORE: usize = 3;

const COLUMNS: Columns<4> = Columns {
    tracks: [
        Track::Fixed(56.),
        Track::Share(370.),
        Track::Share(498.),
        Track::Fixed(30.),
    ],
    padding: 16.,
    gap: 0.,
};

#[derive(Clone)]
struct Covered {
    environment: String,
    names: BTreeSet<VarName>,
}

pub(super) fn mark(page: &Page) -> Mark {
    let rows = page.group.iter().flat_map(|group| &group.rows);
    match rows.filter(|row| !row.is_off).count() {
        0 => Mark::Nothing,
        count => Mark::Count(digits(count).into()),
    }
}

fn covered_in(page: &Page) -> Option<Covered> {
    let around = &page.group.as_ref()?.around;
    Some(Covered {
        environment: around.environment.clone()?,
        names: around.covered_by_the_environment.clone(),
    })
}

impl EditsVariables for RequestScreen {
    fn variables(&self) -> Variables<'_> {
        self.model.variables()
    }

    fn rows_of_variables(&mut self) -> &mut [VariableRow] {
        let page = self.model.page.as_mut();
        let group = page.and_then(|page| page.group.as_mut());
        group.map_or(&mut [], |group| &mut group.rows)
    }

    fn table(&self) -> &VariableTable {
        &self.variables
    }

    fn table_mut(&mut self) -> &mut VariableTable {
        &mut self.variables
    }

    fn outbox(&self) -> &Outbox {
        &self.outbox
    }
}

impl OpensMenus for RequestScreen {
    type Of = VarName;
    type Action = VariableAction;

    fn opened_menu(&self) -> Option<&OpenMenu<VarName>> {
        self.menu.as_ref()
    }

    fn open_menu_mut(&mut self) -> &mut Option<OpenMenu<VarName>> {
        &mut self.menu
    }

    fn is_loading(&self) -> bool {
        self.variables().is_loading
    }

    fn side(_: &VarName) -> PopupSide {
        PopupSide::Right
    }

    fn entries(&self, of: &VarName) -> Option<MenuEntries<VariableAction>> {
        entries_of_a_row(self, of, |action| action)
    }

    fn act(
        &mut self,
        of: &VarName,
        action: VariableAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        act_on_a_variable(self, of, action, window, cx);
    }
}

impl RequestScreen {
    fn check_of_a_variable(
        &self,
        document: &DocPath,
        index: usize,
        row: &VariableRow,
        cx: &mut Context<Self>,
    ) -> Check {
        let label = Msg::GroupVarsUse {
            name: row.name.to_string(),
        };
        let (screen, document, name) = (cx.entity(), document.clone(), row.name.clone());
        Check::new(
            ("variable-on", index),
            label.text(cx),
            !row.is_off,
            move |is_on, _, cx| {
                screen.update(cx, |screen, cx| {
                    let edit = Edit {
                        document: document.clone(),
                        place: screen.variables().place.cloned(),
                        change: Change::Variable {
                            name: name.clone(),
                            edit: VariableEdit::Enabled(is_on),
                        },
                    };
                    screen.outbox.send(Command::Edit(edit), cx);
                });
            },
        )
        .disabled(!row.is_in_the_file)
    }

    fn save_what_a_script_set(
        document: &DocPath,
        index: usize,
        row: &VariableRow,
        cx: &mut Context<Self>,
    ) -> Option<Button> {
        let name = row.name.to_string();
        let command = Command::SaveLocalValue {
            document: document.clone(),
            name: row.name.clone(),
        };
        row.is_from_script.then(|| {
            Button::new(("save-local", index), Msg::EnvironmentSaveLocal.text(cx))
                .kind(ButtonKind::Quiet)
                .accessibility_label(Msg::EnvironmentSaveLocalLabel { name }.text(cx))
                .on_click(cx.listener(move |screen, _, _, cx| {
                    screen.outbox.send(command.clone(), cx);
                }))
        })
    }

    fn row_of_a_variable(
        &self,
        document: &DocPath,
        covered: Option<&Covered>,
        index: usize,
        row: &VariableRow,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let tokens = tokens(cx);
        let kind = match row.kind {
            VariableKind::Normal => None,
            VariableKind::ThisMacOnly => Some(this_mac_label(cx)),
            VariableKind::Secret => Some(secret_label(cx)),
        };
        let covered = covered.filter(|covered| covered.names.contains(&row.name));
        let covered = covered.map(|covered| {
            let message = Msg::GroupVarsCovered {
                environment: covered.environment.clone(),
            };
            chip(message.text(cx), cx)
                .py_0()
                .max_w_full()
                .overflow_hidden()
                .into_any_element()
        });
        let look = ValueLook {
            labels: kind.into_iter().chain(covered).collect(),
            warns_of_a_missing_value: true,
        };
        let of = row.name.clone();
        let name = SharedString::from(row.name.to_string());
        let more = self.more_button(("variable-menu", index), &of, name, false, cx);
        COLUMNS
            .row()
            .id(("variable", index))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |screen, event: &MouseDownEvent, window, cx| {
                    screen.open_menu_at(of.clone(), event.position, window, cx);
                }),
            )
            .role(Role::Row)
            .h(px(ROW_OF_A_VARIABLE))
            .border_b_1()
            .border_color(tokens.line)
            .hover(|style| style.bg(tokens.sunk))
            .child(
                COLUMNS
                    .cell(CHECK)
                    .child(self.check_of_a_variable(document, index, row, cx)),
            )
            .child(COLUMNS.cell(KEY).child(self.name_cell(index, row, cx)))
            .child(
                COLUMNS.cell(VALUE).child(
                    with_space_after(8.)
                        .gap(px(8.))
                        .child(self.value_cell(document, index, row, look, cx))
                        .children(Self::save_what_a_script_set(document, index, row, cx)),
                ),
            )
            .child(COLUMNS.cell(MORE).child(more))
            .into_any_element()
    }

    fn row_of_a_new_variable(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let [name, value] = self.cells_of_a_new_variable(cx)?;
        let row = COLUMNS
            .row()
            .h(px(ROW_OF_A_VARIABLE))
            .border_b_1()
            .border_color(tokens(cx).line)
            .child(COLUMNS.cell(CHECK))
            .child(COLUMNS.cell(KEY).child(with_space_after(12.).child(name)))
            .child(COLUMNS.cell(VALUE).child(with_space_after(8.).child(value)));
        Some(row.into_any_element())
    }

    fn table_of_variables(
        &mut self,
        page: &Page,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let rows = self.variables().rows.len();
        let table = self.table();
        table.reach().follow(rows, table.scroll(), window, cx);
        let (document, covered) = (page.item.path.clone(), covered_in(page));
        let list = self.list_of_variables(
            move |screen, index, row, cx| {
                screen.row_of_a_variable(&document, covered.as_ref(), index, row, cx)
            },
            cx,
        );
        let header = COLUMNS.header(
            [
                SharedString::default(),
                Msg::TableKey.text(cx),
                Msg::TableValue.text(cx),
                SharedString::default(),
            ],
            HEADER,
            cx,
        );
        let is_empty = rows == 0 && self.table().is_at_rest();
        let nothing = is_empty.then(|| {
            words(Msg::EnvironmentNoVariables.text(cx))
                .px(px(16.))
                .py(px(10.))
                .text_color(tokens(cx).muted)
        });
        div()
            .id("variables-table")
            .role(Role::Table)
            .named(Msg::GroupVars.text(cx))
            .flex()
            .flex_col()
            .min_h_0()
            .font_features(gpui_kit::FontFeatures::default())
            .on_key_down(cx.listener(Self::leave_edit))
            .child(header.bg(gpui_kit::transparent_black()))
            .children(list)
            .children(nothing)
            .children(self.row_of_a_new_variable(cx))
            .into_any_element()
    }

    pub(super) fn variables_of_a_group(
        &mut self,
        page: &Page,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if let Some(text) = self.variables_as_text(page, cx) {
            return text;
        }
        let name = self.name(&page.item.name, cx).to_string();
        let hint = match GroupKind::of(&page.item.path) {
            Some(GroupKind::Folder) => Msg::GroupVarsOfAFolder { name },
            Some(GroupKind::Collection) | None => Msg::GroupVarsOfACollection { name },
        };
        div()
            .flex()
            .flex_col()
            .size_full()
            .min_h_0()
            .child(about_the_tab(&hint, cx))
            .child(self.table_of_variables(page, window, cx))
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_between()
                    .px(px(16.))
                    .py(px(10.))
                    .child(self.add_a_variable(&page.item.path, cx))
                    .child(self.text_or_table_switch(cx)),
            )
            .into_any_element()
    }
}
