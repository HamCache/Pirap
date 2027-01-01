mod common;

use common::Opened;
use common::requests::{document, open_requests, path, request};
use common::shop::{Shop, dev, dev_document};
use gpui_kit::TestAppContext;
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
