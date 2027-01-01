mod common;

use std::time::Duration;

use common::requests::{document, enter, open_requests, path, request};
use common::shop::{Shop, dev, dev_document};
use common::{Opened, open_as_saved};
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{Modifiers, MouseButton, Pixels, Point, TestAppContext, point, px};
use pirap_application::ports::DocumentStore as _;
use pirap_domain::request::Request;
use pirap_domain::{DocPath, Document, Group, VarName, Variable, VariableValue};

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
    app.click_arrow("Orders");
    app.click_arrow("Realtime");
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
    app.click_arrow("Orders");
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

const USERS: &str = "collections/users/collection.yaml";

fn with_value(name: &str, value: &str) -> Variable {
    Variable::plain(VarName::parse(name).expect("a test name"), value)
}

fn two_collections() -> Shop {
    let users = Group {
        variables: vec![with_value("api_key", "made-up-of-users")],
        ..group("Users", &[])
    };
    let orders = Group {
        variables: vec![
            with_value("api_key", "made-up-of-orders"),
            with_value("page", "2"),
            Variable::secret(VarName::parse("token").expect("a test name")),
        ],
        ..group("Orders", &["list.yaml", "create.yaml"])
    };
    let list = Request {
        url: "http://shop.test/{{api_key}}/{{page}}/{{token}}".to_owned(),
        ..request("List", "GET")
    };
    let shop = Shop::with([
        (dev(), dev_document()),
        (path(ORDERS), Document::Collection(orders)),
        (path(LIST), document(list)),
        (path(CREATE), document(request("Create", "POST"))),
        (path(USERS), Document::Collection(users)),
    ]);
    shop.put_secret(&path(ORDERS), "token", "made-up-token");
    shop
}

fn variables_of(shop: &Shop, file: &str) -> Vec<(String, String)> {
    let loaded = shop.workspace.documents.load(&path(file));
    let Document::Collection(group) = loaded.expect("the document is there").document else {
        panic!("{file} is no collection");
    };
    let plain = |variable: Variable| match variable.value {
        VariableValue::Plain(value) => (variable.name.as_str().to_owned(), value),
        _ => (variable.name.as_str().to_owned(), "kept apart".to_owned()),
    };
    group.variables.into_iter().map(plain).collect()
}

fn url_of(shop: &Shop, file: &str) -> Option<String> {
    match shop.workspace.documents.load(&path(file)).ok()?.document {
        Document::Request(request) => Some(request.url),
        other => panic!("{file} is no request: {other:?}"),
    }
}

fn pairs(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
    let owned = |&(name, value): &(&str, &str)| (name.to_owned(), value.to_owned());
    pairs.iter().map(owned).collect()
}

