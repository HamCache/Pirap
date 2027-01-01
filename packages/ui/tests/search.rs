mod common;

use common::requests::{in_orders, open_requests, request, shop, shop_with};
use common::shop::Shop;
use common::{Opened, thai};
use gpui_kit::{EntityInputHandler as _, TestAppContext};
use pirap_ui::shared::Menu;

const FIELD: &str = "search-field";

fn rows(app: &mut Opened<'_>) -> Vec<String> {
    let mut rows = Vec::new();
    while app.has(("found", rows.len())) {
        rows.push(app.label(("found", rows.len())));
    }
    rows
}

fn headings(app: &mut Opened<'_>) -> Vec<String> {
    let mut headings = Vec::new();
    while app.has(("found-heading", headings.len())) {
        headings.push(app.label(("found-heading", headings.len())));
    }
    headings
}

fn marked(app: &mut Opened<'_>, row: usize) -> Vec<String> {
    let shell = app.shell.clone();
    shell.read_with(app.cx, |shell, cx| shell.search.read(cx).marked(row, cx))
}

fn compose(app: &mut Opened<'_>, text: &str) {
    let shell = app.shell.clone();
    let field = shell.read_with(app.cx, |shell, cx| shell.search.read(cx).field().clone());
    app.cx.update(|window, cx| {
        field.update(cx, |field, cx| {
            field.replace_and_mark_text_in_range(None, text, None, window, cx);
        });
    });
    app.settle();
}

fn selected(app: &mut Opened<'_>) -> Vec<usize> {
    let count = rows(app).len();
    (0..count)
        .filter(|row| app.find(("found", *row)).selected() == Some(true))
        .collect()
}

fn keyboard_search<'a>(app: &mut Opened<'a>, text: &str) {
    app.press("cmd-k");
    app.write(text);
}

fn mouse_search<'a>(app: &mut Opened<'a>, text: &str) {
    app.click("search");
    app.write(text);
}

fn double_click(app: &mut Opened<'_>, name: &str) {
    let row = app.row(name);
    app.click_twice(("request", row));
}

fn two_opened<'a>(shop: &Shop, cx: &'a mut TestAppContext) -> Opened<'a> {
    let mut app = open_requests(shop, cx);
    app.click_row("Orders");
    app.click_row("List");
    app.click_row("Create");
    app
}

#[gpui_kit::test]
fn cmd_k_opens_the_list_with_the_focus_in_its_field_and_closes_it_again(cx: &mut TestAppContext) {
    let shop = shop();
    let mut app = open_requests(&shop, cx);
    assert!(!app.has(FIELD));
    app.press("cmd-k");
    assert!(app.is_focused(FIELD));
    app.press("cmd-k");
    assert!(!app.has(FIELD));
}

#[gpui_kit::test]
fn a_click_on_the_search_box_opens_the_list_and_a_click_outside_closes_it(cx: &mut TestAppContext) {
    let shop = shop();
    let mut app = open_requests(&shop, cx);
    app.click("search");
    assert!(app.is_focused(FIELD));
    app.click("toggle-sidebar");
    assert!(!app.has(FIELD));
}

#[gpui_kit::test]
fn the_requests_opened_last_are_listed_before_anything_is_typed(cx: &mut TestAppContext) {
    let shop = shop();
    let mut app = two_opened(&shop, cx);
    app.press("cmd-k");
    assert!(app.says("Recently opened"));
    assert_eq!(rows(&mut app), ["POST Create, Orders", "GET List, Orders"]);
    app.press("escape");
    app.click("search");
    assert_eq!(rows(&mut app), ["POST Create, Orders", "GET List, Orders"]);
}

#[gpui_kit::test]
fn nothing_is_listed_before_anything_was_opened_or_typed(cx: &mut TestAppContext) {
    let shop = shop();
    let mut app = open_requests(&shop, cx);
    app.press("cmd-k");
    assert!(app.has(FIELD));
    assert_eq!(rows(&mut app), Vec::<String>::new());
    assert!(!app.says("Recently opened"));
    assert!(!app.says("No request or environment matches"));
    app.press("escape");
    app.click("search");
    assert!(app.has(FIELD));
    assert_eq!(rows(&mut app), Vec::<String>::new());
}

