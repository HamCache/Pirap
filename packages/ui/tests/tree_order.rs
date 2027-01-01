mod common;

use std::time::Duration;

use common::Opened;
use common::requests::{document, open_requests, path, request};
use common::shop::{Shop, dev, dev_document};
use gpui_kit::{Modifiers, MouseButton, Pixels, Point, TestAppContext, point, px};
use pirap_application::ports::DocumentStore as _;
use pirap_domain::{Document, Group};

const ORDERS: &str = "collections/orders/collection.yaml";
const REALTIME: &str = "collections/orders/realtime/folder.yaml";
const LIST: &str = "collections/orders/list.yaml";
const CREATE: &str = "collections/orders/create.yaml";
const CANCEL: &str = "collections/orders/cancel.yaml";
const EVENTS: &str = "collections/orders/realtime/events.yaml";

const AS_MADE: [&str; 4] = ["list.yaml", "create.yaml", "realtime", "cancel.yaml"];

fn group(name: &str, order: &[&str]) -> Group {
    Group {
        name: name.to_owned(),
        order: order.iter().map(|&entry| entry.to_owned()).collect(),
        ..Group::default()
    }
}

fn shop() -> Shop {
    Shop::with([
        (dev(), dev_document()),
        (
            path(ORDERS),
            Document::Collection(group("Orders", &AS_MADE)),
        ),
        (path(LIST), document(request("List", "GET"))),
        (path(CREATE), document(request("Create", "POST"))),
        (path(CANCEL), document(request("Cancel", "DELETE"))),
        (path(REALTIME), Document::Folder(group("Realtime", &[]))),
        (path(EVENTS), document(request("Events", "GET"))),
    ])
}

fn opened<'a>(shop: &Shop, cx: &'a mut TestAppContext) -> Opened<'a> {
    let mut app = open_requests(shop, cx);
    app.click_row("Orders");
    app.click_row("Realtime");
    app
}

fn order_of(shop: &Shop, file: &str) -> Vec<String> {
    let loaded = shop.workspace.documents.load(&path(file));
    match loaded.expect("the document is there").document {
        Document::Collection(group) | Document::Folder(group) => group.order,
        other => panic!("{file} has no order: {other:?}"),
    }
}

fn rows(app: &mut Opened<'_>) -> Vec<String> {
    let shell = app.shell.clone();
    shell.read_with(app.cx, |shell, cx| {
        let menu = &shell.request.read(cx).model.menu;
        menu.tree.iter().map(|item| item.name.clone()).collect()
    })
}

fn has_focus(app: &mut Opened<'_>, name: &str) -> bool {
    let row = app.row(name);
    app.is_focused(("request", row))
}

fn tab_to_row(app: &mut Opened<'_>, name: &str) {
    for _ in 0..60 {
        if has_focus(app, name) {
            return;
        }
        app.press("tab");
    }
    panic!("Tab does not reach the row {name}");
}

fn step(app: &mut Opened<'_>, key: &str, expected: &[&str]) {
    app.press(key);
    app.wait_until(&format!("{key} gives {expected:?}"), |app| {
        app.settle();
        rows(app) == expected
    });
    app.settle();
}

#[gpui_kit::test]
fn option_with_an_arrow_moves_a_row_and_the_focus_stays_on_it(cx: &mut TestAppContext) {
    let shop = shop();
    let mut app = opened(&shop, cx);
    tab_to_row(&mut app, "Create");

    let up = ["Orders", "Create", "List", "Realtime", "Events", "Cancel"];
    step(&mut app, "alt-up", &up);
    assert_eq!(
        order_of(&shop, ORDERS),
        ["create.yaml", "list.yaml", "realtime", "cancel.yaml"]
    );
    assert!(has_focus(&mut app, "Create"));
    assert!(app.says("Moved \"Create\""), "{:?}", app.texts());
    assert!(app.has("tree-undo"));

    let past_the_folder = ["Orders", "List", "Realtime", "Events", "Create", "Cancel"];
    let back = ["Orders", "List", "Create", "Realtime", "Events", "Cancel"];
    step(&mut app, "alt-down", &back);
    assert_eq!(order_of(&shop, ORDERS), AS_MADE);
    step(&mut app, "alt-down", &past_the_folder);
    assert!(has_focus(&mut app, "Create"));

    app.press("alt-right");
    assert_eq!(rows(&mut app), past_the_folder);
    app.close();
}

