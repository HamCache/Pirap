mod common;

use common::Opened;
use common::shop::{Shop, dev, pairs, values};
use gpui_kit::base::test_support::texts;
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{ClipboardItem, ScrollDelta, ScrollEvent, TestAppContext, point, px};
use pirap_ui::shared::Menu;

const KEY: usize = 0;
const LOG: usize = 1;
const EMPTY: usize = 2;
const LINES: &str = "-----BEGIN DEMO-----\r\nnot-a-real-key\r\n-----END DEMO-----\n";
const HINT: &str = "Enter to finish, Shift Enter for a new line";

fn shop() -> Shop {
    let rows = values(&[("tls_cert", LINES), ("LOG", "info"), ("empty", "")]);
    Shop::with([(dev(), rows)])
}

fn saved(shop: &Shop, app: &mut Opened<'_>, name: &str) -> String {
    app.click("save");
    let mut rows = shop.on_disk(&dev()).into_iter();
    let row = rows.find(|(row, _)| row == name);
    row.expect("the row is saved").1
}

fn paste(app: &mut Opened<'_>, text: &str) {
    app.cx
        .write_to_clipboard(ClipboardItem::new_string(text.to_owned()));
    app.press("cmd-v");
}

#[gpui_kit::test]
fn a_value_of_several_lines_keeps_them_when_it_is_edited(cx: &mut TestAppContext) {
    let shop = shop();
    let mut app = shop.open(Menu::Environment, cx);
    app.click(("variable-value", KEY));
    app.press("cmd-up");
    app.write("# ");
    app.press("enter");
    assert_eq!(saved(&shop, &mut app, "tls_cert"), format!("# {LINES}"));
}

#[gpui_kit::test]
fn a_value_of_several_lines_is_shown_in_one(cx: &mut TestAppContext) {
    let mut app = shop().open(Menu::Environment, cx);
    let shown = "-----BEGIN DEMO-----↵not-a-real-key↵-----END DEMO-----↵";
    assert!(app.says(shown), "{:?}", app.texts());
}

#[gpui_kit::test]
fn several_lines_can_be_pasted_into_any_value(cx: &mut TestAppContext) {
    let shop = shop();
    let mut app = shop.open(Menu::Environment, cx);
    app.click(("variable-value", LOG));
    app.press("cmd-a");
    paste(&mut app, LINES);
    app.press("enter");
    assert_eq!(saved(&shop, &mut app, "LOG"), LINES);

    app.click("add-variable");
    app.write("new_cert");
    app.press("tab");
    paste(&mut app, LINES);
    app.press("enter");
    assert_eq!(saved(&shop, &mut app, "new_cert"), LINES);
}

#[gpui_kit::test]
fn one_line_is_pasted_without_the_break_after_it(cx: &mut TestAppContext) {
    let shop = shop();
    let mut app = shop.open(Menu::Environment, cx);
    for (pasted, wanted) in [("debug\n", "debug"), ("trace\r\n", "trace")] {
        app.click(("variable-value", LOG));
        app.press("cmd-a");
        paste(&mut app, pasted);
        app.press("enter");
        assert_eq!(saved(&shop, &mut app, "LOG"), wanted);
    }
}

#[gpui_kit::test]
fn a_tall_field_lies_over_the_rows_below(cx: &mut TestAppContext) {
    let mut app = shop().open(Menu::Environment, cx);
    let field = format!("edit-value-{KEY}");
    let next = app.find(("variable-menu", LOG)).bounds();
    app.click(("variable-value", KEY));
    assert_eq!(app.find(("variable-menu", LOG)).bounds(), next);
    let tall = app.find(field.clone()).bounds();
    assert!(tall.bottom() > next.center().y, "{tall:?} over {next:?}");
    let on_the_next_row = point(px(40.), next.center().y - tall.top());
    app.cx
        .update(|window, cx| window.click_at(field.clone(), on_the_next_row, cx));
    app.settle();
    assert!(app.has(field));
    assert!(!app.has(format!("edit-value-{LOG}")));
}

#[gpui_kit::test]
fn the_field_says_which_key_ends_it_when_it_has_several_lines(cx: &mut TestAppContext) {
    let mut app = shop().open(Menu::Environment, cx);
    app.click(("variable-value", LOG));
    assert!(!app.says(HINT));
    app.press("shift-enter");
    assert!(app.says(HINT));
}