#[gpui_kit::test]
fn results_are_grouped_by_kind_with_the_method_name_and_collection(cx: &mut TestAppContext) {
    let shop = shop();
    let mut app = open_requests(&shop, cx);
    keyboard_search(&mut app, "e");
    assert_eq!(
        rows(&mut app),
        [
            "DEL Cancel, Orders",
            "POST Create, Orders",
            "GET List, Orders",
            "dev, Environment",
        ]
    );
    assert_eq!(headings(&mut app), ["Request", "Environment"]);
    app.press("escape");
    mouse_search(&mut app, "dev");
    assert_eq!(rows(&mut app), ["dev, Environment"]);
    assert_eq!(headings(&mut app), ["Environment"]);
}

#[gpui_kit::test]
fn the_arrows_move_the_choice_and_go_around(cx: &mut TestAppContext) {
    let shop = shop();
    let mut app = open_requests(&shop, cx);
    keyboard_search(&mut app, "c");
    assert_eq!(rows(&mut app).len(), 2);
    assert_eq!(selected(&mut app), [0]);
    app.press("down");
    assert_eq!(selected(&mut app), [1]);
    app.press("down");
    assert_eq!(selected(&mut app), [0]);
    app.press("up");
    assert_eq!(selected(&mut app), [1]);
    assert!(app.is_focused(FIELD));
    assert_eq!(app.label(("found", 1_usize)), "POST Create, Orders");
    app.click(("found", 1_usize));
    assert!(!app.has(FIELD));
    assert_eq!(app.tabs(), ["POST Create, preview*"]);
}

#[gpui_kit::test]
fn enter_opens_the_chosen_request_as_a_preview_in_the_request_menu(cx: &mut TestAppContext) {
    let shop = shop();
    let mut app = open_requests(&shop, cx);
    app.press("cmd-4");
    assert_ne!(app.menu(), Menu::Request);
    keyboard_search(&mut app, "creat");
    app.press("enter");
    assert_eq!(app.menu(), Menu::Request);
    assert_eq!(app.tabs(), ["POST Create, preview*"]);
    assert!(!app.has(FIELD));
    assert_eq!(app.label(("request", 2_usize)), "POST Create");
}

#[gpui_kit::test]
fn a_click_opens_a_request_as_a_preview_and_leaves_the_kept_tabs(cx: &mut TestAppContext) {
    let shop = shop();
    let mut app = open_requests(&shop, cx);
    app.click_row("Orders");
    double_click(&mut app, "List");
    mouse_search(&mut app, "creat");
    app.click(("found", 0_usize));
    assert_eq!(app.tabs(), ["GET List", "POST Create, preview*"]);
    assert!(!app.has(FIELD));
    mouse_search(&mut app, "cancel");
    app.click(("found", 0_usize));
    assert_eq!(app.tabs(), ["GET List", "DEL Cancel, preview*"]);
    mouse_search(&mut app, "list");
    app.click(("found", 0_usize));
    assert_eq!(app.tabs(), ["GET List*", "DEL Cancel, preview"]);
}

#[gpui_kit::test]
fn enter_opens_an_environment_in_the_environment_menu(cx: &mut TestAppContext) {
    let shop = shop();
    let mut app = open_requests(&shop, cx);
    keyboard_search(&mut app, "dev");
    app.press("enter");
    assert_eq!(app.menu(), Menu::Environment);
    assert!(app.has(("variable-value", 0_usize)));
    assert!(!app.has(FIELD));
}

#[gpui_kit::test]
fn a_click_opens_an_environment_in_the_environment_menu(cx: &mut TestAppContext) {
    let shop = shop();
    let mut app = open_requests(&shop, cx);
    mouse_search(&mut app, "dev");
    app.click(("found", 0_usize));
    assert_eq!(app.menu(), Menu::Environment);
    assert!(app.has(("variable-value", 0_usize)));
}

#[gpui_kit::test]
fn escape_gives_the_focus_back_to_where_the_search_was_opened(cx: &mut TestAppContext) {
    let shop = shop();
    let mut app = two_opened(&shop, cx);
    app.click(("tab", 0_usize));
    assert!(app.is_focused(("tab", 0_usize)));
    keyboard_search(&mut app, "c");
    app.press("escape");
    assert!(!app.has(FIELD));
    assert!(app.is_focused(("tab", 0_usize)));
    app.click("search");
    app.press("escape");
    assert!(app.is_focused("search"));
}