#[gpui_kit::test]
fn a_drop_into_another_collection_asks_and_shows_what_goes_along(cx: &mut TestAppContext) {
    let shop = two_collections();
    let mut app = open_requests(&shop, cx);
    app.click_row("Orders");
    let moved = "collections/users/list.yaml";
    let before = variables_of(&shop, USERS);

    let to = drag(&mut app, "List", "Users", 0.5);
    release(&mut app, to);
    app.wait_until("the question is asked", |app| app.has("confirm-across"));

    assert!(app.says("Move \"List\" to \"Users\"?"), "{:?}", app.texts());
    assert!(
        app.says("Variables that go along: page, token"),
        "{:?}",
        app.texts()
    );
    assert!(app.says("Stays secret: token"));
    assert!(app.says(
        "\"Users\" has another value for api_key, so the request will use api_key_2 and send the same value as before"
    ));
    assert!(!app.texts().iter().any(|text| text.contains("made-up")));
    assert!(app.is_focused("leave-question"));
    assert!(url_of(&shop, LIST).is_some(), "nothing before the answer");

    app.click("leave-question");
    assert!(!app.has("confirm-across"));
    assert!(url_of(&shop, LIST).is_some());
    assert_eq!(variables_of(&shop, USERS), before);

    let to = drag(&mut app, "List", "Users", 0.5);
    release(&mut app, to);
    app.wait_until("the question is asked", |app| app.has("confirm-across"));
    app.click("confirm-across");
    app.wait_until("the move is said", |app| {
        app.says("Moved \"List\" to \"Users\" with the variables it uses")
    });

    app.wait_until("the closed collection takes the focus", |app| {
        has_focus(app, "Users")
    });
    assert_eq!(url_of(&shop, LIST), None);
    assert_eq!(
        url_of(&shop, moved).as_deref(),
        Some("http://shop.test/{{api_key_2}}/{{page}}/{{token}}")
    );
    assert_eq!(
        variables_of(&shop, USERS),
        pairs(&[
            ("api_key", "made-up-of-users"),
            ("api_key_2", "made-up-of-orders"),
            ("page", "2"),
            ("token", "kept apart"),
        ])
    );
    let carried = shop.secret_on_disk(&path(USERS), "token");
    assert_eq!(
        carried.as_ref().map(|value| value.expose()),
        Some("made-up-token")
    );

    app.click("tree-undo");
    app.wait_until("the move is undone", |app| app.says("Moved back"));
    assert!(url_of(&shop, LIST).is_some());
    assert_eq!(variables_of(&shop, USERS), before);
    app.close();
}

#[gpui_kit::test]
fn a_request_that_takes_nothing_moves_to_another_collection_at_once(cx: &mut TestAppContext) {
    let shop = two_collections();
    let mut app = open_requests(&shop, cx);
    app.click_row("Orders");

    let to = drag(&mut app, "Create", "Users", 0.5);
    release(&mut app, to);

    app.wait_until("the move is said", |app| {
        app.says("Moved \"Create\" to \"Users\"")
    });
    assert!(!app.has("confirm-across"));
    assert!(url_of(&shop, "collections/users/create.yaml").is_some());
    app.close();
}

#[gpui_kit::test]
fn move_to_and_duplicate_to_reach_another_collection(cx: &mut TestAppContext) {
    let shop = two_collections();
    let mut app = open_requests(&shop, cx);
    app.click_row("Orders");
    let open = |app: &mut Opened<'_>, item: &'static str| {
        let row = app.row("List");
        app.cx
            .update(|window, cx| window.right_click(("request", row), cx));
        app.settle();
        app.click(item);
    };

    open(&mut app, "tree-move-to");
    assert!(app.label("destination-0").contains("Already here"));
    app.click("destination-1");
    app.wait_until("the question is asked", |app| app.has("confirm-across"));
    assert!(app.is_focused("leave-question"));
    app.press("enter");
    assert!(!app.has("confirm-across"));
    assert!(url_of(&shop, LIST).is_some());

    open(&mut app, "tree-duplicate-to");
    assert!(app.says("Duplicate \"List\" to"), "{:?}", app.texts());
    app.click("destination-1");
    app.wait_until("the question is asked", |app| app.has("confirm-across"));
    assert!(
        app.says("Duplicate \"List\" to \"Users\"?"),
        "{:?}",
        app.texts()
    );
    app.click("confirm-across");
    app.wait_until("the copy is said", |app| {
        app.says("Copied \"List\" to \"Users\"")
    });

    assert_eq!(
        url_of(&shop, LIST).as_deref(),
        Some("http://shop.test/{{api_key}}/{{page}}/{{token}}")
    );
    assert_eq!(
        url_of(&shop, "collections/users/List.yaml").as_deref(),
        Some("http://shop.test/{{api_key_2}}/{{page}}/{{token}}")
    );
    app.close();
}

