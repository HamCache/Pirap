use std::ops::Range;

use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Context, FontWeight, ListSizingBehavior, MouseButton, MouseDownEvent, Rgba,
    Role, SharedString, div, px, uniform_list,
};
use pirap_components::{
    Button, ButtonKind, Columns, Field, IconButton, Named as _, Press, TextArea, Track, code, dot,
    rich, words,
};
use pirap_domain::DocPath;
use pirap_icons::Icon;
use pirap_text::Msg;
use pirap_themes::{code_font, tokens};

use super::EnvironmentScreen;
use super::editing::{Cell, Editing};
use super::menus::MenuOf;
use crate::screens::environment::model::{Shown, Source, VariableKind, VariableRow};
use crate::shared::Command;

pub(super) const HIDDEN_VALUE: &str = "••••••••••••";
const LINE_BREAK: &str = "↵";
const ROW: f32 = 42.;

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

fn in_one_line(text: &str) -> SharedString {
    text.replace("\r\n", LINE_BREAK)
        .replace(['\r', '\n'], LINE_BREAK)
        .into()
}

fn value_field(
    id: impl Into<SharedString>,
    label: SharedString,
    editing: &Editing,
    cx: &App,
) -> TextArea {
    let has_lines = editing.value.read(cx).value().contains(['\r', '\n']);
    TextArea::new(id, label, &editing.value)
        .code()
        .floating()
        .note(has_lines.then(|| Msg::EnvironmentLinesHint.text(cx)))
}

fn shown_text(shown: &Shown, cx: &App) -> SharedString {
    match shown {
        Shown::Plain(value) => in_one_line(value),
        Shown::Hidden => HIDDEN_VALUE.into(),
        Shown::Missing => Msg::EnvironmentMissing.text(cx),
        Shown::Revealed(value) => in_one_line(value.expose()),
    }
}

pub(super) fn secret_label(cx: &App) -> AnyElement {
    let violet = tokens(cx).violet;
    marked(Icon::Lock, Msg::EnvironmentSecret, violet, cx)
}

pub(super) fn marked(icon: Icon, message: Msg, ink: Rgba, cx: &App) -> AnyElement {
    div()
        .flex()
        .items_center()
        .gap(px(5.))
        .text_color(ink)
        .font_weight(FontWeight::SEMIBOLD)
        .child(icon.sized(16.).text_color(ink))
        .child(words(message.text(cx)).whitespace_nowrap())
        .into_any_element()
}

