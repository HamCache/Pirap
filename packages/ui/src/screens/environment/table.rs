use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Context, MouseButton, MouseDownEvent, Role, SharedString, div, px,
};
use pirap_components::{Button, ButtonKind, Columns, Named as _, Track, rich, words};
use pirap_domain::DocPath;
use pirap_icons::Icon;
use pirap_text::Msg;
use pirap_themes::tokens;

use super::EnvironmentScreen;
use super::menus::MenuOf;
use crate::screens::environment::model::{Source, VariableKind, VariableRow};
use crate::shared::Command;
use crate::shared::variables::{
    EditsVariables as _, OpensMenus as _, ROW_OF_A_VARIABLE, ShowsVariables as _, ValueLook,
    secret_label, this_mac_label, with_space_after,
};

const COLUMNS: Columns<5> = Columns {
    tracks: [
        Track::Share(162.),
        Track::Share(425.),
        Track::Fixed(125.),
        Track::Fixed(210.),
        Track::Fixed(30.),
    ],
    padding: 16.,
    gap: 0.,
};

fn kind_label(row: &VariableRow, cx: &App) -> AnyElement {
    if row.is_off {
        return words(Msg::EnvironmentOff.text(cx))
            .text_color(tokens(cx).muted)
            .into_any_element();
    }
    match row.kind {
        VariableKind::Normal => words(Msg::EnvironmentNormal.text(cx)).into_any_element(),
        VariableKind::ThisMacOnly => this_mac_label(cx),
        VariableKind::Secret => secret_label(cx),
    }
}

fn source_label(source: &Source, cx: &App) -> SharedString {
    match source {
        Source::Typed => Msg::EnvironmentTyped.text(cx),
        Source::Script => Msg::EnvironmentScript.text(cx),
        Source::ScriptLabelled => Msg::EnvironmentScriptSecret.text(cx),
        Source::ScriptSaved => Msg::EnvironmentScriptSaved.text(cx),
        Source::File(_, shown) => shown.clone(),
    }
}

impl EnvironmentScreen {
    fn row(
        &self,
        document: &DocPath,
        index: usize,
        row: &VariableRow,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let tokens = tokens(cx);
        let name = row.name.to_string();
        let name_of_row = SharedString::from(name.clone());
        let is_read_only = self.model.is_read_only();
        let save = row.is_from_script.then(|| {
            let command = Command::SaveLocalValue {
                document: document.clone(),
                name: row.name.clone(),
            };
            Button::new(("save-local", index), Msg::EnvironmentSaveLocal.text(cx))
                .kind(ButtonKind::Quiet)
                .disabled(is_read_only)
                .accessibility_label(Msg::EnvironmentSaveLocalLabel { name }.text(cx))
                .on_click(cx.listener(move |screen, _, _, cx| {
                    screen.outbox.send(command.clone(), cx);
                }))
        });
        let of = MenuOf::Variable(row.name.clone());
        let more = self.more_button(("variable-menu", index), &of, name_of_row, is_read_only, cx);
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
            .child(COLUMNS.cell(0).child(self.name_cell(index, row, cx)))
            .child(
                COLUMNS
                    .cell(1)
                    .child(with_space_after(32.).child(self.value_cell(
                        document,
                        index,
                        row,
                        ValueLook::default(),
                        cx,
                    ))),
            )
            .child(COLUMNS.cell(2).child(kind_label(row, cx)))
            .child(
                COLUMNS
                    .cell(3)
                    .justify_between()
                    .gap(px(8.))
                    .text_color(tokens.muted)
                    .pr(px(8.))
                    .child(words(source_label(&row.source, cx)).truncate())
                    .children(save),
            )
            .child(COLUMNS.cell(4).child(more))
            .into_any_element()
    }

    fn new_row(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let [name, value] = self.cells_of_a_new_variable(cx)?;
        Some(
            COLUMNS
                .row()
                .h(px(ROW_OF_A_VARIABLE))
                .border_b_1()
                .border_color(tokens(cx).line)
                .child(COLUMNS.cell(0).pr(px(12.)).child(name))
                .child(COLUMNS.cell(1).pr(px(32.)).child(value))
                .into_any_element(),
        )
    }

    pub(super) fn table_of(&mut self, document: &DocPath, cx: &mut Context<Self>) -> AnyElement {
        let tokens = tokens(cx);
        let shown = document.clone();
        let list = self.list_of_variables(
            move |screen, index, row, cx| screen.row(&shown, index, row, cx),
            cx,
        );
        let header = COLUMNS.header(
            [
                Msg::EnvironmentName.text(cx),
                Msg::EnvironmentValue.text(cx),
                Msg::EnvironmentKind.text(cx),
                Msg::EnvironmentSource.text(cx),
                SharedString::default(),
            ],
            32.,
            cx,
        );
        let foot = |icon: Icon, message: Msg| {
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(7.))
                .px(px(16.))
                .pb(px(10.))
                .text_color(tokens.muted)
                .child(icon.sized(16.).text_color(tokens.muted))
                .child(rich(&message, cx).flex_1().min_w_0())
        };
        let secrets = foot(
            Icon::Lock,
            Msg::EnvironmentSecretsAt {
                file: document.secret_file(),
            },
        );
        let locals = foot(
            Icon::Sliders,
            Msg::EnvironmentLocalsAt {
                file: document.local_file(),
            },
        );
        div()
            .id("variables-table")
            .role(Role::Table)
            .named(Msg::EnvironmentLabel.text(cx))
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .font_features(gpui_kit::FontFeatures::default())
            .on_key_down(cx.listener(Self::leave_edit))
            .child(header)
            .children(list)
            .children(self.model.rows.is_empty().then(|| {
                words(Msg::EnvironmentNoVariables.text(cx))
                    .px(px(16.))
                    .py(px(10.))
                    .text_color(tokens.muted)
            }))
            .children(self.new_row(cx))
            .child(
                div()
                    .flex()
                    .flex_none()
                    .px(px(16.))
                    .pt(px(12.))
                    .pb(px(22.))
                    .child(self.add_a_variable(document, cx)),
            )
            .child(secrets)
            .child(locals)
            .into_any_element()
    }
}