#[gpui_kit::test]
fn a_move_asks_again_when_what_goes_along_is_no_longer_what_was_told(cx: &mut TestAppContext) {
    let shop = two_collections();
    let mut app = open_requests(&shop, cx);
    app.click_row("Orders");
    let to = drag(&mut app, "List", "Users", 0.5);
    release(&mut app, to);
    app.wait_until("the question is asked", |app| app.has("confirm-across"));
    assert!(app.says("Variables that go along: page, token"));

    let users = Group {
        variables: vec![with_value("page", "9")],
        ..group("Users", &[])
    };
    shop.edit_outside(&path(USERS), Document::Collection(users));
    app.settle();
    app.click("confirm-across");
    app.settle();
    let told = "\"Users\" has another value for page, so the request will use page_2 and send the same value as before";
    assert!(app.has("confirm-across"), "{:?}", app.texts());
    assert!(app.says(told), "{:?}", app.texts());
    assert!(url_of(&shop, LIST).is_some(), "nothing before the answer");

    app.click("confirm-across");
    app.wait_until("the move is said", |app| app.has("tree-undo"));
    assert_eq!(
        url_of(&shop, "collections/users/list.yaml").as_deref(),
        Some("http://shop.test/{{api_key}}/{{page_2}}/{{token}}")
    );
    app.close();
}

fn pick_users_for_the_list(app: &mut Opened<'_>, item: &'static str) {
    let row = app.row("List");
    app.cx
        .update(|window, cx| window.right_click(("request", row), cx));
    app.settle();
    app.click(item);
    app.cx
        .update(|window, cx| window.click("destination-1", cx));
}

#[gpui_kit::test]
fn the_question_of_a_move_does_not_come_up_on_another_branch(cx: &mut TestAppContext) {
    for item in ["tree-move-to", "tree-duplicate-to"] {
        let shop = two_collections();
        let mut app = open_requests(&shop, cx);
        app.click_row("Orders");
        pick_users_for_the_list(&mut app, item);
        shop.switch_git_to("other");
        app.settle();
        assert!(!app.has("confirm-across"), "{item}: {:?}", app.texts());
        assert!(url_of(&shop, LIST).is_some());
        app.close();
    }
}

#[gpui_kit::test]
fn the_question_of_a_move_goes_when_the_branch_changes(cx: &mut TestAppContext) {
    let shop = two_collections();
    let mut app = open_requests(&shop, cx);
    app.click_row("Orders");
    pick_users_for_the_list(&mut app, "tree-move-to");
    app.settle();
    assert!(app.has("confirm-across"));
    shop.switch_git_to("other");
    app.settle();
    assert!(!app.has("confirm-across"));
    shop.switch_git_to("main");
    app.settle();
    assert!(!app.has("confirm-across"));
    app.close();
}

#[gpui_kit::test]
fn an_undo_that_is_refused_says_why_and_the_focus_goes_to_the_row(cx: &mut TestAppContext) {
    let shop = two_collections();
    let ping = path("collections/users/ping.yaml");
    (shop.workspace.documents).edit_outside(ping, document(request("Ping", "GET")));
    let mut app = open_requests(&shop, cx);
    app.click_row("Orders");
    let to = drag(&mut app, "List", "Users", 0.5);
    release(&mut app, to);
    app.wait_until("the question is asked", |app| app.has("confirm-across"));
    app.click("confirm-across");
    app.wait_until("the move is said", |app| app.has("tree-undo"));
    app.click_row("Users");
    app.click_row("Ping");
    app.change_url("http://shop.test/{{api_key_2}}");

    for _ in 0..60 {
        if app.is_focused("tree-undo") {
            break;
        }
        app.press("tab");
    }
    app.press("enter");

    app.wait_until("the refusal is said", |app| {
        app.says("api_key_2 came with the move and something else uses it now, so the move stays")
    });
    assert!(!app.has("tree-undo"));
    assert!(has_focus(&mut app, "List"), "{:?}", app.texts());
    assert!(url_of(&shop, "collections/users/list.yaml").is_some());
    app.close();
}

const MOVE_TO_IN_THE_MENU: usize = 3;

