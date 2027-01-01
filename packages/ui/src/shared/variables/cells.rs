use std::ops::Range;

use gpui_kit::base::TestSupportExt as _;
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Context, Div, ElementId, FontWeight, ListSizingBehavior, Rgba, Role,
    SharedString, div, px, uniform_list,
};
use pirap_components::{Button, Field, IconButton, Named as _, Press, TextArea, code, dot, words};
use pirap_domain::DocPath;
use pirap_icons::Icon;
use pirap_text::Msg;
use pirap_themes::{code_font, tokens};

use super::{Cell, Editing, EditsVariables};
use crate::screens::environment::model::{Shown, VariableKind, VariableRow};
use crate::shared::Command;

pub const HIDDEN_VALUE: &str = "••••••••••••";
pub const ROW_OF_A_VARIABLE: f32 = 42.;
const LINE_BREAK: &str = "↵";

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

#[derive(Default)]
pub struct ValueLook {
    pub labels: Vec<AnyElement>,
    pub warns_of_a_missing_value: bool,
}

pub fn with_space_after(space: f32) -> Div {
    div().flex().flex_1().items_center().min_w_0().pr(px(space))
}

fn text_to_read(text: SharedString, row: &VariableRow, cx: &App) -> AnyElement {
    let muted = tokens(cx).muted;
    code(text)
        .truncate()
        .when(row.is_off, |text| text.text_color(muted))
        .into_any_element()
}

fn shown_text(shown: &Shown, cx: &App) -> SharedString {
    match shown {
        Shown::Plain(value) => in_one_line(value),
        Shown::Hidden => HIDDEN_VALUE.into(),
        Shown::Missing => Msg::EnvironmentMissing.text(cx),
        Shown::Revealed(value) => in_one_line(value.expose()),
    }
}

pub fn secret_label(cx: &App) -> AnyElement {
    let violet = tokens(cx).violet;
    marked(Icon::Lock, Msg::EnvironmentSecret, violet, cx)
}

