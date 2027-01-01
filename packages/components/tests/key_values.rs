mod common;

use gpui_kit::prelude::*;
use gpui_kit::test::{TestQueryExt as _, TestWindowExt as _};
use gpui_kit::{
    ClipboardItem, Context, Entity, ScrollDelta, Subscription, TestAppContext, Window, div, point,
    px,
};
use pirap_components::{
    KeyValue, KeyValueColumns, KeyValues, KeyValuesEvent, RowValue, VariableEvent, text_switch,
};

use common::{Page, middle, open};

struct Form {
    table: Entity<KeyValues>,
    heard: Vec<KeyValuesEvent>,
    _hears: Subscription,
}

impl Form {
    fn new(columns: KeyValueColumns, rows: Vec<KeyValue>, cx: &mut Context<Self>) -> Self {
        let table = cx.new(|_| KeyValues::new("params", "Query params", columns, rows));
        let hears = cx.subscribe(&table, |form, _, event: &KeyValuesEvent, _| {
            form.heard.push(event.clone());
        });
        Self {
            table,
            heard: Vec::new(),
            _hears: hears,
        }
    }
}

impl Render for Form {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .flex()
            .flex_col()
            .children(text_switch(&self.table, cx))
            .child(self.table.clone())
    }
}

fn row(key: &str, value: &str, description: &str) -> KeyValue {
    KeyValue {
        description: description.to_owned(),
        ..KeyValue::new(key, value)
    }
}

fn off(row: KeyValue) -> KeyValue {
    KeyValue {
        is_on: false,
        ..row
    }
}

fn two_rows() -> Vec<KeyValue> {
    vec![
        row("notify", "true", "Send an email"),
        off(row("dry_run", "{{is_dry}}", "Try it")),
    ]
}

fn page(cx: &mut TestAppContext, rows: Vec<KeyValue>) -> Page<'_, Form> {
    open(cx, (600., 400.), move |_, cx| {
        Form::new(KeyValueColumns::WithDescription, rows, cx)
    })
}

type Shown = (bool, String, String, String);

impl Page<'_, Form> {
    fn is_focused_on(&mut self, name: &str) -> bool {
        self.cx.update(|window, _| {
            let elements = window.elements();
            elements.iter().any(|element| {
                let is_it = element.label().is_some_and(|label| label.starts_with(name));
                is_it && element.focused() == Some(true)
            })
        })
    }

    fn is_in_the_text(&mut self) -> bool {
        self.is_focused_on("Query params as text")
    }
}

impl Page<'_, Form> {
    fn rows(&mut self) -> Vec<KeyValue> {
        self.view
            .read_with(self.cx, |form, cx| form.table.read(cx).rows())
    }

    fn shown(&mut self) -> Vec<Shown> {
        let rows = self.rows().into_iter();
        rows.map(|row| {
            let RowValue::Text(value) = row.value else {
                return (row.is_on, row.key, "a file".to_owned(), row.description);
            };
            (row.is_on, row.key, value, row.description)
        })
        .collect()
    }

    fn keys(&mut self) -> Vec<String> {
        self.rows().into_iter().map(|row| row.key).collect()
    }

    fn table<R>(
        &mut self,
        change: impl FnOnce(&mut KeyValues, &mut Window, &mut Context<KeyValues>) -> R,
    ) -> R {
        self.change(|form, window, cx| form.table.update(cx, |table, cx| change(table, window, cx)))
    }

    fn heard(&mut self) -> Vec<KeyValuesEvent> {
        self.view
            .update(self.cx, |form, _| std::mem::take(&mut form.heard))
    }

    fn changes(&mut self) -> usize {
        let heard = self.heard();
        heard
            .iter()
            .filter(|event| matches!(event, KeyValuesEvent::Changed))
            .count()
    }

    fn paste(&mut self, text: &str) {
        self.cx
            .write_to_clipboard(ClipboardItem::new_string(text.to_owned()));
        self.press("cmd-v");
    }

    fn focused(&mut self) -> Option<String> {
        self.cx.update(|window, _| {
            let elements = window.elements();
            let focused = elements
                .iter()
                .find(|element| element.focused() == Some(true))?;
            let mut inside = elements
                .iter()
                .filter(|element| element.path().starts_with(focused.path()));
            inside.find_map(|element| element.label().map(str::to_owned))
        })
    }
}