fn every_file(shop: &Shop) -> Vec<(DocPath, Document)> {
    let documents = &shop.workspace.documents;
    let mut files = documents.list().expect("the files are listed").documents;
    files.sort();
    let read = |file: DocPath| {
        let loaded = documents.load(&file).expect("the document is there");
        (file, loaded.document)
    };
    files.into_iter().map(read).collect()
}

fn move_with_the_keys(app: &mut Opened<'_>, name: &str, destination: &str) {
    tab_to_row(app, name);
    app.press("shift-f10");
    for _ in 0..MOVE_TO_IN_THE_MENU {
        app.press("down");
    }
    app.press("enter");
    assert!(app.has("destination-1"), "{:?}", app.labels());
    assert!(app.label("destination-1").contains(destination));
    app.press("enter");
}

#[gpui_kit::test]
fn move_to_by_keyboard_gives_the_same_files_as_the_drag(cx: &mut TestAppContext) {
    let with_the_keys = shop();
    let mut app = opened(&with_the_keys, cx);
    move_with_the_keys(&mut app, "List", "Realtime");
    let moved = ["Orders", "Create", "Realtime", "Events", "List", "Cancel"];
    wait_for_rows(&mut app, &moved);
    assert!(app.says("Moved \"List\" to \"Realtime\""));
    app.close();

    let with_the_mouse = shop();
    let mut app = opened(&with_the_mouse, cx);
    let to = drag(&mut app, "List", "Events", 0.8);
    release(&mut app, to);
    wait_for_rows(&mut app, &moved);
    app.close();

    let onto_a_closed_folder = shop();
    let mut app = open_requests(&onto_a_closed_folder, cx);
    app.click_arrow("Orders");
    let to = drag(&mut app, "List", "Realtime", 0.5);
    release(&mut app, to);
    app.wait_until("the move is said", |app| {
        app.says("Moved \"List\" to \"Realtime\"")
    });
    app.close();

    let files = every_file(&with_the_keys);
    assert_eq!(files, every_file(&with_the_mouse));
    assert_eq!(files, every_file(&onto_a_closed_folder));
    assert_eq!(
        order_of(&with_the_keys, REALTIME),
        ["events.yaml", "list.yaml"]
    );
}

fn below_every_row(app: &mut Opened<'_>, last: &str) -> Point<Pixels> {
    middle(app, last, 3.)
}

fn above_every_row(app: &mut Opened<'_>, first: &str) -> Point<Pixels> {
    middle(app, first, -0.4)
}

fn drop_at(app: &mut Opened<'_>, name: &str, place: Point<Pixels>) {
    pick_up(app, name);
    move_to(app, place);
    release(app, place);
}

#[gpui_kit::test]
fn a_drop_at_the_root_takes_no_item_out_of_its_collection(cx: &mut TestAppContext) {
    let shop = shop();
    let mut app = opened(&shop, cx);
    let as_it_was = every_file(&shop);
    let as_shown = rows(&mut app);

    for (name, is_below) in [("Cancel", true), ("List", false)] {
        let place = if is_below {
            below_every_row(&mut app, "Cancel")
        } else {
            above_every_row(&mut app, "Orders")
        };
        drop_at(&mut app, name, place);
        assert_eq!(every_file(&shop), as_it_was, "{name}");
        assert_eq!(rows(&mut app), as_shown, "{name}");
        assert!(!app.has("tree-undo"), "{name}: nothing was moved");
    }

    let place = below_every_row(&mut app, "Cancel");
    drop_at(&mut app, "Realtime", place);
    wait_for_rows(
        &mut app,
        &["Orders", "List", "Create", "Cancel", "Realtime", "Events"],
    );
    let files = |files: Vec<(DocPath, Document)>| -> Vec<DocPath> {
        files.into_iter().map(|(file, _)| file).collect()
    };
    assert_eq!(files(every_file(&shop)), files(as_it_was));
    app.close();
}