#[gpui_kit::test]
fn tab_goes_on_from_a_tall_field_to_the_same_row(cx: &mut TestAppContext) {
    let mut app = shop().open(Menu::Environment, cx);
    for row in [LOG, KEY] {
        app.click(("variable-value", row));
        app.press("tab");
        assert!(app.is_focused(("variable-menu", row)), "row {row}");
        app.click(("variable-value", row));
        app.press("shift-tab");
        assert!(app.is_focused(("variable-name", row)), "row {row}");
    }
}

#[gpui_kit::test]
fn an_empty_value_is_filled_with_the_mouse(cx: &mut TestAppContext) {
    let shop = shop();
    let mut app = shop.open(Menu::Environment, cx);
    let cell = app.find(("variable-value", EMPTY)).bounds();
    let copy = app.find(("copy", EMPTY)).bounds();
    assert!(cell.size.width > px(200.), "{cell:?}");
    assert!(copy.left() - cell.right() < px(8.), "{cell:?} {copy:?}");
    assert_eq!(cell.size.height, px(34.));
    app.click(("variable-value", EMPTY));
    app.write("filled");
    app.press("enter");
    assert_eq!(saved(&shop, &mut app, "empty"), "filled");
    let rest = pairs(&[("tls_cert", LINES), ("LOG", "info"), ("empty", "filled")]);
    assert_eq!(shop.on_disk(&dev()), rest);
}

#[gpui_kit::test]
fn a_value_starts_at_the_left_of_its_cell(cx: &mut TestAppContext) {
    let app = shop().open(Menu::Environment, cx);
    let (cell, text) = app.cx.update(|window, _| {
        let texts = texts(window);
        let value = texts.iter().find(|text| text.text() == "info");
        let value = value.expect("the value is shown").bounds();
        (window.find(("variable-value", LOG)).bounds(), value)
    });
    assert!(text.left() - cell.left() < px(2.), "{text:?} in {cell:?}");
}

#[gpui_kit::test]
fn a_very_tall_value_leaves_room_for_the_hint(cx: &mut TestAppContext) {
    let mut app = shop().open(Menu::Environment, cx);
    app.click(("variable-value", LOG));
    paste(&mut app, &"line\n".repeat(20));
    let field = app.find(format!("edit-value-{LOG}")).bounds();
    assert_eq!(field.size.height, px(150.));
    let hint = app.cx.update(|window, _| {
        let texts = texts(window);
        let hint = texts.iter().find(|text| text.text() == HINT);
        hint.expect("the hint is shown").bounds()
    });
    assert!(hint.bottom() <= field.bottom(), "{hint:?} in {field:?}");
}

#[gpui_kit::test]
fn a_shown_secret_of_several_lines_is_in_one_too(cx: &mut TestAppContext) {
    let shop = Shop::usual();
    shop.put_secret(&dev(), "api_token", "demo\nnot-real");
    let mut app = shop.open(Menu::Environment, cx);
    app.click(("reveal", 2_usize));
    assert!(app.says("demo↵not-real"), "{:?}", app.texts().len());
}

#[gpui_kit::test]
fn a_row_that_is_half_seen_comes_into_view_when_it_opens(cx: &mut TestAppContext) {
    let names: Vec<String> = (0..60).map(|index| format!("name_{index}")).collect();
    let rows: Vec<_> = names.iter().map(|name| (name.as_str(), LINES)).collect();
    let shop = Shop::with([(dev(), values(&rows))]);
    let mut app = shop.open(Menu::Environment, cx);
    let first = app.find(("variable-menu", 0_usize)).bounds();
    app.cx.simulate_event(ScrollEvent {
        position: first.center(),
        delta: ScrollDelta::Pixels(point(px(0.), px(-30.))),
        ..ScrollEvent::default()
    });
    app.settle();
    let moved = app.find(("variable-menu", 0_usize)).bounds();
    assert_eq!(first.top() - moved.top(), px(30.));
    app.cx.update(|window, cx| {
        window.click_at(("variable-value", 0_usize), point(px(20.), px(30.)), cx);
    });
    app.settle();
    let field = app.find("edit-value-0").bounds();
    assert!(field.top() > first.top() - px(10.), "{field:?} {first:?}");
}