fn is(is_on: bool, key: &str, value: &str, description: &str) -> Shown {
    (
        is_on,
        key.to_owned(),
        value.to_owned(),
        description.to_owned(),
    )
}

#[gpui_kit::test]
fn a_row_is_switched_edited_and_deleted(cx: &mut TestAppContext) {
    let mut page = page(cx, two_rows());
    page.click("use-0");
    page.click("use-1");
    page.click("value-0");
    page.press("cmd-a");
    page.write("false");
    assert_eq!(
        page.shown(),
        [
            is(false, "notify", "false", "Send an email"),
            is(true, "dry_run", "{{is_dry}}", "Try it")
        ]
    );
    assert_eq!(page.changes(), 2 + "false".len());
    page.click("delete-0");
    assert_eq!(page.keys(), ["dry_run"]);
    assert_eq!(page.focused().as_deref(), Some("Key, row 1"));
    assert_eq!(page.rows()[0].origin, Some(1));
}

#[gpui_kit::test]
fn typing_in_the_last_row_makes_a_row_and_keeps_the_caret(cx: &mut TestAppContext) {
    let mut page = page(cx, two_rows());
    assert!(
        !page.is_shown("delete-2"),
        "the empty row cannot be deleted"
    );
    page.click("key-2");
    page.write("a");
    page.write("b");
    assert_eq!(page.keys(), ["notify", "dry_run", "ab"]);
    assert!(page.is_shown("delete-2"));
    assert!(page.is_shown("key-3"), "a new empty row follows");
    assert_eq!(page.rows()[2].origin, None);
    page.press("backspace");
    page.press("backspace");
    assert_eq!(page.keys(), ["notify", "dry_run"], "an empty row is no row");
}

#[gpui_kit::test]
fn tab_goes_through_the_cells(cx: &mut TestAppContext) {
    let mut page = page(cx, two_rows());
    page.click("key-0");
    let mut names = Vec::new();
    for _ in 0..6 {
        names.push(page.focused().unwrap_or_default());
        page.press("tab");
    }
    assert_eq!(
        names,
        [
            "Key, row 1",
            "Value, row 1",
            "Description, row 1",
            "Delete row 1",
            "Use row 2",
            "Key, row 2"
        ]
    );
    page.press("shift-tab");
    page.press("shift-tab");
    page.press("space");
    assert!(page.rows()[1].is_on, "space switches the row");
}

#[gpui_kit::test]
fn tab_reaches_every_row_of_a_long_table(cx: &mut TestAppContext) {
    let rows = (0..60).map(|at| row(&format!("k{at}"), "v", "")).collect();
    let mut page = page(cx, rows);
    page.click("key-0");
    for _ in 0..5 * 60 - 1 {
        page.press("tab");
    }
    assert_eq!(page.focused().as_deref(), Some("Key, row 61"));
    page.write("last");
    assert_eq!(page.keys().len(), 61);
}

#[gpui_kit::test]
fn option_and_an_arrow_move_the_row_with_its_focus(cx: &mut TestAppContext) {
    let mut page = page(
        cx,
        vec![row("a", "1", ""), row("b", "2", ""), row("c", "3", "")],
    );
    page.click("key-0");
    page.press("alt-down");
    assert_eq!(page.keys(), ["b", "a", "c"]);
    page.press("alt-down");
    page.press("alt-down");
    assert_eq!(page.keys(), ["b", "c", "a"], "the empty row stays the last");
    page.write("x");
    assert_eq!(page.keys()[2], "ax");
    page.press("alt-up");
    assert_eq!(page.keys(), ["b", "ax", "c"]);
    page.press("shift-tab");
    page.press("alt-up");
    assert_eq!(page.keys(), ["ax", "b", "c"], "also from the switch");
    assert_eq!(page.rows()[0].origin, Some(0));
}