#[gpui_kit::test]
fn the_order_is_the_same_after_the_app_is_closed_and_opened(cx: &mut TestAppContext) {
    let shop = shop();
    let users = Document::Collection(group("Users", &[]));
    (shop.workspace.documents).edit_outside(path(USERS), users);
    let mut app = opened(&shop, cx);

    let to = drag(&mut app, "Cancel", "List", 0.2);
    release(&mut app, to);
    wait_for_rows(
        &mut app,
        &[
            "Orders", "Cancel", "List", "Create", "Realtime", "Events", "Users",
        ],
    );
    let to = drag(&mut app, "Create", "Events", 0.8);
    release(&mut app, to);
    wait_for_rows(
        &mut app,
        &[
            "Orders", "Cancel", "List", "Realtime", "Events", "Create", "Users",
        ],
    );
    let to = drag(&mut app, "Users", "Orders", 0.2);
    release(&mut app, to);
    let arranged = [
        "Users", "Orders", "Cancel", "List", "Realtime", "Events", "Create",
    ];
    wait_for_rows(&mut app, &arranged);
    app.close();

    let mut again = enter(&shop, open_as_saved(&shop.fakes, cx));
    for (group, inside) in [("Orders", "List"), ("Realtime", "Events")] {
        if !rows(&mut again).contains(&inside.to_owned()) {
            again.click_arrow(group);
        }
    }
    assert_eq!(rows(&mut again), arranged);
    assert_eq!(
        order_of(&shop, ORDERS),
        ["cancel.yaml", "list.yaml", "realtime"]
    );
    assert_eq!(order_of(&shop, REALTIME), ["events.yaml", "create.yaml"]);
    again.close();
}

#[gpui_kit::test]
fn a_step_after_another_branch_moves_the_row_with_the_focus(cx: &mut TestAppContext) {
    let shop = shop();
    let mut app = opened(&shop, cx);
    tab_to_row(&mut app, "Create");
    let first = ["Orders", "Create", "List", "Realtime", "Events", "Cancel"];
    step(&mut app, "alt-up", &first);
    shop.switch_git_to("feature");
    app.settle();

    tab_to_row(&mut app, "List");
    let second = ["Orders", "Create", "Realtime", "Events", "List", "Cancel"];
    step(&mut app, "alt-down", &second);
    assert!(has_focus(&mut app, "List"));
    let third = ["Orders", "Create", "Realtime", "Events", "Cancel", "List"];
    step(&mut app, "alt-down", &third);
    assert!(has_focus(&mut app, "List"));
    app.close();
}

#[gpui_kit::test]
fn a_move_that_ends_late_leaves_the_focus_where_the_user_is_by_then(cx: &mut TestAppContext) {
    let shop = shop();
    let mut app = opened(&shop, cx);
    app.click_row("List");
    tab_to_row(&mut app, "Create");
    app.cx.update(|window, cx| {
        window.press("alt-up", cx);
        window.click("url", cx);
    });
    wait_for_rows(
        &mut app,
        &["Orders", "Create", "List", "Realtime", "Events", "Cancel"],
    );
    app.settle();
    assert!(!has_focus(&mut app, "Create"));
    app.write("typed");
    assert!(app.shown_url().contains("typed"), "{}", app.shown_url());
    app.close();
}

fn start_to_rename(app: &mut Opened<'_>, name: &str, typed: &str) {
    let row = app.row(name);
    app.click(("row-menu", row));
    app.click("tree-rename");
    app.replace(typed);
}

#[gpui_kit::test]
fn rows_can_be_dragged_while_the_row_that_gets_a_name_is_folded_away(cx: &mut TestAppContext) {
    let shop = shop();
    let billing = path("collections/orders/billing/folder.yaml");
    (shop.workspace.documents).edit_outside(billing, Document::Folder(group("Billing", &[])));
    let mut app = opened(&shop, cx);
    start_to_rename(&mut app, "Events", "Live events");
    app.click_arrow("Realtime");
    assert!(!app.has("tree-name"));

    let to = drag(&mut app, "Create", "List", 0.2);
    release(&mut app, to);
    app.wait_until("the row has moved", |app| {
        order_of(&shop, ORDERS)[0] == "create.yaml" && app.has("tree-undo")
    });
    let to = drag(&mut app, "Realtime", "Billing", 0.5);
    release(&mut app, to);
    app.wait_until("the folder has moved", |app| {
        app.says("Moved \"Realtime\" to \"Billing\"")
    });

    for folder in ["Billing", "Realtime"] {
        if !rows(&mut app).contains(&"Events".to_owned()) {
            app.click_arrow(folder);
        }
    }
    app.click("tree-name");
    app.press("enter");
    app.wait_until("the typed name is used", |app| {
        rows(app).contains(&"Live events".to_owned())
    });
    app.close();
}