pub(super) fn this_mac_label(cx: &App) -> AnyElement {
    words(Msg::EnvironmentLocal.text(cx))
        .whitespace_nowrap()
        .text_color(tokens(cx).accent)
        .font_weight(FontWeight::SEMIBOLD)
        .into_any_element()
}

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
        let is_faint = row.is_off;
        let is_read_only = self.model.is_read_only();
        let (name_cell, value_cell) = (Cell::Name(row.name.clone()), Cell::Value(row.name.clone()));
        let editable = |id: &'static str, label: Msg, text: SharedString, cell: Cell| {
            let document = document.clone();
            Press::new((id, index), label.text(cx))
                .radius(5.)
                .flex_shrink(1.)
                .min_w_0()
                .min_h(px(26.))
                .disabled(is_read_only)
                .on_click(cx.listener(move |screen, _, window, cx| {
                    screen.start_edit(document.clone(), cell.clone(), window, cx);
                }))
                .child(
                    code(text)
                        .truncate()
                        .when(is_faint, |text| text.text_color(tokens.muted)),
                )
        };
        let name_side = match self.edited(&name_cell) {
            Some(editing) => Field::new(
                format!("edit-name-{index}"),
                Msg::EnvironmentEditName.text(cx),
                &editing.name,
            )
            .code()
            .wrong(editing.is_wrong)
            .w_full()
            .mr(px(12.))
            .into_any_element(),
            None => div()
                .flex()
                .items_center()
                .gap(px(7.))
                .min_w_0()
                .pr(px(8.))
                .child(editable(
                    "variable-name",
                    Msg::EnvironmentEditName,
                    name.clone().into(),
                    name_cell,
                ))
                .children(row.is_edited.then(|| {
                    dot(cx)
                        .id(("edited", index))
                        .role(Role::Status)
                        .named(Msg::EnvironmentEdited.text(cx))
                }))
                .into_any_element(),
        };
        let value_side = match self.edited(&value_cell) {
            Some(editing) => div()
                .w_full()
                .mr(px(32.))
                .child(value_field(
                    format!("edit-value-{index}"),
                    Msg::EnvironmentEditValue { name: name.clone() }.text(cx),
                    editing,
                    cx,
                ))
                .into_any_element(),
            None => self.value(document, index, row, editable, value_cell, cx),
        };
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
            .h(px(ROW))
            .border_b_1()
            .border_color(tokens.line)
            .hover(|style| style.bg(tokens.sunk))
            .child(COLUMNS.cell(0).child(name_side))
            .child(COLUMNS.cell(1).child(value_side))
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

    fn value(
        &self,
        document: &DocPath,
        index: usize,
        row: &VariableRow,
        editable: impl Fn(&'static str, Msg, SharedString, Cell) -> Press,
        cell: Cell,
        cx: &Context<Self>,
    ) -> AnyElement {
        let name = row.name.to_string();
        let has_value = row.value != Shown::Missing;
        let eye = (row.kind == VariableKind::Secret && has_value).then(|| {
            let is_open = matches!(row.value, Shown::Revealed(_));
            let (icon, label) = if is_open {
                (Icon::EyeOff, Msg::EnvironmentHide { name: name.clone() })
            } else {
                (Icon::Eye, Msg::EnvironmentShow { name: name.clone() })
            };
            let (document, name) = (document.clone(), row.name.clone());
            IconButton::new(("reveal", index), icon, label.text(cx))
                .on(is_open)
                .on_click(cx.listener(move |screen, _, _, cx| {
                    let open =
                        screen.model.rows.iter_mut().find(|row| {
                            row.name == name && matches!(row.value, Shown::Revealed(_))
                        });
                    if let Some(row) = open {
                        row.value = Shown::Hidden;
                        cx.notify();
                    } else {
                        let command = Command::RevealSecret {
                            document: document.clone(),
                            name: name.clone(),
                        };
                        screen.outbox.send(command, cx);
                    }
                }))
        });
        let copied = self
            .copied
            .as_ref()
            .filter(|(copied, _)| *copied == row.name)
            .map(|(_, is_done)| *is_done);
        let command = Command::CopyVariable {
            document: document.clone(),
            name: row.name.clone(),
        };
        let icon = if copied == Some(true) {
            Icon::Check
        } else {
            Icon::Copy
        };
        let copy = IconButton::new(
            ("copy", index),
            icon,
            Msg::EnvironmentCopy { name: name.clone() }.text(cx),
        )
        .on(copied == Some(true))
        .on_click(cx.listener(move |screen, _, _, cx| {
            screen.outbox.send(command.clone(), cx);
        }));
        let tokens = tokens(cx);
        let tip = copied.map(|is_done| {
            let message = if is_done {
                Msg::CommonCopied
            } else {
                Msg::CommonCopyFailed
            };
            div()
                .id(("copied", index))
                .role(Role::Status)
                .px(px(9.))
                .py(px(3.))
                .rounded(px(6.))
                .bg(tokens.ink)
                .text_color(tokens.panel)
                .text_size(px(12.))
                .child(words(message.text(cx)).whitespace_nowrap())
        });
        div()
            .flex()
            .flex_1()
            .items_center()
            .min_w_0()
            .gap(px(4.))
            .pr(px(32.))
            .child(
                editable(
                    "variable-value",
                    Msg::EnvironmentEditValue { name },
                    shown_text(&row.value, cx),
                    cell,
                )
                .flex_1()
                .justify_start()
                .min_h(px(34.)),
            )
            .children(tip)
            .children(eye)
            .children(has_value.then_some(copy))
            .into_any_element()
    }

    fn new_row(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let editing = self.edited(&Cell::New)?;
        let tokens = tokens(cx);
        Some(
            COLUMNS
                .row()
                .h(px(ROW))
                .border_b_1()
                .border_color(tokens.line)
                .child(
                    COLUMNS.cell(0).pr(px(12.)).child(
                        Field::new(
                            "new-variable-name",
                            Msg::EnvironmentEditName.text(cx),
                            &editing.name,
                        )
                        .code()
                        .wrong(editing.is_wrong)
                        .w_full(),
                    ),
                )
                .child(COLUMNS.cell(1).pr(px(32.)).child(value_field(
                    "new-variable-value",
                    Msg::EnvironmentValue.text(cx),
                    editing,
                    cx,
                )))
                .into_any_element(),
        )
    }

    pub(super) fn table(&mut self, document: &DocPath, cx: &mut Context<Self>) -> AnyElement {
        let tokens = tokens(cx);
        let screen = cx.entity();
        let shown = document.clone();
        let rows = self.model.rows.len();
        let reach = self.reach.clone();
        let list = uniform_list("variables", rows, move |range: Range<usize>, _, cx| {
            reach.rows(range, cx, |index, cx| {
                let row = screen.update(cx, |screen, cx| {
                    let row = screen.model.rows[index].clone();
                    screen.row(&shown, index, &row, cx)
                });
                Some(row)
            })
        })
        .with_sizing_behavior(ListSizingBehavior::Infer)
        .flex_shrink(1.)
        .min_h_0()
        .track_scroll(&self.scroll);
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
        let add = document.clone();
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
            .children((rows > 0).then_some(list))
            .children((rows == 0).then(|| {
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
                    .child(
                        Button::new("add-variable", Msg::EnvironmentAdd.text(cx))
                            .icon(Icon::Plus)
                            .disabled(self.model.is_read_only())
                            .on_click(cx.listener(move |screen, _, window, cx| {
                                screen.start_edit(add.clone(), Cell::New, window, cx);
                            })),
                    ),
            )
            .child(secrets)
            .child(locals)
            .into_any_element()
    }
}

pub(super) fn code_text(text: impl Into<SharedString>) -> impl IntoElement {
    words(text).font(code_font()).truncate()
}