#[gpui_kit::test]
fn several_pasted_lines_make_several_rows(cx: &mut TestAppContext) {
    let mut page = page(cx, two_rows());
    page.click("key-2");
    page.paste("Accept: */*\n//X-Debug: 1\nX-Url: http://a.test\n");
    assert_eq!(
        page.shown()[2..],
        [
            is(true, "Accept", "*/*", ""),
            is(false, "X-Debug", "1", ""),
            is(true, "X-Url", "http://a.test", "")
        ]
    );
    page.click("key-0");
    page.paste("one: 1\ntwo: 2");
    assert_eq!(page.keys()[..4], ["notify", "one", "two", "dry_run"]);
    page.click("key-0");
    page.press("cmd-a");
    page.paste("only one line");
    assert_eq!(page.keys()[0], "only one line");
    page.click("value-0");
    page.press("cmd-a");
    page.paste("a: 1\nb: 2");
    assert_eq!(page.shown()[0].2, "a: 1\nb: 2", "a value stays one value");
}

#[gpui_kit::test]
fn the_text_form_goes_there_and_back(cx: &mut TestAppContext) {
    let mut page = page(cx, two_rows());
    let before = page.rows();
    page.click("params-switch");
    assert!(page.is_shown("params-text"));
    assert_eq!(page.rows(), before);
    page.click("params-switch");
    assert_eq!(page.rows(), before);
    assert_eq!(page.changes(), 0);

    page.click("params-switch");
    page.click("params-text");
    page.press("cmd-down");
    page.press("enter");
    page.write("page: 2");
    assert_eq!(page.shown()[2], is(true, "page", "2", ""));
    assert!(page.changes() > 0);
    page.press("cmd-up");
    page.write("//");
    page.click("params-switch");
    assert_eq!(
        page.shown(),
        [
            is(false, "notify", "true", "Send an email"),
            is(false, "dry_run", "{{is_dry}}", "Try it"),
            is(true, "page", "2", "")
        ]
    );
    assert_eq!(page.rows()[1].origin, Some(1));
}

#[gpui_kit::test]
fn rows_from_outside_replace_the_table_and_equal_ones_keep_the_undo(cx: &mut TestAppContext) {
    let mut page = page(cx, two_rows());
    page.click("key-0");
    page.write("!");
    let same = page.rows();
    page.table(|table, window, cx| table.set_rows(same, window, cx));
    page.press("cmd-z");
    assert_eq!(page.keys()[0], "notify");
    page.table(|table, window, cx| table.set_rows(vec![row("new", "1", "")], window, cx));
    assert_eq!(page.keys(), ["new"]);
    page.table(|table, window, cx| table.append(vec![row("more", "2", "")], window, cx));
    assert_eq!(page.keys(), ["new", "more"]);
    page.click("params-switch");
    page.table(|table, window, cx| table.append(vec![row("text", "3", "")], window, cx));
    assert_eq!(page.keys(), ["new", "more", "text"]);
}

#[gpui_kit::test]
fn a_value_with_a_line_break_is_kept_until_it_is_edited(cx: &mut TestAppContext) {
    let mut page = page(cx, vec![row("key", "one\ntwo", "")]);
    assert_eq!(page.shown()[0].2, "one\ntwo");
    page.click("params-switch");
    page.click("params-switch");
    assert_eq!(page.shown()[0].2, "one\ntwo");
}

#[gpui_kit::test]
fn a_form_row_can_hold_a_file(cx: &mut TestAppContext) {
    let mut page = open(cx, (900., 400.), |_, cx| {
        let rows = vec![row("receipt", "typed", "PDF")];
        Form::new(KeyValueColumns::Form, rows, cx)
    });
    page.click("kind-0");
    page.press("down");
    page.press("enter");
    assert_eq!(page.rows()[0].value, RowValue::Attached(None));
    page.heard();
    page.click("choose-0");
    let heard = page.heard();
    let Some(KeyValuesEvent::AttachmentAsked(id)) = heard.last() else {
        panic!("the table asks for a file");
    };
    let id = *id;
    page.table(|table, _, cx| table.set_attached(id, "files/receipt.pdf", cx));
    assert_eq!(
        page.rows()[0].value,
        RowValue::Attached(Some("files/receipt.pdf".to_owned()))
    );
    page.click("kind-0");
    page.press("up");
    page.press("enter");
    assert_eq!(page.rows()[0].value, RowValue::Text("typed".to_owned()));
    page.table(|table, window, cx| table.show_as_text(true, window, cx));
    assert!(!page.is_shown("params-text"), "a form has no text form");
}