#[gpui_kit::test]
fn rows_can_be_dragged_after_the_row_that_gets_a_name_is_deleted(cx: &mut TestAppContext) {
    let shop = shop();
    let mut app = opened(&shop, cx);
    start_to_rename(&mut app, "Create", "Make");
    shop.delete_outside(&path(CREATE));
    wait_for_rows(
        &mut app,
        &["Orders", "List", "Realtime", "Events", "Cancel"],
    );
    assert!(!app.has("tree-name"));

    let to = drag(&mut app, "Cancel", "List", 0.2);
    release(&mut app, to);

    wait_for_rows(
        &mut app,
        &["Orders", "Cancel", "List", "Realtime", "Events"],
    );
    app.close();
}

#[gpui_kit::test]
fn a_drop_on_the_drafts_moves_nothing(cx: &mut TestAppContext) {
    let shop = shop();
    let mut app = opened(&shop, cx);
    app.click_row("List");
    app.change_url("http://shop.test/changed");
    app.wait_until("the draft is listed", |app| app.has(("draft", 0_usize)));
    let as_it_was = every_file(&shop);
    let as_shown = rows(&mut app);

    let draft = app.find(("draft", 0_usize)).bounds().center();
    drop_at(&mut app, "Create", draft);

    assert_eq!(every_file(&shop), as_it_was);
    assert_eq!(rows(&mut app), as_shown);
    assert!(!app.has("tree-undo"), "nothing was moved");
    app.close();
}

#[gpui_kit::test]
fn option_with_an_arrow_in_the_name_of_a_row_leaves_the_row_where_it_is(cx: &mut TestAppContext) {
    let shop = shop();
    let mut app = opened(&shop, cx);
    let as_shown = rows(&mut app);
    start_to_rename(&mut app, "Create", "Make");

    for key in ["alt-up", "alt-down", "alt-down"] {
        app.press(key);
        assert_eq!(rows(&mut app), as_shown, "{key}");
        assert!(!app.has("tree-undo"), "{key}: nothing was moved");
        assert!(app.is_focused("tree-name"), "{key}");
    }
    assert_eq!(order_of(&shop, ORDERS), AS_MADE);
    app.press("enter");
    app.wait_until("the typed name is used", |app| {
        rows(app).contains(&"Make".to_owned())
    });
    app.close();
}

#[gpui_kit::test]
fn a_folder_that_opened_for_a_drag_closes_when_nothing_is_dropped(cx: &mut TestAppContext) {
    let shop = shop();
    let mut app = open_requests(&shop, cx);
    app.click_arrow("Orders");
    let closed = ["Orders", "List", "Create", "Realtime", "Cancel"];
    let as_it_was = files_of(&shop);
    let beside_the_list = app.find(("request", 0_usize)).bounds().right() + px(300.);

    drag(&mut app, "List", "Realtime", 0.5);
    app.cx.executor().advance_clock(Duration::from_millis(900));
    wait_for_rows(
        &mut app,
        &["Orders", "List", "Create", "Realtime", "Events", "Cancel"],
    );
    let outside = point(beside_the_list, px(300.));
    move_to(&mut app, outside);
    release(&mut app, outside);

    wait_for_rows(&mut app, &closed);
    assert_eq!(files_of(&shop), as_it_was);
    app.close();
}