#[gpui_kit::test]
fn tab_closes_the_list_and_gives_the_focus_back(cx: &mut TestAppContext) {
    let shop = shop();
    let mut app = two_opened(&shop, cx);
    app.click(("tab", 0_usize));
    app.press("cmd-k");
    app.press("tab");
    assert!(!app.has(FIELD));
    assert!(app.is_focused(("tab", 0_usize)));
}

#[gpui_kit::test]
fn another_menu_closes_the_list(cx: &mut TestAppContext) {
    let shop = shop();
    let mut app = open_requests(&shop, cx);
    app.press("cmd-k");
    assert!(app.has(FIELD));
    app.press("cmd-4");
    assert_ne!(app.menu(), Menu::Request);
    assert!(!app.has(FIELD));
    app.click("search");
    assert!(app.has(FIELD));
    app.click(("menu", Menu::Request as usize));
    assert_eq!(app.menu(), Menu::Request);
    assert!(!app.has(FIELD));
}

#[gpui_kit::test]
fn a_text_that_nothing_matches_says_so(cx: &mut TestAppContext) {
    let shop = shop();
    let mut app = open_requests(&shop, cx);
    keyboard_search(&mut app, "zzz");
    assert!(app.says("No request or environment matches"));
    assert_eq!(rows(&mut app), Vec::<String>::new());
    app.press("enter");
    assert!(app.has(FIELD));
    app.press("escape");
    mouse_search(&mut app, "zzz");
    assert!(app.says("No request or environment matches"));
}

#[gpui_kit::test]
fn thai_text_is_searched_while_the_input_method_still_composes_it(cx: &mut TestAppContext) {
    let shop = shop_with([(in_orders("create"), request("สั่งซื้อ", "POST"))]);
    let mut app = open_requests(&shop, cx);
    app.press("cmd-k");
    compose(&mut app, "สั่ง");
    assert_eq!(rows(&mut app), ["POST สั่งซื้อ, Orders"]);
    assert!(rows(&mut app).iter().all(|row| thai(row)));
    app.press("enter");
    assert!(app.has(FIELD));
    assert_eq!(app.tabs(), Vec::<String>::new());
    app.write("สั่ง");
    app.press("enter");
    assert_eq!(app.tabs(), ["POST สั่งซื้อ, preview*"]);
    mouse_search(&mut app, "สั่ง");
    assert_eq!(rows(&mut app), ["POST สั่งซื้อ, Orders"]);
}

#[gpui_kit::test]
fn a_secret_value_is_never_found_and_never_shown(cx: &mut TestAppContext) {
    let mut pay = request("Pay", "POST");
    pay.url = "http://shop.test/demo-token-not-real/pay".to_owned();
    let shop = shop_with([(in_orders("pay"), pay)]);
    let mut app = open_requests(&shop, cx);
    keyboard_search(&mut app, "demo-token");
    assert_eq!(rows(&mut app), Vec::<String>::new());
    app.press("escape");
    mouse_search(&mut app, "shop.test pay");
    assert_eq!(rows(&mut app), ["POST Pay, Orders"]);
    let shown = app.texts().into_iter().chain(app.labels());
    let leaked: Vec<_> = shown.filter(|text| text.contains("demo-token")).collect();
    assert_eq!(leaked, Vec::<String>::new());
    assert!(app.texts().iter().any(|text| text.contains("/pay")));
}

#[gpui_kit::test]
fn the_parts_that_match_are_marked_in_the_name(cx: &mut TestAppContext) {
    let shop = shop_with([(in_orders("create"), request("Create ORDER สั่งซื้อ", "POST"))]);
    let mut app = open_requests(&shop, cx);
    keyboard_search(&mut app, "ord ate สั่ง");
    assert_eq!(marked(&mut app, 0), ["ate", "ORD", "สั่ง"]);
    app.press("escape");
    mouse_search(&mut app, "cre eat");
    assert_eq!(marked(&mut app, 0), ["Creat"]);
}

#[gpui_kit::test]
fn a_new_request_with_no_name_is_listed_by_the_words_of_the_sidebar(cx: &mut TestAppContext) {
    let shop = shop();
    let mut app = open_requests(&shop, cx);
    app.press("cmd-t");
    keyboard_search(&mut app, "new req");
    assert_eq!(rows(&mut app), ["GET New request"]);
    assert_eq!(marked(&mut app, 0), ["New", "req"]);
}