fn a_form(cx: &mut TestAppContext) -> Page<'_, Form> {
    open(cx, (900., 400.), |_, cx| {
        let rows = vec![row("receipt", "typed", "PDF")];
        Form::new(KeyValueColumns::Form, rows, cx)
    })
}

#[gpui_kit::test]
fn words_typed_while_a_file_was_being_chosen_can_be_returned_to(cx: &mut TestAppContext) {
    let mut page = a_form(cx);
    page.click("kind-0");
    page.press("down");
    page.press("enter");
    page.heard();
    page.click("choose-0");
    let heard = page.heard();
    let Some(KeyValuesEvent::AttachmentAsked(id)) = heard.last() else {
        panic!("the table asks for a file");
    };
    let id = *id;
    page.click("kind-0");
    page.press("up");
    page.press("enter");
    page.click("value-0");
    page.press("cmd-a");
    page.write("later");
    page.table(|table, _, cx| table.set_attached(id, "files/receipt.pdf", cx));
    page.click("kind-0");
    page.press("up");
    page.press("enter");
    assert_eq!(page.rows()[0].value, RowValue::Text("later".to_owned()));
}

#[gpui_kit::test]
fn the_kind_of_a_row_in_a_disabled_table_stays(cx: &mut TestAppContext) {
    let mut page = a_form(cx);
    page.table(|table, _, cx| table.set_disabled(true, cx));
    page.click("kind-0");
    page.press("down");
    page.press("enter");
    assert_eq!(page.rows()[0].value, RowValue::Text("typed".to_owned()));
}

#[gpui_kit::test]
fn equal_rows_from_outside_bring_their_other_fields(cx: &mut TestAppContext) {
    let mut page = page(cx, two_rows());
    let mut newer = page.rows();
    newer[0].extra.insert("newer".to_owned(), "made-up".into());
    let given = newer.clone();
    page.table(|table, window, cx| table.set_rows(given, window, cx));
    assert_eq!(page.rows()[0].extra, newer[0].extra);
}

#[gpui_kit::test]
fn the_keyboard_goes_to_the_text_form_and_back(cx: &mut TestAppContext) {
    let mut page = page(cx, two_rows());
    for _ in 0..20 {
        if page.is_focused_on("Bulk edit") {
            break;
        }
        page.press("tab");
    }
    page.press("space");
    assert!(page.is_focused_on("Back to the table"));
    for _ in 0..20 {
        if page.is_in_the_text() {
            break;
        }
        page.press("tab");
    }
    let before = page.rows();
    page.press("cmd-up");
    page.press("right");
    page.press("tab");
    assert!(page.is_in_the_text(), "tab alone is typed");
    assert_ne!(page.rows(), before);
    page.press("escape");
    page.press("tab");
    assert!(!page.is_in_the_text(), "on");
    page.press("shift-tab");
    assert!(page.is_in_the_text());
    page.press("escape");
    page.press("shift-tab");
    assert!(page.is_focused_on("Back to the table"), "and back");
    page.press("space");
    assert!(!page.is_shown("params-text"), "the table again");
}

#[gpui_kit::test]
fn a_variable_in_a_cell_is_told_with_its_field(cx: &mut TestAppContext) {
    let mut page = page(cx, vec![row("a", "{{is_dry}}", "")]);
    let cell = page.bounds("value-0");
    page.point_at(point(cell.left() + px(12.), middle(cell).y));
    let heard = page.heard();
    let told = heard.iter().find_map(|event| match event {
        KeyValuesEvent::Variable {
            text,
            event: VariableEvent::Pointed(Some(place)),
        } => Some((text.clone(), place.name.to_string())),
        _ => None,
    });
    let (text, name) = told.expect("the variable is told");
    assert_eq!(name, "is_dry");
    page.cx.update(|window, cx| {
        text.update(cx, |text, cx| text.focus(window, cx));
    });
    page.settle();
    assert_eq!(page.focused().as_deref(), Some("Value, row 1"));
}

#[gpui_kit::test]
fn a_disabled_table_takes_nothing(cx: &mut TestAppContext) {
    let mut page = page(cx, two_rows());
    page.table(|table, _, cx| table.set_disabled(true, cx));
    let before = page.rows();
    page.click("use-0");
    page.click("delete-0");
    page.click("key-0");
    page.cx.simulate_input("x");
    page.settle();
    assert_eq!(page.rows(), before);
}