#[gpui_kit::test]
fn undo_after_a_step_puts_the_row_back_and_gives_it_the_focus(cx: &mut TestAppContext) {
    let shop = shop();
    let mut app = opened(&shop, cx);
    tab_to_row(&mut app, "Cancel");
    let stepped = ["Orders", "List", "Create", "Cancel", "Realtime", "Events"];
    step(&mut app, "alt-up", &stepped);

    for _ in 0..60 {
        if app.has("tree-undo") && app.is_focused("tree-undo") {
            break;
        }
        app.press("tab");
    }
    assert!(app.is_focused("tree-undo"));
    let before = ["Orders", "List", "Create", "Realtime", "Events", "Cancel"];
    step(&mut app, "enter", &before);

    assert_eq!(order_of(&shop, ORDERS), AS_MADE);
    assert!(app.says("Moved back"));
    assert!(has_focus(&mut app, "Cancel"));
    app.close();
}

fn middle(app: &mut Opened<'_>, name: &str, part: f32) -> Point<Pixels> {
    let row = app.row(name);
    let bounds = app.find(("request", row)).bounds();
    let down = bounds.size.height * part;
    point(bounds.center().x, bounds.origin.y + down)
}

fn move_to(app: &mut Opened<'_>, place: Point<Pixels>) {
    app.cx
        .simulate_mouse_move(place, MouseButton::Left, Modifiers::none());
    app.settle();
}

fn pick_up(app: &mut Opened<'_>, name: &str) {
    let from = middle(app, name, 0.5);
    app.cx
        .simulate_mouse_down(from, MouseButton::Left, Modifiers::none());
    move_to(app, from + point(px(0.), px(6.)));
}

fn release(app: &mut Opened<'_>, place: Point<Pixels>) {
    app.cx
        .simulate_mouse_up(place, MouseButton::Left, Modifiers::none());
    app.settle();
}

fn drag(app: &mut Opened<'_>, name: &str, onto: &str, part: f32) -> Point<Pixels> {
    pick_up(app, name);
    let to = middle(app, onto, part);
    move_to(app, to);
    to
}

fn wait_for_rows(app: &mut Opened<'_>, expected: &[&str]) {
    app.wait_until(&format!("the rows are {expected:?}"), |app| {
        app.settle();
        rows(app) == expected
    });
}

fn files_of(shop: &Shop) -> (Vec<String>, Vec<String>) {
    (order_of(shop, ORDERS), order_of(shop, REALTIME))
}

#[gpui_kit::test]
fn a_drop_between_rows_writes_the_order_at_once_and_can_be_undone(cx: &mut TestAppContext) {
    let shop = shop();
    let mut app = opened(&shop, cx);

    let to = drag(&mut app, "Cancel", "List", 0.2);
    assert_eq!(order_of(&shop, ORDERS), AS_MADE, "nothing before the drop");
    release(&mut app, to);

    wait_for_rows(
        &mut app,
        &["Orders", "Cancel", "List", "Create", "Realtime", "Events"],
    );
    assert_eq!(
        order_of(&shop, ORDERS),
        ["cancel.yaml", "list.yaml", "create.yaml", "realtime"]
    );
    assert!(app.says("Moved \"Cancel\""), "{:?}", app.texts());
    assert!(app.tabs().is_empty(), "a drag opens nothing");

    app.click("tree-undo");
    wait_for_rows(
        &mut app,
        &["Orders", "List", "Create", "Realtime", "Events", "Cancel"],
    );
    assert_eq!(order_of(&shop, ORDERS), AS_MADE);
    app.close();
}

#[gpui_kit::test]
fn a_drag_and_the_arrows_give_the_same_order(cx: &mut TestAppContext) {
    let shop = shop();
    let mut app = opened(&shop, cx);

    let to = drag(&mut app, "List", "Create", 0.8);
    release(&mut app, to);

    wait_for_rows(
        &mut app,
        &["Orders", "Create", "List", "Realtime", "Events", "Cancel"],
    );
    assert_eq!(
        order_of(&shop, ORDERS),
        ["create.yaml", "list.yaml", "realtime", "cancel.yaml"]
    );
    app.close();
}

