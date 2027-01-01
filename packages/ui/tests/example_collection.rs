mod common;

use common::Opened;
use common::requests::{enter, path};
use common::shop::Shop;
use common::{open, requests::open_requests};
use gpui_kit::{MouseDownEvent, MouseUpEvent, PlatformInput, TestAppContext};
use pirap_domain::{LanguageCode, Settings};

const LIST_POSTS: &str = "{{base_url}}/posts?userId={{user_id}}";

fn names(app: &mut Opened<'_>) -> Vec<String> {
    let mut names = Vec::new();
    while app.has(("request", names.len())) {
        names.push(app.label(("request", names.len())));
    }
    names
}

#[gpui_kit::test]
fn the_button_under_an_empty_tree_makes_the_example_and_opens_its_first_request(
    cx: &mut TestAppContext,
) {
    let shop = Shop::with([]);
    let mut app = open_requests(&shop, cx);
    assert!(app.says("No collections yet"), "{:?}", app.texts());
    assert_eq!(app.label("example-collection"), "Example collection");

    app.click("example-collection");

    assert_eq!(
        names(&mut app)[..3],
        ["JSONPlaceholder", "Posts", "GET List posts"]
    );
    assert!(!app.has("example-collection"));
    assert_eq!(app.tabs().len(), 1);
    assert_eq!(app.shown_url(), LIST_POSTS);
    assert!(app.says("Created \"JSONPlaceholder\""), "{:?}", app.texts());
}

#[gpui_kit::test]
fn the_new_menu_makes_a_second_example_numbered_two(cx: &mut TestAppContext) {
    let shop = Shop::with([]);
    let mut app = open_requests(&shop, cx);

    app.pick("new-item", 2);
    app.pick("new-item", 2);

    assert!(
        app.says("Created \"JSONPlaceholder 2\""),
        "{:?}",
        app.texts()
    );
    app.row("JSONPlaceholder 2");
    let second = path("collections/JSONPlaceholder 2/Posts/List posts.yaml");
    assert_eq!(app.page().item.path, second);
}

#[gpui_kit::test]
fn the_keyboard_makes_the_example_in_thai(cx: &mut TestAppContext) {
    let shop = Shop::with([]);
    let settings = Settings {
        language: LanguageCode::parse("th").expect("Thai is a language"),
        ..Settings::default()
    };
    let app = open(&shop.fakes, settings, cx);
    app.cx.executor().allow_parking();
    let mut app = enter(&shop, app);
    assert_eq!(app.label("example-collection"), "Collection ตัวอย่าง");
    for _ in 0..40 {
        if app.is_focused("example-collection") {
            break;
        }
        app.press("tab");
    }
    assert!(app.is_focused("example-collection"));

    app.press("enter");

    app.row("JSONPlaceholder");
    let docs = app.page().request.docs;
    assert!(docs.starts_with("โพสต์ของผู้ใช้หนึ่งคน"), "{docs}");
}

#[gpui_kit::test]
fn the_narrowest_sidebar_holds_both_ways_to_make_the_example(cx: &mut TestAppContext) {
    let shop = Shop::with([]);
    let mut app = open_requests(&shop, cx);
    app.click("sidebar-width");
    for _ in 0..40 {
        app.press("left");
    }
    let sidebar = app.find("sidebar").bounds();
    for control in ["new-item", "example-collection"] {
        let bounds = app.find(control).bounds();
        assert!(
            bounds.left() >= sidebar.left() && bounds.right() <= sidebar.right(),
            "{control} {bounds:?} leaves the sidebar {sidebar:?}"
        );
    }
}

#[gpui_kit::test]
fn a_second_click_before_the_example_is_made_makes_no_second_one(cx: &mut TestAppContext) {
    let shop = Shop::with([]);
    let mut app = open_requests(&shop, cx);
    let position = app.find("example-collection").bounds().center();

    app.cx.update(|window, cx| {
        for click_count in [1, 2] {
            let down = MouseDownEvent {
                position,
                click_count,
                ..MouseDownEvent::default()
            };
            window.dispatch_event(PlatformInput::MouseDown(down), cx);
            let up = MouseUpEvent {
                position,
                click_count,
                ..MouseUpEvent::default()
            };
            window.dispatch_event(PlatformInput::MouseUp(up), cx);
        }
    });
    app.settle();

    app.row("JSONPlaceholder");
    let names = names(&mut app);
    assert!(
        !names.iter().any(|name| name == "JSONPlaceholder 2"),
        "{names:?}"
    );
}