#[gpui_kit::test]
fn five_hundred_rows_draw_only_what_is_seen(cx: &mut TestAppContext) {
    let rows = (0..500)
        .map(|at| row(&format!("key{at}"), "{{value}}", "about"))
        .collect();
    let mut page = page(cx, rows);
    assert!(page.is_shown("key-0"));
    assert!(!page.is_shown("key-100"));
    for _ in 0..40 {
        page.cx.update(|window, cx| {
            window.scroll("params", ScrollDelta::Pixels(point(px(0.), px(-500.))), cx);
        });
    }
    page.settle();
    assert!(page.is_shown("key-499"), "the end is reached");
}

#[gpui_kit::test]
fn an_edit_of_a_cell_keeps_the_line_breaks_of_its_row(cx: &mut TestAppContext) {
    let mut page = page(cx, vec![row("key", "one\ntwo\tthree", "line 1\nline 2")]);
    page.click("value-0");
    page.press("end");
    page.write("!");
    page.click("description-0");
    page.press("end");
    page.write("!");
    assert_eq!(
        page.shown(),
        [is(true, "key", "one\ntwo\tthree!", "line 1\nline 2!")]
    );
}

fn echoing(cx: &mut TestAppContext, rows: Vec<KeyValue>) -> Page<'_, Form> {
    open(cx, (600., 400.), move |window, cx| {
        let mut form = Form::new(KeyValueColumns::WithDescription, rows, cx);
        let table = form.table.clone();
        form._hears = cx.subscribe_in(
            &table,
            window,
            |_, table, event: &KeyValuesEvent, window, cx| {
                if matches!(event, KeyValuesEvent::Changed) {
                    let rows = table.read(cx).rows();
                    table.update(cx, |table, cx| table.set_rows(rows, window, cx));
                }
            },
        );
        form
    })
}

fn three_rows() -> Vec<KeyValue> {
    vec![
        row("a", "1", "first"),
        row("b", "2", "second"),
        row("c", "3", "third"),
    ]
}

#[gpui_kit::test]
fn a_cut_line_pasted_back_keeps_its_description_while_rows_are_given_back(cx: &mut TestAppContext) {
    let mut page = echoing(cx, three_rows());
    page.click("params-switch");
    page.click("params-text");
    page.press("cmd-up");
    page.press("shift-down");
    page.press("cmd-x");
    assert_eq!(page.keys(), ["b", "c"]);
    page.press("cmd-down");
    page.press("enter");
    page.press("cmd-v");
    page.click("params-switch");
    assert_eq!(
        page.shown(),
        [
            is(true, "b", "2", "second"),
            is(true, "c", "3", "third"),
            is(true, "a", "1", "first")
        ]
    );
    let origins: Vec<_> = page.rows().into_iter().map(|row| row.origin).collect();
    assert_eq!(origins, [Some(0), Some(1), Some(2)]);
}

#[gpui_kit::test]
fn an_undo_in_the_text_form_brings_descriptions_back_while_rows_are_given_back(
    cx: &mut TestAppContext,
) {
    let mut page = echoing(cx, three_rows());
    let before = page.shown();
    page.click("params-switch");
    page.click("params-text");
    page.press("cmd-a");
    page.press("backspace");
    assert_eq!(page.shown(), []);
    page.press("cmd-z");
    page.click("params-switch");
    assert_eq!(page.shown(), before);
}

#[gpui_kit::test]
fn the_text_form_of_a_table_comes_back_when_it_is_pasted_into_a_table(cx: &mut TestAppContext) {
    let rows = vec![
        row("a", "x\ty", ""),
        row("b\tc", "2", ""),
        off(row("d", "3", "")),
    ];
    let mut page = page(cx, rows);
    let before = page.shown();
    page.click("params-switch");
    page.click("params-text");
    page.press("cmd-a");
    page.press("cmd-c");
    page.click("params-switch");
    page.click("key-3");
    page.press("cmd-v");
    assert_eq!(page.shown()[3..], before);
}

