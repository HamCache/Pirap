use std::ops::Range;

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Context, FontWeight, KeyDownEvent, ListSizingBehavior, MouseButton,
    MouseDownEvent, Rgba, Role, SharedString, Window, div, px, uniform_list,
};
use pirap_domain::{DocPath, SecretValue, VarName};

use super::menus::MenuOf;
use super::{Cell, Editing, EnvironmentScreen};
use crate::icons::Icon;
use crate::model::{Command, NewVariable, Shown, Source, VariableEdit, VariableKind, VariableRow};
use crate::parts::{
    Button, ButtonKind, Columns, Field, IconButton, Press, Track, code, dot, rich, words,
};
use crate::text::Msg;
use crate::theme::{code_font, tokens};

pub(super) const HIDDEN_VALUE: &str = "••••••••••••";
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

fn shown_text(shown: &Shown, cx: &App) -> SharedString {
    match shown {
        Shown::Plain(value) => value.clone(),
        Shown::Hidden => HIDDEN_VALUE.into(),
        Shown::Missing => Msg::EnvironmentMissing.text(cx),
        Shown::Revealed(value) => value.expose().to_owned().into(),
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
    pub(super) fn start_edit(
        &mut self,
        document: DocPath,
        cell: Cell,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (name, value) = match &cell {
            Cell::Name(name) => (name.to_string(), String::new()),
            Cell::Value(name) => {
                let value = self
                    .model
                    .rows
                    .iter()
                    .find(|row| row.name == *name)
                    .map(|row| match &row.value {
                        Shown::Plain(value) => value.to_string(),
                        Shown::Revealed(value) => value.expose().to_owned(),
                        Shown::Hidden | Shown::Missing => String::new(),
                    });
                (String::new(), value.unwrap_or_default())
            }
            Cell::New => (String::new(), String::new()),
        };
        let name = cx.new(|cx| InputState::new(window, cx).default_value(name));
        let value = cx.new(|cx| InputState::new(window, cx).default_value(value));
        let first = if matches!(cell, Cell::Value(_)) {
            &value
        } else {
            &name
        };
        first.update(cx, |input, cx| input.focus(window, cx));
        let on_event = |screen: &mut Self,
                        _: gpui_kit::Entity<InputState>,
                        event: &InputEvent,
                        window: &mut Window,
                        cx: &mut Context<Self>| {
            match event {
                InputEvent::PressEnter { .. } => screen.finish_edit(window, cx),
                InputEvent::Change => {
                    if let Some(editing) = &mut screen.editing {
                        editing.is_wrong = false;
                    }
                }
                InputEvent::Blur => cx.on_next_frame(window, |screen, window, cx| {
                    let is_inside = screen.editing.as_ref().is_some_and(|editing| {
                        [&editing.name, &editing.value].into_iter().any(|input| {
                            gpui_kit::Focusable::focus_handle(input.read(cx), cx).is_focused(window)
                        })
                    });
                    if !is_inside {
                        screen.finish_edit(window, cx);
                    }
                }),
                InputEvent::Focus => {}
            }
        };
        let typing = [
            cx.subscribe_in(&name, window, move |screen, input, event, window, cx| {
                on_event(screen, input.clone(), event, window, cx);
            }),
            cx.subscribe_in(&value, window, move |screen, input, event, window, cx| {
                on_event(screen, input.clone(), event, window, cx);
            }),
        ];
        self.editing = Some(Editing {
            document,
            cell,
            name,
            value,
            is_wrong: false,
            _typing: typing,
        });
        cx.notify();
    }

    fn finish_edit(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        let Some(editing) = &mut self.editing else {
            return;
        };
        let typed_name = editing.name.read(cx).value().trim().to_owned();
        let typed_value = editing.value.read(cx).value().to_string();
        let document = editing.document.clone();
        let rows = &self.model.rows;
        let command = match editing.cell.clone() {
            Cell::Name(name) if typed_name == name.to_string() => None,
            Cell::Name(name) => match VarName::parse(&typed_name) {
                Ok(new) if rows.iter().all(|row| row.name != new) => Some(Command::EditVariable {
                    document,
                    name,
                    edit: VariableEdit::Rename(new),
                }),
                Ok(_) | Err(_) => {
                    editing.is_wrong = true;
                    cx.notify();
                    return;
                }
            },
            Cell::Value(name) => {
                let before = rows.iter().find(|row| row.name == name);
                let is_same = before.is_none_or(|row| match &row.value {
                    Shown::Plain(value) => *value == typed_value,
                    Shown::Revealed(value) => value.expose() == typed_value,
                    Shown::Hidden | Shown::Missing => typed_value.is_empty(),
                });
                (!is_same).then(|| Command::EditVariable {
                    document,
                    name,
                    edit: VariableEdit::Value(SecretValue::new(typed_value)),
                })
            }
            Cell::New if typed_name.is_empty() && typed_value.is_empty() => None,
            Cell::New => match VarName::parse(&typed_name) {
                Ok(name) if rows.iter().all(|row| row.name != name) => Some(Command::AddVariable {
                    document,
                    variable: NewVariable {
                        name,
                        value: SecretValue::new(typed_value),
                    },
                }),
                Ok(_) | Err(_) => {
                    editing.is_wrong = true;
                    cx.notify();
                    return;
                }
            },
        };
        self.editing = None;
        if let Some(command) = command {
            self.outbox.send(command, cx);
        }
        cx.notify();
    }

    fn leave_edit(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        if event.keystroke.key == "escape" && self.editing.take().is_some() {
            cx.stop_propagation();
            cx.notify();
        }
    }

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
        let edited = |cell: &Cell| {
            self.editing
                .as_ref()
                .filter(|editing| editing.cell == *cell && editing.document == *document)
        };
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
        let name_side = match edited(&name_cell) {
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
                        .aria_label(Msg::EnvironmentEdited.text(cx))
                }))
                .into_any_element(),
        };
        let value_side = match edited(&value_cell) {
            Some(editing) => Field::new(
                format!("edit-value-{index}"),
                Msg::EnvironmentEditValue { name: name.clone() }.text(cx),
                &editing.value,
            )
            .code()
            .w_full()
            .mr(px(32.))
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
            .when(!is_read_only, |line| {
                line.on_mouse_down(
                    MouseButton::Right,
                    cx.listener(move |screen, event: &MouseDownEvent, window, cx| {
                        screen.open_menu_at(of.clone(), event.position, window, cx);
                    }),
                )
            })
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
            .child(editable(
                "variable-value",
                Msg::EnvironmentEditValue { name },
                shown_text(&row.value, cx),
                cell,
            ))
            .child(div().flex_1())
            .children(tip)
            .children(eye)
            .children(has_value.then_some(copy))
            .into_any_element()
    }

    fn new_row(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let editing = self
            .editing
            .as_ref()
            .filter(|editing| editing.cell == Cell::New)?;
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
                .child(
                    COLUMNS.cell(1).pr(px(32.)).child(
                        Field::new(
                            "new-variable-value",
                            Msg::EnvironmentValue.text(cx),
                            &editing.value,
                        )
                        .code()
                        .w_full(),
                    ),
                )
                .into_any_element(),
        )
    }

    pub(super) fn table(&mut self, document: &DocPath, cx: &mut Context<Self>) -> AnyElement {
        let tokens = tokens(cx);
        let screen = cx.entity();
        let shown = document.clone();
        let rows = self.model.rows.len();
        let list = uniform_list("variables", rows, move |range: Range<usize>, _, cx| {
            screen.update(cx, |screen, cx| {
                range
                    .map(|index| {
                        let row = screen.model.rows[index].clone();
                        screen.row(&shown, index, &row, cx)
                    })
                    .collect::<Vec<_>>()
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
            .aria_label(Msg::EnvironmentLabel.text(cx))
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
