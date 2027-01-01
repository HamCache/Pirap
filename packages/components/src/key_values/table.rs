use std::cell::Cell;
use std::ops::Range;
use std::rc::Rc;

use gpui_kit::base::TestSupportExt as _;
use gpui_kit::component::input::{
    Escape, IndentInline, OutdentInline, SignatureHelpNext, SignatureHelpPrevious, Textarea, Undo,
};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, AvailableSpace, ContentMask, Context, Div, ElementId, Entity, Focusable as _,
    KeyDownEvent, ListSizingBehavior, Role, SharedString, Stateful, Window, canvas, div, point, px,
    size, uniform_list,
};
use pirap_icons::Icon;
use pirap_text::{Msg, without_word_ends};
use pirap_themes::{CODE_FAMILY, tokens};

use super::row::{Cells, Column};
use super::{KeyValueColumns, KeyValues, KeyValuesEvent, RowId, RowValue};
use crate::{
    Check, Choice, Columns, Dropdown, IconButton, Named as _, Press, Track, VariableField, words,
};

const ROW: f32 = 34.;
const HEADER: f32 = 28.;
const LEFT: f32 = 4.;
const RIGHT: f32 = 5.;
const FORM_AT_LEAST: f32 = 640.;
const TEXT_AT_LEAST: f32 = 84.;
const LINE: f32 = 21.;
const FAR_ABOVE: f32 = -10_000.;

const CHECK: Track = Track::Fixed(26.);
const DELETE: Track = Track::Fixed(24.);
const KIND: Track = Track::Fixed(76.);
const TEXT: Track = Track::Share(1.);

const SHORT: Columns<4> = Columns {
    tracks: [CHECK, TEXT, TEXT, DELETE],
    padding: 12.,
    gap: 6.,
};
const USUAL: Columns<5> = Columns {
    tracks: [CHECK, TEXT, TEXT, TEXT, DELETE],
    padding: 12.,
    gap: 6.,
};
const FORM: Columns<7> = Columns {
    tracks: [CHECK, TEXT, KIND, TEXT, TEXT, TEXT, DELETE],
    padding: 12.,
    gap: 6.,
};

fn laid_out<const N: usize>(columns: &Columns<N>, cells: [AnyElement; N]) -> Div {
    let cells = cells.into_iter().enumerate();
    let row = columns.row().pr(px(RIGHT)).h(px(ROW));
    row.children(cells.map(|(column, cell)| columns.cell(column).child(cell)))
}

struct Drawn {
    id: RowId,
    number: usize,
    is_on: bool,
    is_new: bool,
    value: RowValue,
    cells: Rc<Cells>,
}

impl Drawn {
    fn element(&self, part: &'static str) -> SharedString {
        SharedString::from(format!("{part}-{}", self.id.0))
    }
}

impl KeyValues {
    fn header(&self, cx: &App) -> Stateful<Div> {
        let none = SharedString::default;
        let (key, value, about) = (
            Msg::TableKey.text(cx),
            Msg::TableValue.text(cx),
            Msg::TableAbout.text(cx),
        );
        let header = match self.columns {
            KeyValueColumns::KeyAndValue => SHORT.header([none(), key, value, none()], HEADER, cx),
            KeyValueColumns::WithDescription => {
                USUAL.header([none(), key, value, about, none()], HEADER, cx)
            }
            KeyValueColumns::Form => FORM.header(
                [
                    none(),
                    key,
                    Msg::TableKind.text(cx),
                    value,
                    about,
                    Msg::TableContentType.text(cx),
                    none(),
                ],
                HEADER,
                cx,
            ),
        };
        header.pr(px(RIGHT)).bg(gpui_kit::transparent_black())
    }

