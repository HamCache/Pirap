use gpui_kit::TestAppContext;
use pirap_domain::HeaderEntry;
use pirap_domain::request::Request;

use crate::common::requests::{document, in_orders, request};
use crate::{HEADERS, SETTINGS, open_list, shop};

#[gpui_kit::test]
fn what_another_file_says_replaces_the_rows_and_the_texts(cx: &mut TestAppContext) {
    let first = Request {
        headers: vec![HeaderEntry::new("X-Kind", "first")],
        ..request("List", "GET")
    };
    let shop = shop(first.clone());
    let mut app = open_list(&shop, cx);
    app.section(HEADERS);
    assert_eq!(app.section_name(HEADERS), "Headers 1");
    assert_eq!(app.shown_in("Value, row 1"), "first");
    app.section(SETTINGS);
    assert_eq!(app.shown_in("Timeout (ms)"), "0");
    let mut other = Request {
        headers: vec![HeaderEntry::new("X-Kind", "second")],
        ..first
    };
    other.settings.timeout_ms = 900;
    shop.edit_outside(&in_orders("list"), document(other));
    app.settle();
    assert_eq!(app.shown_in("Timeout (ms)"), "900");
    app.section(HEADERS);
    assert_eq!(app.shown_in("Value, row 1"), "second");
}