#[gpui_kit::test]
fn a_drop_into_an_open_folder_moves_the_file(cx: &mut TestAppContext) {
    let shop = shop();
    let mut app = opened(&shop, cx);

    let to = drag(&mut app, "List", "Realtime", 0.5);
    release(&mut app, to);

    wait_for_rows(
        &mut app,
        &["Orders", "Create", "Realtime", "List", "Events", "Cancel"],
    );
    assert_eq!(order_of(&shop, REALTIME)[0], "list.yaml");
    assert!(app.says("Moved \"List\" to \"Realtime\""));
    app.close();
}

#[gpui_kit::test]
fn escape_during_a_drag_leaves_the_files_and_the_folders_as_they_were(cx: &mut TestAppContext) {
    let shop = shop();
    let mut app = open_requests(&shop, cx);
    app.click_row("Orders");
    let closed = ["Orders", "List", "Create", "Realtime", "Cancel"];
    let as_it_was = files_of(&shop);

    let to = drag(&mut app, "List", "Realtime", 0.5);
    app.cx.executor().advance_clock(Duration::from_millis(900));
    wait_for_rows(
        &mut app,
        &["Orders", "List", "Create", "Realtime", "Events", "Cancel"],
    );
    app.press("escape");
    wait_for_rows(&mut app, &closed);
    release(&mut app, to);

    assert_eq!(rows(&mut app), closed);
    assert_eq!(files_of(&shop), as_it_was);
    assert!(!app.has("tree-note"));
    assert!(app.tabs().is_empty());
    app.close();
}

#[gpui_kit::test]
fn holding_over_a_closed_folder_opens_it_and_not_before(cx: &mut TestAppContext) {
    let shop = shop();
    let mut app = open_requests(&shop, cx);
    app.click_row("Orders");

    let to = drag(&mut app, "List", "Realtime", 0.5);
    app.cx.executor().advance_clock(Duration::from_millis(400));
    app.settle();
    assert!(!rows(&mut app).contains(&"Events".to_owned()));
    app.cx.executor().advance_clock(Duration::from_millis(500));
    wait_for_rows(
        &mut app,
        &["Orders", "List", "Create", "Realtime", "Events", "Cancel"],
    );
    let into = middle(&mut app, "Events", 0.8);
    move_to(&mut app, into);
    assert_ne!(to, into);
    release(&mut app, into);

    wait_for_rows(
        &mut app,
        &["Orders", "Create", "Realtime", "Events", "List", "Cancel"],
    );
    assert_eq!(order_of(&shop, REALTIME), ["events.yaml", "list.yaml"]);
    app.close();
}

#[gpui_kit::test]
fn a_folder_dragged_into_itself_says_why_and_changes_nothing(cx: &mut TestAppContext) {
    let shop = shop();
    let mut app = opened(&shop, cx);
    let as_it_was = files_of(&shop);

    let to = drag(&mut app, "Realtime", "Events", 0.5);
    assert!(
        app.says("A folder cannot move inside itself"),
        "{:?}",
        app.texts()
    );
    release(&mut app, to);

    assert_eq!(files_of(&shop), as_it_was);
    assert!(!app.says("A folder cannot move inside itself"));
    app.close();
}

fn built(app: &mut Opened<'_>) -> usize {
    let shell = app.shell.clone();
    app.cx.update(|window, _| window.refresh());
    app.settle();
    shell.read_with(app.cx, |shell, cx| shell.request.read(cx).rows_built())
}

#[gpui_kit::test]
fn two_thousand_rows_build_only_those_in_view(cx: &mut TestAppContext) {
    let many = (0..2000).map(|number| {
        let file = format!("collections/orders/r{number:04}.yaml");
        let name = format!("R{number:04}");
        (path(&file), document(request(&name, "GET")))
    });
    let orders = (path(ORDERS), Document::Collection(group("Orders", &[])));
    let shop = Shop::with(many.chain([(dev(), dev_document()), orders]));
    let mut app = open_requests(&shop, cx);
    app.click_row("Orders");
    assert_eq!(rows(&mut app).len(), 2001);
    assert!((10..100).contains(&built(&mut app)), "{}", built(&mut app));
    drag(&mut app, "R0002", "R0005", 0.2);
    assert!((10..100).contains(&built(&mut app)), "{}", built(&mut app));
    app.press("escape");
    app.close();
}