    fn field(&self, row: &Drawn, column: Column, cx: &mut Context<Self>) -> AnyElement {
        let number = row.number.to_string();
        let (part, hint, label) = match column {
            Column::Key => ("key", Msg::TableAddKey, Msg::TableKeyOf { row: number }),
            Column::Value => (
                "value",
                Msg::TableTypeValue,
                Msg::TableValueOf { row: number },
            ),
            Column::Description => (
                "description",
                Msg::TableAbout,
                Msg::TableAboutOf { row: number },
            ),
            Column::ContentType => (
                "content-type",
                Msg::TableAutomatic,
                Msg::TableContentTypeOf { row: number },
            ),
        };
        let field = VariableField::new(row.element(part), label.text(cx), row.cells.text(column))
            .hint(hint.text(cx))
            .names(&self.names)
            .in_a_cell()
            .struck(!row.is_on)
            .disabled(self.is_disabled);
        let is_words = matches!(column, Column::Description | Column::ContentType);
        let field = if is_words { field.words() } else { field };
        if column != Column::Key {
            return field.into_any_element();
        }
        let (table, id) = (cx.entity(), row.id);
        field
            .on_paste(move |clip, window, cx| {
                let Some(text) = clip.text() else {
                    return false;
                };
                table.update(cx, |table, cx| table.paste_rows(id, &text, window, cx))
            })
            .into_any_element()
    }

    fn check(&self, row: &Drawn, cx: &mut Context<Self>) -> AnyElement {
        if row.is_new {
            return div().into_any_element();
        }
        let (table, id) = (cx.entity(), row.id);
        let label = Msg::TableUseRowOf {
            row: row.number.to_string(),
        }
        .text(cx);
        let is_disabled = self.is_disabled;
        let check = Check::new(row.element("use"), label, row.is_on, move |is_on, _, cx| {
            if !is_disabled {
                table.update(cx, |table, cx| table.turn(id, is_on, cx));
            }
        });
        div().pl(px(LEFT)).child(check).into_any_element()
    }

    fn delete_button(&self, row: &Drawn, cx: &mut Context<Self>) -> AnyElement {
        if row.is_new {
            return div().into_any_element();
        }
        let id = row.id;
        let label = Msg::TableDeleteRowOf {
            row: row.number.to_string(),
        }
        .text(cx);
        IconButton::new(row.element("delete"), Icon::Close, label)
            .small()
            .disabled(self.is_disabled)
            .on_click(cx.listener(move |table, _, window, cx| table.delete(id, window, cx)))
            .into_any_element()
    }

    fn kind(&self, row: &Drawn, cx: &mut Context<Self>) -> AnyElement {
        let (table, id) = (cx.entity(), row.id);
        let choices = vec![
            Choice::new(false, Msg::TableText.text(cx), Msg::TableTextAbout.text(cx)),
            Choice::new(
                true,
                Msg::TableAttached.text(cx),
                Msg::TableAttachedAbout.text(cx),
            ),
        ];
        let is_attached = matches!(row.value, RowValue::Attached(_));
        let label = Msg::TableKindOf {
            row: row.number.to_string(),
        }
        .text(cx);
        Dropdown::new(
            row.element("kind"),
            label,
            choices,
            Some(&is_attached),
            move |is_attached, _, cx| {
                table.update(cx, |table, cx| table.attach(id, *is_attached, cx));
            },
        )
        .compact()
        .into_any_element()
    }

    fn value(&self, row: &Drawn, cx: &mut Context<Self>) -> AnyElement {
        let RowValue::Attached(path) = &row.value else {
            return self.field(row, Column::Value, cx);
        };
        let tokens = tokens(cx);
        let id = row.id;
        let (shown, label) = match path {
            Some(path) => {
                let label = Msg::TableOtherFile { file: path.clone() };
                (SharedString::from(path.clone()), label.text(cx))
            }
            None => {
                let choose = Msg::TableChooseFile.text(cx);
                (choose.clone(), choose)
            }
        };
        let (is_chosen, is_on) = (path.is_some(), row.is_on);
        Press::new(row.element("choose"), label)
            .radius(5.)
            .ring_inside()
            .disabled(self.is_disabled)
            .min_h(px(26.))
            .max_w_full()
            .px(px(4.))
            .text_color(if is_on { tokens.accent } else { tokens.muted })
            .on_click(cx.listener(move |_, _, _, cx| {
                cx.emit(KeyValuesEvent::AttachmentAsked(id));
            }))
            .child(
                words(shown)
                    .truncate()
                    .when(!is_on, |name| name.line_through())
                    .when(is_chosen, |name| {
                        name.font_family(CODE_FAMILY).text_size(px(12.5))
                    })
                    .when(!is_chosen, |name| {
                        name.font_weight(gpui_kit::FontWeight::SEMIBOLD)
                    }),
            )
            .into_any_element()
    }