#[gpui_kit::test]
fn command_enter_is_told_from_a_cell_and_from_the_text_form(cx: &mut TestAppContext) {
    let mut page = page(cx, two_rows());
    let enters = |page: &mut Page<'_, Form>| -> Vec<bool> {
        let heard = page.heard().into_iter();
        heard
            .filter_map(|event| match event {
                KeyValuesEvent::EnterPressed { with_command } => Some(with_command),
                _ => None,
            })
            .collect()
    };
    page.click("key-0");
    page.press("cmd-enter");
    assert_eq!(enters(&mut page), [true]);
    page.click("params-switch");
    page.click("params-text");
    page.heard();
    page.press("enter");
    assert_eq!(enters(&mut page), Vec::<bool>::new());
    page.press("cmd-enter");
    assert_eq!(enters(&mut page), [true]);
}

#[gpui_kit::test]
fn a_row_that_is_emptied_is_no_row_and_a_given_empty_one_stays(cx: &mut TestAppContext) {
    let mut page = page(
        cx,
        vec![row("a", "", ""), row("", "", ""), row("c", "", "")],
    );
    assert_eq!(page.keys(), ["a", "", "c"]);
    page.click("key-0");
    page.press("end");
    page.press("backspace");
    assert_eq!(page.keys(), ["", "c"]);
    let rows = page.rows();
    page.table(|table, window, cx| table.set_rows(rows, window, cx));
    assert_eq!(page.keys(), ["", "c"]);
    page.write("z");
    let origins: Vec<_> = page.rows().into_iter().map(|row| row.origin).collect();
    assert_eq!(page.keys(), ["z", "", "c"]);
    assert_eq!(origins, [None, Some(0), Some(1)]);
}

#[gpui_kit::test]
fn typing_in_a_row_that_was_scrolled_away_is_kept_and_shows_the_row(cx: &mut TestAppContext) {
    let rows = (0..500)
        .map(|at| row(&format!("key{at}"), "v", ""))
        .collect();
    let mut page = page(cx, rows);
    page.click("key-0");
    page.press("end");
    page.write("a");
    page.cx.update(|window, cx| {
        window.scroll("params", ScrollDelta::Pixels(point(px(0.), px(-900.))), cx);
    });
    page.settle();
    assert!(page.is_shown("key-30"), "the table is scrolled");
    page.cx.simulate_input("b");
    page.settle();
    assert_eq!(page.keys()[0], "key0ab");
    assert!(page.is_shown("key-0") && !page.is_shown("key-30"));
    page.write("c");
    assert_eq!(page.keys()[0], "key0abc");
    assert_eq!(page.focused().as_deref(), Some("Key, row 1"));
}

#[gpui_kit::test]
fn command_z_brings_back_a_deleted_row_and_takes_away_pasted_ones(cx: &mut TestAppContext) {
    let mut page = page(cx, two_rows());
    let before = page.rows();
    page.click("delete-0");
    page.press("cmd-z");
    assert_eq!(page.rows(), before);
    assert_eq!(page.focused().as_deref(), Some("Key, row 1"));
    page.click("key-2");
    page.paste("a: 1\nb: 2");
    page.press("cmd-z");
    assert_eq!(page.rows(), before);
    page.click("delete-0");
    page.write("x");
    page.press("cmd-z");
    assert_eq!(page.keys(), ["dry_run"], "typing is undone first");
}

#[gpui_kit::test]
fn a_cell_made_again_while_a_file_was_chosen_shows_the_words_that_return(cx: &mut TestAppContext) {
    let mut page = a_form(cx);
    page.click("kind-0");
    page.press("down");
    page.press("enter");
    let mut with_a_file = page.rows();
    with_a_file[0].value = RowValue::Attached(Some("files/receipt.pdf".to_owned()));
    page.table(|table, window, cx| table.set_rows(with_a_file, window, cx));
    page.click("kind-2");
    page.press("up");
    page.press("enter");
    assert_eq!(page.rows()[0].value, RowValue::Text("typed".to_owned()));
    let shown = page.cx.update(|window, _| {
        let elements = window.elements();
        let cell = elements.iter().find(|element| {
            element
                .label()
                .is_some_and(|label| label.starts_with("Value, row 1"))
                && element.value().is_some()
        });
        cell.and_then(|cell| cell.value().map(str::to_owned))
    });
    assert_eq!(shown.as_deref(), Some("typed"));
}
