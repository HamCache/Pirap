use gpui_kit::{TestAppContext, px, size};
use pirap_domain::HeaderEntry;

use crate::common::Opened;
use crate::common::requests::request;
use crate::{PARAMS, open_list, shop};

fn tab_to_label(app: &mut Opened<'_>, label: &str) {
    for _ in 0..80 {
        if app.labelled(label).focused() == Some(true) {
            return;
        }
        app.press("tab");
    }
    panic!("tab does not reach {label}: {:?}", app.labels());
}

fn off(name: &str, value: &str) -> HeaderEntry {
    HeaderEntry {
        enabled: false,
        ..HeaderEntry::new(name, value)
    }
}

#[gpui_kit::test]
fn a_param_typed_in_the_table_is_in_the_url_and_the_other_way(cx: &mut TestAppContext) {
    let shop = shop(request("List", "GET"));
    let mut app = open_list(&shop, cx);
    app.change_url("http://shop.test/List?page=2");
    assert_eq!(app.section_name(PARAMS), "Params 1");
    assert_eq!(app.request().params, [HeaderEntry::new("page", "2")]);
    app.write_in("Value, row 1", "3");
    assert_eq!(app.shown_url(), "http://shop.test/List?page=3");
}

#[gpui_kit::test]
fn a_param_switched_off_leaves_the_url_and_keeps_its_row_by_mouse(cx: &mut TestAppContext) {
    let shop = shop(request("List", "GET"));
    let mut app = open_list(&shop, cx);
    app.change_url("http://shop.test/List?page=2&size=10");
    app.click_label("Use row 1");
    assert_eq!(app.shown_url(), "http://shop.test/List?size=10");
    assert_eq!(app.section_name(PARAMS), "Params 1");
    assert_eq!(
        app.request().params,
        [off("page", "2"), HeaderEntry::new("size", "10")]
    );
    app.click_label("Use row 1");
    assert_eq!(app.shown_url(), "http://shop.test/List?page=2&size=10");
    assert_eq!(app.section_name(PARAMS), "Params 2");
}

#[gpui_kit::test]
fn a_param_is_typed_and_switched_off_by_keyboard(cx: &mut TestAppContext) {
    let shop = shop(request("List", "GET"));
    let mut app = open_list(&shop, cx);
    app.change_url("http://shop.test/List?page=2");
    tab_to_label(&mut app, "Value, row 1");
    app.replace("3");
    assert_eq!(app.shown_url(), "http://shop.test/List?page=3");
    for _ in 0..80 {
        if app.labelled("Use row 1").focused() == Some(true) {
            break;
        }
        app.press("shift-tab");
    }
    app.press("space");
    assert_eq!(app.shown_url(), "http://shop.test/List");
    assert_eq!(app.request().params, [off("page", "3")]);
}

#[gpui_kit::test]
fn params_typed_as_text_are_the_url_and_the_rows_by_mouse(cx: &mut TestAppContext) {
    let shop = shop(request("List", "GET"));
    let mut app = open_list(&shop, cx);
    app.change_url("http://shop.test/List?page=2");
    app.click_label("Bulk edit");
    app.write_in("Query params as text", "size: 10\n//debug: 1");
    assert_eq!(app.shown_url(), "http://shop.test/List?size=10");
    assert_eq!(
        app.request().params,
        [HeaderEntry::new("size", "10"), off("debug", "1")]
    );
    app.click_label("Back to the table");
    assert_eq!(app.shown_in("Key, row 1"), "size");
    assert_eq!(app.shown_in("Key, row 2"), "debug");
    app.change_url("http://shop.test/List?sort=name");
    assert_eq!(app.shown_in("Key, row 1"), "sort");
}

#[gpui_kit::test]
fn params_typed_as_text_are_the_url_by_keyboard(cx: &mut TestAppContext) {
    let shop = shop(request("List", "GET"));
    let mut app = open_list(&shop, cx);
    tab_to_label(&mut app, "Bulk edit");
    app.press("space");
    tab_to_label(&mut app, "Query params as text");
    app.replace("size: 10");
    assert_eq!(app.shown_url(), "http://shop.test/List?size=10");
    app.press("escape");
    tab_to_label(&mut app, "Back to the table");
    app.press("space");
    assert_eq!(app.shown_in("Key, row 1"), "size");
}

#[gpui_kit::test]
fn a_variable_of_the_path_gets_its_row_from_the_url(cx: &mut TestAppContext) {
    let shop = shop(request("List", "GET"));
    let mut app = open_list(&shop, cx);
    assert!(!app.has("path-value-id"));
    app.change_url("http://shop.test/orders/:id");
    app.write_in("Value of id", "1042");
    app.change_url("http://shop.test/shops/:shop/orders/:id");
    assert_eq!(app.shown_in("Value of id"), "1042");
    assert!(app.has("path-value-shop"));
    let rows = app.request().path_variables;
    let filled = rows.iter().find(|row| row.name == "id");
    assert_eq!(filled.map(|row| row.value.as_str()), Some("1042"));
    app.change_url("http://shop.test/orders");
    assert!(!app.has("path-value-id"));
}

#[gpui_kit::test]
fn a_variable_of_the_path_is_filled_by_keyboard(cx: &mut TestAppContext) {
    let shop = shop(request("List", "GET"));
    let mut app = open_list(&shop, cx);
    app.change_url("http://shop.test/orders/:id");
    tab_to_label(&mut app, "Value of id");
    app.replace("7");
    let rows = app.request().path_variables;
    assert_eq!((rows[0].name.as_str(), rows[0].value.as_str()), ("id", "7"));
}

#[gpui_kit::test]
fn the_keyboard_never_leads_out_of_sight_in_the_variables_of_the_path(cx: &mut TestAppContext) {
    let shop = shop(request("List", "GET"));
    let mut app = open_list(&shop, cx);
    app.change_url("http://shop.test/:a/:b/:c/:d/:e/:f/:g/:h/:i/:j?size=1");
    app.cx.simulate_resize(size(px(1280.), px(420.)));
    app.settle();
    assert!(!app.is_inside("params", "path-value-j"));
    app.keyboard_shows("params", "tab", &["path-value-f", "path-about-j"]);
    app.keyboard_shows("params", "shift-tab", &["path-value-a"]);
}