    fn row(
        &mut self,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let is_new = index + 1 == self.rows.len();
        let cells = self.cells(index, window, cx);
        let row = self.rows.get(index)?;
        let row = Drawn {
            id: row.id,
            number: index + 1,
            is_on: row.data.is_on,
            is_new,
            value: row.data.value.clone(),
            cells,
        };
        let key = self.field(&row, Column::Key, cx);
        let value = self.value(&row, cx);
        let (check, delete) = (self.check(&row, cx), self.delete_button(&row, cx));
        let about =
            |table: &Self, cx: &mut Context<Self>| table.field(&row, Column::Description, cx);
        let line = match self.columns {
            KeyValueColumns::KeyAndValue => laid_out(&SHORT, [check, key, value, delete]),
            KeyValueColumns::WithDescription => {
                let about = about(self, cx);
                laid_out(&USUAL, [check, key, value, about, delete])
            }
            KeyValueColumns::Form => {
                let about = about(self, cx);
                let kind = self.kind(&row, cx);
                let content_type = self.field(&row, Column::ContentType, cx);
                laid_out(
                    &FORM,
                    [check, key, kind, value, about, content_type, delete],
                )
            }
        };
        let id = row.id;
        let line = line
            .id(ElementId::from(row.element("row")))
            .role(Role::Row)
            .border_b_1()
            .border_color(tokens(cx).line)
            .capture_action(cx.listener(|table, _: &Undo, window, cx| {
                if table.undo_removal(window, cx) {
                    cx.stop_propagation();
                }
            }))
            .capture_action(cx.listener(move |table, _: &SignatureHelpPrevious, _, cx| {
                table.move_row(id, false, cx);
                cx.stop_propagation();
            }))
            .capture_action(cx.listener(move |table, _: &SignatureHelpNext, _, cx| {
                table.move_row(id, true, cx);
                cx.stop_propagation();
            }))
            .on_key_down(cx.listener(move |table, event: &KeyDownEvent, _, cx| {
                let down = match event.keystroke.key.as_str() {
                    "down" => true,
                    "up" => false,
                    _ => return,
                };
                if event.keystroke.modifiers.alt {
                    table.move_row(id, down, cx);
                    cx.stop_propagation();
                }
            }));
        Some(line.into_any_element())
    }

    fn focused_row(&self, window: &Window, cx: &App) -> Option<usize> {
        self.rows.iter().position(|row| {
            let mut texts = row.cells.iter().flat_map(|cells| &cells.texts);
            texts.any(|text| text.read(cx).focus_handle(cx).is_focused(window))
        })
    }