pub fn marked(icon: Icon, message: Msg, ink: Rgba, cx: &App) -> AnyElement {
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

pub fn this_mac_label(cx: &App) -> AnyElement {
    words(Msg::EnvironmentLocal.text(cx))
        .whitespace_nowrap()
        .text_color(tokens(cx).accent)
        .font_weight(FontWeight::SEMIBOLD)
        .into_any_element()
}

pub fn code_text(text: impl Into<SharedString>) -> impl IntoElement {
    words(text).font(code_font()).truncate()
}

pub trait ShowsVariables: EditsVariables {
    fn editable(
        &self,
        id: impl Into<ElementId>,
        label: Msg,
        content: AnyElement,
        cell: Cell,
        cx: &Context<Self>,
    ) -> Press {
        let shown = self.variables();
        let document = shown.document.cloned();
        Press::new(id, label.text(cx))
            .radius(5.)
            .flex_shrink(1.)
            .min_w_0()
            .min_h(px(26.))
            .disabled(shown.is_read_only)
            .on_click(cx.listener(move |screen, _, window, cx| {
                if let Some(document) = document.clone() {
                    screen.start_edit(document, cell.clone(), window, cx);
                }
            }))
            .child(content)
    }

    fn name_cell(&self, index: usize, row: &VariableRow, cx: &Context<Self>) -> AnyElement {
        let cell = Cell::Name(row.name.clone());
        match self.edited(&cell) {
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
                .child(self.editable(
                    ("variable-name", index),
                    Msg::EnvironmentEditName,
                    text_to_read(row.name.to_string().into(), row, cx),
                    cell,
                    cx,
                ))
                .children(row.is_edited.then(|| {
                    dot(cx)
                        .id(("edited", index))
                        .role(Role::Status)
                        .named(Msg::EnvironmentEdited.text(cx))
                        .test_support()
                }))
                .into_any_element(),
        }
    }

    fn value_cell(
        &self,
        document: &DocPath,
        index: usize,
        row: &VariableRow,
        look: ValueLook,
        cx: &Context<Self>,
    ) -> AnyElement {
        let cell = Cell::Value(row.name.clone());
        let Some(editing) = self.edited(&cell) else {
            return self.value_to_read(document, index, row, look, cx);
        };
        let name = row.name.to_string();
        div()
            .w_full()
            .child(value_field(
                format!("edit-value-{index}"),
                Msg::EnvironmentEditValue { name }.text(cx),
                editing,
                cx,
            ))
            .into_any_element()
    }

    fn value_to_read(
        &self,
        document: &DocPath,
        index: usize,
        row: &VariableRow,
        look: ValueLook,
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
                    let mut rows = screen.rows_of_variables().iter_mut();
                    let open = rows
                        .find(|row| row.name == name && matches!(row.value, Shown::Revealed(_)));
                    if let Some(row) = open {
                        row.value = Shown::Hidden;
                        cx.notify();
                    } else {
                        let command = Command::RevealSecret {
                            document: document.clone(),
                            name: name.clone(),
                        };
                        screen.outbox().send(command, cx);
                    }
                }))
        });
        let copied = self
            .table()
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
            screen.outbox().send(command.clone(), cx);
        }));
        let tokens = tokens(cx);
        let value = if look.warns_of_a_missing_value && !has_value {
            marked(Icon::Warning, Msg::EnvironmentMissing, tokens.red, cx)
        } else {
            text_to_read(shown_text(&row.value, cx), row, cx)
        };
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
            .child(
                self.editable(
                    ("variable-value", index),
                    Msg::EnvironmentEditValue { name },
                    value,
                    Cell::Value(row.name.clone()),
                    cx,
                )
                .flex_1()
                .justify_start()
                .flex_wrap()
                .content_center()
                .gap_x(px(8.))
                .when(!look.labels.is_empty(), |value| value.line_height(px(18.)))
                .children(look.labels)
                .min_h(px(34.)),
            )
            .children(tip)
            .children(eye)
            .children(has_value.then_some(copy))
            .into_any_element()
    }

    fn cells_of_a_new_variable(&self, cx: &Context<Self>) -> Option<[AnyElement; 2]> {
        let editing = self.edited(&Cell::New)?;
        let name = Field::new(
            "new-variable-name",
            Msg::EnvironmentEditName.text(cx),
            &editing.name,
        )
        .code()
        .wrong(editing.is_wrong)
        .w_full();
        let value = value_field(
            "new-variable-value",
            Msg::EnvironmentValue.text(cx),
            editing,
            cx,
        );
        Some([name.into_any_element(), value.into_any_element()])
    }

    fn add_a_variable(&self, document: &DocPath, cx: &Context<Self>) -> Button {
        let document = document.clone();
        Button::new("add-variable", Msg::EnvironmentAdd.text(cx))
            .icon(Icon::Plus)
            .disabled(self.variables().is_read_only)
            .on_click(cx.listener(move |screen, _, window, cx| {
                screen.start_edit(document.clone(), Cell::New, window, cx);
            }))
    }

    fn list_of_variables(
        &self,
        draw: impl Fn(&mut Self, usize, &VariableRow, &mut Context<Self>) -> AnyElement + 'static,
        cx: &Context<Self>,
    ) -> Option<AnyElement> {
        let rows = self.variables().rows.len();
        let screen = cx.entity();
        let reach = self.table().reach.clone();
        let list = uniform_list("variables", rows, move |range: Range<usize>, _, cx| {
            reach.rows(range, cx, |index, cx| {
                screen.update(cx, |screen, cx| {
                    let row = screen.variables().rows.get(index).cloned()?;
                    Some(draw(screen, index, &row, cx))
                })
            })
        })
        .with_sizing_behavior(ListSizingBehavior::Infer)
        .flex_shrink(1.)
        .min_h_0()
        .track_scroll(&self.table().scroll);
        (rows > 0).then(|| list.into_any_element())
    }
}

impl<Screen: EditsVariables> ShowsVariables for Screen {}
