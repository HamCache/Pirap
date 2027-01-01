use gpui_kit::TestAppContext;
use pirap_domain::request::Request;
use pirap_domain::{AuthData, HeaderEntry};

use crate::common::Opened;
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

fn sends_a_token() -> Request {
    let token = [("type", "bearer"), ("token", "made-up-token")];
    let token = token.map(|(field, value)| (field.to_owned(), value.into()));
    Request {
        auth: Some(AuthData(token.into_iter().collect())),
        headers: vec![HeaderEntry::new("User-Agent", "mine")],
        ..request("List", "GET")
    }
}

fn is_checked(app: &mut Opened<'_>, id: &'static str) -> bool {
    app.find(id).checked() == Some(true)
}

#[gpui_kit::test]
fn the_headers_pirap_adds_are_listed_and_switched_off_by_mouse(cx: &mut TestAppContext) {
    let shop = shop(sends_a_token());
    let mut app = open_list(&shop, cx);
    app.section(HEADERS);
    assert_eq!(app.label("show-added"), "Show automatic 4");
    assert!(!app.has("send-Accept"));
    app.click("show-added");
    assert!(app.says("Added by Pirap"));
    for text in [
        "Authorization",
        "From the Auth tab",
        "Pirap/fake",
        "From the URL",
    ] {
        assert!(app.says(text), "{text}");
    }
    assert!(app.says("Bearer ••••••••••••"));
    let shown = [app.texts(), app.labels()].concat();
    assert!(!shown.iter().any(|text| text.contains("made-up-token")));
    assert_eq!(app.find("send-Authorization").disabled(), Some(true));
    assert!(app.says("Yours is sent instead"));
    assert!(!is_checked(&mut app, "send-User-Agent"));
    assert_eq!(app.find("send-User-Agent").disabled(), Some(true));
    assert!(is_checked(&mut app, "send-Accept"));
    app.click("send-Accept");
    assert_eq!(app.request().added_headers_off, ["Accept"]);
    assert!(!is_checked(&mut app, "send-Accept"));
    assert_eq!(app.label("send-Accept"), "Send Accept");
    app.click("send-Host");
    assert_eq!(app.request().added_headers_off, ["Accept", "Host"]);
    app.click("send-Accept");
    assert_eq!(app.request().added_headers_off, ["Host"]);
    assert!(is_checked(&mut app, "send-Accept"));
    app.click("show-added");
    assert!(!app.has("send-Accept"));
}

#[gpui_kit::test]
fn the_headers_pirap_adds_are_switched_off_by_keyboard(cx: &mut TestAppContext) {
    let shop = shop(request("List", "GET"));
    let mut app = open_list(&shop, cx);
    app.section(HEADERS);
    tab_to(&mut app, "show-added");
    app.press("enter");
    assert!(app.says("Added by Pirap"));
    tab_to(&mut app, "send-Accept");
    app.press("space");
    assert_eq!(app.request().added_headers_off, ["Accept"]);
    assert!(app.is_focused("send-Accept"));
    app.press("space");
    assert!(app.request().added_headers_off.is_empty());
}

fn tab_to(app: &mut Opened<'_>, id: &'static str) {
    for _ in 0..80 {
        if app.has(id) && app.is_focused(id) {
            return;
        }
        app.press("tab");
    }
    panic!("tab does not reach {id}: {:?}", app.labels());
}