    fn keep_typing_alive(
        &self,
        drawn: Rc<Cell<Range<usize>>>,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement + use<>> {
        let index = self.focused_row(window, cx)?;
        let table = cx.entity();
        let keeper = canvas(
            move |bounds, window, cx| {
                if drawn.take().contains(&index) {
                    return None;
                }
                let mut row = table.update(cx, |table, cx| table.row(index, window, cx))?;
                let out_of_sight = point(bounds.left(), px(FAR_ABOVE));
                let space = size(
                    AvailableSpace::Definite(bounds.size.width),
                    AvailableSpace::Definite(px(ROW)),
                );
                row.prepaint_as_root(out_of_sight, space, window, cx);
                Some(row)
            },
            |_, row, window, cx| {
                if let Some(mut row) = row {
                    let nowhere = Some(ContentMask::default());
                    window.with_content_mask(nowhere, |window| row.paint(window, cx));
                }
            },
        );
        Some(keeper.absolute().top_0().left_0().w_full().h(px(0.)))
    }

    fn table(&mut self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        self.reach.follow(self.rows.len(), &self.scroll, window, cx);
        let (table, reach) = (cx.entity(), self.reach.clone());
        let drawn = Rc::new(Cell::new(0..0));
        let keeper = self.keep_typing_alive(drawn.clone(), window, cx);
        let list = uniform_list(
            "rows",
            self.rows.len(),
            move |range: Range<usize>, window, cx| {
                drawn.set(range.clone());
                reach.rows(range, cx, |index, cx| {
                    table.update(cx, |table, cx| table.row(index, window, cx))
                })
            },
        )
        .with_sizing_behavior(ListSizingBehavior::Infer)
        .flex_shrink(1.)
        .min_h_0()
        .track_scroll(&self.scroll);
        let at_least = match self.columns {
            KeyValueColumns::Form => FORM_AT_LEAST,
            KeyValueColumns::KeyAndValue | KeyValueColumns::WithDescription => 0.,
        };
        let rows = div()
            .relative()
            .flex()
            .flex_col()
            .w_full()
            .min_w(px(at_least))
            .min_h_0()
            .child(self.header(cx))
            .child(list)
            .children(keeper);
        div()
            .id(self.id.clone())
            .test_support()
            .role(Role::Table)
            .named(self.label.clone())
            .flex()
            .flex_col()
            .w_full()
            .min_h_0()
            .overflow_x_scroll()
            .child(rows)
            .into_any_element()
    }

    fn hear_an_escape(&mut self) {
        if let Some(text) = &mut self.text {
            text.leaves_with_tab = true;
        }
    }

    fn leave_the_text(&self, forward: bool, window: &mut Window, cx: &mut App) {
        if !self.text.as_ref().is_some_and(|text| text.leaves_with_tab) {
            return;
        }
        cx.stop_propagation();
        if forward {
            window.focus_next(cx);
        } else {
            window.focus_prev(cx);
        }
    }

    fn text_area(&self, window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let text = self.text.as_ref()?;
        let (state, lines) = (&text.state, text.lines as f32);
        let tokens = tokens(cx);
        let label = Msg::TableTextLabel {
            label: self.label.to_string(),
        };
        let edge = if state.focus_handle(cx).is_focused(window) {
            tokens.accent
        } else {
            tokens.line
        };
        let area = Textarea::new(state)
            .aria_label(without_word_ends(&label.text(cx)))
            .appearance(false)
            .disabled(self.is_disabled)
            .h_full()
            .text_size(px(12.5))
            .line_height(px(LINE))
            .font_family(CODE_FAMILY);
        let frame = div()
            .id(SharedString::from(format!("{}-text", self.id)))
            .test_support()
            .capture_action(cx.listener(|table, _: &Escape, _, _| table.hear_an_escape()))
            .capture_action(cx.listener(|table, _: &IndentInline, window, cx| {
                table.leave_the_text(true, window, cx);
            }))
            .capture_action(cx.listener(|table, _: &OutdentInline, window, cx| {
                table.leave_the_text(false, window, cx);
            }))
            .flex_shrink(1.)
            .min_h(px(TEXT_AT_LEAST))
            .h(px((lines * LINE + 2. * LINE).max(TEXT_AT_LEAST)))
            .mx(px(16.))
            .mb(px(10.))
            .rounded(px(8.))
            .border_1()
            .border_color(edge)
            .bg(tokens.sunk)
            .child(area);
        Some(frame.into_any_element())
    }
}

impl Render for KeyValues {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.text_area(window, cx)
            .unwrap_or_else(|| self.table(window, cx))
    }
}

pub fn text_switch(table: &Entity<KeyValues>, cx: &App) -> Option<impl IntoElement + use<>> {
    if !table.read(cx).can_be_text() {
        return None;
    }
    let is_text = table.read(cx).is_text();
    let label = if is_text {
        Msg::TableAsTable.text(cx)
    } else {
        Msg::TableAsText.text(cx)
    };
    let id = SharedString::from(format!("{}-switch", table.read(cx).id));
    let table = table.clone();
    let switch = Press::new(id, label.clone())
        .radius(4.)
        .flex_none()
        .text_color(tokens(cx).accent)
        .font_weight(gpui_kit::FontWeight::SEMIBOLD)
        .on_click(move |_, window, cx| {
            table.update(cx, |table, cx| {
                table.show_as_text(!is_text, window, cx);
            });
        })
        .child(words(label));
    Some(switch)
}
