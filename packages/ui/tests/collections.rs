mod common;

use std::time::Duration;

use common::Opened;
use common::requests::{document, enter, open_requests, path, request};
use common::server::SlowServer;
use common::shop::{Shop, dev, dev_document};
use gpui_kit::TestAppContext;
use gpui_kit::test::TestWindowExt as _;
use pirap_application::ports::{DocumentStore as _, StoreError};
use pirap_domain::{DocKind, DocPath, Document, Group, LanguageCode, Settings};
use pirap_text::{Language, Msg};

#[derive(Debug, Clone, Copy)]
enum By {
    Mouse,
    RightClick,
    Keys,
}

const EACH_WAY: [By; 3] = [By::Mouse, By::RightClick, By::Keys];

const ORDERS: &str = "collections/orders/collection.yaml";
const REALTIME: &str = "collections/orders/realtime/folder.yaml";
const LIST: &str = "collections/orders/list.yaml";
const CREATE: &str = "collections/orders/create.yaml";
const EVENTS: &str = "collections/orders/realtime/events.yaml";

fn group(name: &str, order: &[&str]) -> Group {
    Group {
        name: name.to_owned(),
        order: order.iter().map(|&entry| entry.to_owned()).collect(),
        ..Group::default()
    }
}

fn shop() -> Shop {
    let orders = group("Orders", &["list.yaml", "create.yaml", "realtime"]);
    Shop::with([
        (dev(), dev_document()),
        (path(ORDERS), Document::Collection(orders)),
        (path(LIST), document(request("List", "GET"))),
        (path(CREATE), document(request("Create", "POST"))),
        (path(REALTIME), Document::Folder(group("Realtime", &[]))),
        (path(EVENTS), document(request("Events", "GET"))),
    ])
}

fn in_each_way(cx: &mut TestAppContext, check: impl Fn(&Shop, &mut Opened<'_>, By)) {
    for by in EACH_WAY {
        let shop = shop();
        let mut app = open_requests(&shop, cx);
        app.click_row("Orders");
        app.click_row("Realtime");
        check(&shop, &mut app, by);
        app.close();
    }
}

fn is_on_disk(shop: &Shop, file: &str) -> bool {
    shop.workspace.documents.load(&path(file)).is_ok()
}

fn title_on_disk(shop: &Shop, file: &str) -> String {
    let file: DocPath = path(file);
    let loaded = shop.workspace.documents.load(&file);
    let loaded = loaded.expect("the document is there");
    loaded.document.title(&file).to_owned()
}

fn title_in_the_row(shop: &Shop, app: &mut Opened<'_>, name: &str) -> (String, String) {
    let row = app.row(name);
    let shell = app.shell.clone();
    let file = shell.read_with(app.cx, |shell, cx| {
        shell.request.read(cx).model.menu.tree[row].path.clone()
    });
    let title = title_on_disk(shop, file.as_str());
    (file.as_str().to_owned(), title)
}

fn has_row(app: &mut Opened<'_>, name: &str) -> bool {
    let shell = app.shell.clone();
    shell.read_with(app.cx, |shell, cx| {
        let menu = &shell.request.read(cx).model.menu;
        menu.tree.iter().any(|item| item.name == name)
    })
}

fn tab_to(app: &mut Opened<'_>, id: impl Fn() -> gpui_kit::ElementId) {
    for _ in 0..60 {
        if app.has(id()) && app.is_focused(id()) {
            return;
        }
        app.press("tab");
    }
    panic!("Tab does not reach {:?}", id());
}

fn open_menu(app: &mut Opened<'_>, name: &str, by: By) {
    let row = app.row(name);
    match by {
        By::Mouse => app.click(("row-menu", row)),
        By::RightClick => {
            app.cx
                .update(|window, cx| window.right_click(("request", row), cx));
            app.settle();
        }
        By::Keys => {
            tab_to(app, || ("request", row).into());
            app.press("shift-f10");
        }
    }
    assert!(
        app.has("menu"),
        "{by:?} opens the menu of {name}: {:?}",
        app.labels()
    );
}

fn pick(app: &mut Opened<'_>, name: &str, by: By, (item, place): (&'static str, usize)) {
    open_menu(app, name, by);
    match by {
        By::Mouse | By::RightClick => app.click(item),
        By::Keys => {
            for _ in 0..place {
                app.press("down");
            }
            app.press("enter");
        }
    }
}

fn confirm_delete(app: &mut Opened<'_>, by: By) {
    match by {
        By::Mouse | By::RightClick => app.click("confirm-delete"),
        By::Keys => {
            assert!(app.is_focused("leave-question"));
            tab_to(app, || "confirm-delete".into());
            app.press("enter");
        }
    }
}

#[gpui_kit::test]
fn the_menu_of_a_row_offers_what_its_kind_can_do(cx: &mut TestAppContext) {
    let all = [
        "tree-open",
        "tree-new-request",
        "tree-new-folder",
        "tree-rename",
        "tree-duplicate",
        "tree-move-to",
        "tree-delete",
    ];
    in_each_way(cx, |_, app, by| {
        let expected: [(&str, &[&str]); 3] = [
            (
                "Orders",
                &[
                    "tree-open",
                    "tree-new-request",
                    "tree-new-folder",
                    "tree-rename",
                    "tree-duplicate",
                    "tree-delete",
                ],
            ),
            (
                "Realtime",
                &[
                    "tree-open",
                    "tree-new-request",
                    "tree-new-folder",
                    "tree-rename",
                    "tree-move-to",
                    "tree-delete",
                ],
            ),
            (
                "List",
                &[
                    "tree-open",
                    "tree-rename",
                    "tree-duplicate",
                    "tree-move-to",
                    "tree-delete",
                ],
            ),
        ];
        for (name, offered) in expected {
            open_menu(app, name, by);
            for id in all {
                assert_eq!(app.has(id), offered.contains(&id), "{name} {id} {by:?}");
            }
            app.press("escape");
            assert!(!app.has("menu"), "{by:?}");
        }
    });
}

#[gpui_kit::test]
fn delete_asks_first_and_takes_out_only_what_was_deleted(cx: &mut TestAppContext) {
    in_each_way(cx, |shop, app, by| {
        for name in ["Events", "Create"] {
            let row = app.row(name);
            app.click_twice(("request", row));
        }

        pick(app, "Realtime", by, ("tree-delete", 5));
        assert!(app.says("Delete the folder \"Realtime\"?"), "{by:?}");
        assert!(app.says(
            "Its requests and drafts are deleted too. You can restore only what is committed to git."
        ));
        match by {
            By::Mouse | By::RightClick => app.click("leave-question"),
            By::Keys => app.press("enter"),
        }
        assert!(!app.has("confirm-delete"), "{by:?}");
        assert!(is_on_disk(shop, EVENTS), "{by:?}");

        pick(app, "Realtime", by, ("tree-delete", 5));
        confirm_delete(app, by);
        app.wait_until("the folder is gone", |app| !has_row(app, "Realtime"));
        assert!(!is_on_disk(shop, EVENTS), "{by:?}");
        assert!(is_on_disk(shop, CREATE), "{by:?}");
        let tabs = app.tabs();
        assert!(!tabs.iter().any(|tab| tab.contains("Events")), "{tabs:?}");
        assert!(tabs.iter().any(|tab| tab.contains("Create")), "{tabs:?}");
    });
}

#[gpui_kit::test]
fn a_new_request_and_a_new_folder_are_named_in_the_tree(cx: &mut TestAppContext) {
    in_each_way(cx, |shop, app, by| {
        pick(app, "Realtime", by, ("tree-new-request", 1));
        assert!(app.is_focused("tree-name"), "{by:?}");
        app.write("Ping");
        app.press("enter");
        app.wait_until("the request is there", |app| has_row(app, "Ping"));
        let (file, title) = title_in_the_row(shop, app, "Ping");
        assert!(file.starts_with("collections/orders/realtime/"), "{file}");
        assert_eq!(title, "Ping");
        assert!(app.tabs().iter().any(|tab| tab.contains("Ping")), "{by:?}");

        pick(app, "Orders", by, ("tree-new-folder", 2));
        app.write("Hooks");
        app.press("enter");
        app.wait_until("the folder is there", |app| has_row(app, "Hooks"));
        let (file, title) = title_in_the_row(shop, app, "Hooks");
        assert!(file.starts_with("collections/orders/"), "{file}");
        assert!(file.ends_with("/folder.yaml"), "{file}");
        assert_eq!(title, "Hooks");
        assert!(!app.has("tree-name"), "{by:?}");
    });
}

#[gpui_kit::test]
fn the_new_menu_makes_a_folder_in_the_collection(cx: &mut TestAppContext) {
    let shop = shop();
    let mut app = open_requests(&shop, cx);

    app.pick("new-item", 3);
    app.write("Hooks");
    app.press("enter");

    app.wait_until("the folder is there", |app| has_row(app, "Hooks"));
    let (file, _) = title_in_the_row(&shop, &mut app, "Hooks");
    assert!(file.starts_with("collections/orders/"), "{file}");
    assert!(file.ends_with("/folder.yaml"), "{file}");
}

#[gpui_kit::test]
fn a_name_that_cannot_be_used_is_said_and_escape_leaves(cx: &mut TestAppContext) {
    in_each_way(cx, |shop, app, by| {
        pick(app, "Orders", by, ("tree-new-request", 1));
        app.press("enter");
        assert!(app.says("Enter a name"), "{by:?}");
        app.write("list");
        app.press("enter");
        assert!(app.says("This name is in use"), "{by:?}");
        app.press("escape");
        assert!(!app.has("tree-name"), "{by:?}");
        assert!(!app.says("This name is in use"), "{by:?}");
        assert!(!is_on_disk(shop, "collections/orders/list-2.yaml"));
    });
}

#[gpui_kit::test]
fn rename_changes_the_name_where_the_row_is(cx: &mut TestAppContext) {
    in_each_way(cx, |shop, app, by| {
        pick(app, "List", by, ("tree-rename", 1));
        assert!(app.is_focused("tree-name"), "{by:?}");
        app.replace("All orders");
        app.press("enter");
        app.wait_until("the name is new", |app| has_row(app, "All orders"));
        assert_eq!(title_on_disk(shop, LIST), "All orders");

        pick(app, "Realtime", by, ("tree-rename", 3));
        app.replace("Live");
        app.press("enter");
        app.wait_until("the folder is renamed", |app| has_row(app, "Live"));
        assert_eq!(title_on_disk(shop, REALTIME), "Live");
    });
}

#[gpui_kit::test]
fn duplicate_offers_a_free_name_and_makes_the_copy(cx: &mut TestAppContext) {
    in_each_way(cx, |shop, app, by| {
        pick(app, "List", by, ("tree-duplicate", 2));
        assert!(app.is_focused("tree-name"), "{by:?}");
        app.press("enter");
        app.wait_until("the copy is there", |app| has_row(app, "List 2"));
        let (file, title) = title_in_the_row(shop, app, "List 2");
        assert_ne!(file, LIST);
        assert_eq!(title, "List 2");
        assert_eq!(title_on_disk(shop, LIST), "List");
    });
}

#[gpui_kit::test]
fn move_to_lists_the_places_of_the_collection_and_can_be_undone(cx: &mut TestAppContext) {
    in_each_way(cx, |shop, app, by| {
        let moved = "collections/orders/realtime/list.yaml";
        pick(app, "List", by, ("tree-move-to", 3));
        assert!(app.says("Move \"List\" to"), "{by:?}");
        assert!(
            app.label("destination-0").contains("Already here"),
            "{by:?}"
        );
        match by {
            By::Mouse | By::RightClick => app.click("destination-1"),
            By::Keys => app.press("enter"),
        }
        app.wait_until(&format!("the move is said {by:?}"), |app| {
            app.says("Moved \"List\" to \"Realtime\"")
        });
        assert!(is_on_disk(shop, moved), "{by:?}");
        assert!(!is_on_disk(shop, LIST), "{by:?}");

        match by {
            By::Mouse | By::RightClick => app.click("tree-undo"),
            By::Keys => {
                tab_to(app, || "tree-undo".into());
                app.press("enter");
            }
        }
        app.wait_until("the move is undone", |app| app.says("Moved back"));
        assert!(is_on_disk(shop, LIST), "{by:?}");
        assert!(!is_on_disk(shop, moved), "{by:?}");
        assert!(!app.has("tree-undo"), "{by:?}");
    });
}

const USERS: &str = "collections/users/collection.yaml";
const THEIR_LIST: &str = "collections/users/list.yaml";

fn open_in<'a>(shop: &Shop, language: &str, cx: &'a mut TestAppContext) -> Opened<'a> {
    let settings = Settings {
        language: LanguageCode::parse(language).expect("a language"),
        ..Settings::default()
    };
    let app = common::open(&shop.fakes, settings, cx);
    app.cx.executor().allow_parking();
    enter(shop, app)
}

fn titles_of_users(shop: &Shop, app: &mut Opened<'_>) -> Vec<String> {
    let shell = app.shell.clone();
    let files = shell.read_with(app.cx, |shell, cx| {
        let tree = &shell.request.read(cx).model.menu.tree;
        let files = tree.iter().map(|item| item.path.clone());
        files.collect::<Vec<DocPath>>()
    });
    let inside = files.iter().filter(|file| {
        file.kind() == DocKind::Request && file.as_str().starts_with("collections/users/")
    });
    let mut titles: Vec<String> = inside
        .map(|file| title_on_disk(shop, file.as_str()))
        .collect();
    titles.sort();
    titles
}

fn shop_where_users_have_a_list() -> Shop {
    Shop::with([
        (dev(), dev_document()),
        (
            path(ORDERS),
            Document::Collection(group("Orders", &["list.yaml"])),
        ),
        (path(LIST), document(request("List", "GET"))),
        (
            path(USERS),
            Document::Collection(group("Users", &["list.yaml"])),
        ),
        (path(THEIR_LIST), document(request("List", "PUT"))),
    ])
}

#[gpui_kit::test]
fn a_move_to_a_place_with_the_same_name_offers_the_next_free_name(cx: &mut TestAppContext) {
    let in_english = (
        "This name is in use",
        "Move as \"List 2\"",
        "Moved \"List 2\" to \"Users\"",
    );
    let in_thai = (
        "ชื่อนี้มีแล้ว",
        "ย้ายเป็น \"List 2\"",
        "ย้าย \"List 2\" ไป \"Users\" แล้ว",
    );
    for (language, (taken, offer, said)) in [("en", in_english), ("th", in_thai)] {
        for by in EACH_WAY {
            let shop = shop_where_users_have_a_list();
            let mut app = open_in(&shop, language, cx);
            app.click_row("Orders");
            pick(&mut app, "List", by, ("tree-move-to", 3));
            app.click("destination-1");
            app.wait_until("the refusal is shown", |app| app.says(taken));
            assert!(is_on_disk(&shop, LIST), "{by:?}");
            assert!(app.has("toast-offer"), "{by:?}: {:?}", app.labels());
            assert_eq!(app.label("toast-offer"), offer);
            match by {
                By::Mouse | By::RightClick => app.click("toast-offer"),
                By::Keys => {
                    tab_to(&mut app, || "toast-offer".into());
                    app.press("enter");
                }
            }
            app.wait_until("the move is said", |app| app.says(said));
            assert!(!app.has("toast"), "{by:?}");
            assert!(!is_on_disk(&shop, LIST), "{by:?}");
            app.click_row("Users");
            assert_eq!(titles_of_users(&shop, &mut app), ["List", "List 2"]);

            app.click("tree-undo");
            app.wait_until("it is back", |_| is_on_disk(&shop, LIST));
            app.wait_until("its name is back", |_| title_on_disk(&shop, LIST) == "List");
            assert_eq!(titles_of_users(&shop, &mut app), ["List"]);
            app.close();
        }
    }
}

#[gpui_kit::test]
fn an_offer_to_move_as_another_name_does_nothing_on_another_branch(cx: &mut TestAppContext) {
    let shop = shop_where_users_have_a_list();
    let mut app = open_requests(&shop, cx);
    app.click_row("Orders");
    pick(&mut app, "List", By::Mouse, ("tree-move-to", 3));
    app.click("destination-1");
    app.wait_until("the refusal is shown", |app| app.has("toast-offer"));

    shop.switch_git_to("work");
    app.settle();
    app.click("toast-offer");

    let refusal = Msg::ToastBranchMoved.in_language(Language::english());
    app.wait_until("the refusal is said", |app| app.says(&refusal));
    assert!(is_on_disk(&shop, LIST));
    assert_eq!(title_on_disk(&shop, LIST), "List");
    assert!(!is_on_disk(&shop, "collections/users/list-2.yaml"));
    app.close();
}

#[gpui_kit::test]
fn a_copy_into_a_closed_group_with_the_same_name_gets_the_next_free_name(cx: &mut TestAppContext) {
    for is_open in [false, true] {
        let shop = shop_where_users_have_a_list();
        let mut app = open_requests(&shop, cx);
        if is_open {
            app.click_arrow("Users");
        }
        app.click_row("Orders");
        let row = app.row("Orders") + 1;
        app.cx
            .update(|window, cx| window.right_click(("request", row), cx));
        app.settle();
        app.click("tree-duplicate-to");
        app.click("destination-1");
        app.wait_until("the copy is said", |app| {
            app.says("Copied \"List\" to \"Users\"")
        });
        if !is_open {
            app.click_arrow("Users");
        }
        assert!(is_on_disk(&shop, LIST));
        assert_eq!(title_on_disk(&shop, THEIR_LIST), "List");
        assert_eq!(titles_of_users(&shop, &mut app), ["List", "List 2"]);
        app.close();
    }
}

#[gpui_kit::test]
fn the_word_about_a_move_leaves_after_a_while(cx: &mut TestAppContext) {
    let shop = shop();
    let mut app = open_requests(&shop, cx);
    app.click_row("Orders");
    pick(&mut app, "List", By::Mouse, ("tree-move-to", 3));
    app.click("destination-1");
    app.wait_until("the move is said", |app| app.has("tree-undo"));

    app.cx.executor().advance_clock(Duration::from_secs(10));
    app.settle();

    assert!(!app.has("tree-undo"));
    assert!(!app.says("Moved \"List\" to \"Realtime\""));
}

#[gpui_kit::test]
fn a_collection_is_renamed_duplicated_and_deleted(cx: &mut TestAppContext) {
    in_each_way(cx, |shop, app, by| {
        pick(app, "Orders", by, ("tree-rename", 3));
        app.replace("Sales");
        app.press("enter");
        app.wait_until("the collection is renamed", |app| has_row(app, "Sales"));
        assert_eq!(title_on_disk(shop, ORDERS), "Sales", "{by:?}");

        pick(app, "Sales", by, ("tree-duplicate", 4));
        assert!(app.is_focused("tree-name"), "{by:?}");
        app.press("enter");
        app.wait_until("the copy is there", |app| has_row(app, "Sales 2"));
        let (copy, title) = title_in_the_row(shop, app, "Sales 2");
        assert_eq!(title, "Sales 2", "{by:?}");
        let folder = copy.strip_suffix("/collection.yaml").expect("a collection");
        assert!(is_on_disk(shop, &format!("{folder}/list.yaml")), "{by:?}");
        assert!(is_on_disk(shop, ORDERS), "{by:?}");

        pick(app, "Sales 2", by, ("tree-delete", 5));
        assert!(app.says("Delete the collection \"Sales 2\"?"), "{by:?}");
        confirm_delete(app, by);
        app.wait_until("the copy is gone", |app| !has_row(app, "Sales 2"));
        assert!(!is_on_disk(shop, &copy), "{by:?}");
        assert!(is_on_disk(shop, LIST), "{by:?}");
    });
}

#[gpui_kit::test]
fn a_folder_is_moved_into_another_folder_by_move_to(cx: &mut TestAppContext) {
    let shop = shop();
    let billing = "collections/orders/billing/folder.yaml";
    (shop.workspace.documents).edit_outside(path(billing), Document::Folder(group("Billing", &[])));
    let mut app = open_requests(&shop, cx);
    app.click_row("Orders");

    pick(&mut app, "Realtime", By::Mouse, ("tree-move-to", 4));
    assert!(app.label("destination-0").contains("Already here"));
    app.click("destination-1");

    app.wait_until("the move is said", |app| {
        app.says("Moved \"Realtime\" to \"Billing\"")
    });
    assert!(is_on_disk(
        &shop,
        "collections/orders/billing/realtime/events.yaml"
    ));
    assert!(!is_on_disk(&shop, EVENTS));

    app.click("tree-undo");
    app.wait_until("the move is undone", |app| app.says("Moved back"));
    assert!(is_on_disk(&shop, EVENTS));
    app.close();
}

#[gpui_kit::test]
fn a_row_reached_by_keyboard_shows_its_menu_button(cx: &mut TestAppContext) {
    let shop = shop();
    let mut app = open_requests(&shop, cx);
    app.click_row("Orders");
    let shown = |app: &mut Opened<'_>| {
        app.settle();
        let shell = app.shell.clone();
        shell.read_with(app.cx, |shell, cx| {
            shell.request.read(cx).row_with_the_keys()
        })
    };
    assert_eq!(shown(&mut app), None, "a click leaves it to the pointer");

    let list = app.row("List");
    tab_to(&mut app, || ("request", list).into());
    assert_eq!(shown(&mut app), Some(list));

    app.press("tab");
    assert_ne!(shown(&mut app), Some(list));
    app.close();
}

#[gpui_kit::test]
fn a_delete_that_fails_leaves_the_send_of_its_tab_running(cx: &mut TestAppContext) {
    let server = SlowServer::default();
    let mut shop = shop();
    shop.fakes.sender = server.sender();
    let mut app = open_requests(&shop, cx);
    app.click_row("Orders");
    let row = app.row("List");
    app.click_twice(("request", row));
    app.click("send");
    app.wait_until("the send is going", |app| app.label("send") == "Stop");
    (shop.workspace.documents).edit_outside(path(LIST), document(request("Changed", "GET")));

    pick(&mut app, "List", By::Mouse, ("tree-delete", 4));
    app.click("confirm-delete");
    app.wait_until("the delete is refused", |app| !app.has("confirm-delete"));

    assert!(is_on_disk(&shop, LIST));
    assert_eq!(app.label("send"), "Stop");
    app.click("send");
    app.close();
}

#[gpui_kit::test]
fn a_delete_leaves_the_tab_that_has_a_draft_with_its_text(cx: &mut TestAppContext) {
    const TYPED: &str = "http://shop.test/typed-and-not-saved";
    in_each_way(cx, |shop, app, by| {
        for name in ["Events", "List", "Create"] {
            let row = app.row(name);
            app.click_twice(("request", row));
            app.change_url(&format!("{TYPED}/{name}"));
        }
        let kept = format!("{TYPED}/Create");
        app.wait_until("the drafts are kept", |app| {
            app.settle();
            [EVENTS, LIST, CREATE]
                .iter()
                .all(|file| shop.has_draft("main", &path(file)))
        });
        let on_disk = shop.workspace.documents.load(&path(CREATE));

        for (name, place) in [("Realtime", 5), ("List", 5)] {
            pick(app, name, by, ("tree-delete", place));
            confirm_delete(app, by);
            app.wait_until("the item is gone", |app| !has_row(app, name));
        }

        let tabs = app.tabs();
        assert_eq!(tabs.len(), 1, "{by:?}: {tabs:?}");
        assert!(tabs[0].contains("Create"), "{by:?}: {tabs:?}");
        assert_eq!(app.shown_url(), kept, "{by:?}");
        assert!(app.page().item.draft.is_some(), "{by:?}");
        assert!(shop.has_draft("main", &path(CREATE)), "{by:?}");
        for gone in [EVENTS, LIST] {
            assert!(!shop.has_draft("main", &path(gone)), "{by:?}: {gone}");
        }
        let after = shop.workspace.documents.load(&path(CREATE));
        assert_eq!(after, on_disk, "{by:?}: the file is as it was");
    });
}

#[gpui_kit::test]
fn a_name_that_is_refused_stays_in_the_tree_with_its_text(cx: &mut TestAppContext) {
    let shop = shop();
    let mut app = open_requests(&shop, cx);
    app.click_row("Orders");
    let cases = [
        ("List", "tree-rename", "All orders"),
        ("Orders", "tree-new-request", "Ping"),
        ("Orders", "tree-new-folder", "Hooks"),
        ("Create", "tree-duplicate", "Create again"),
    ];
    for (row, item, name) in cases {
        pick(&mut app, row, By::Mouse, (item, 0));
        app.replace(name);
        shop.workspace.documents.fail_next(StoreError::DiskFull);
        app.press("enter");

        assert!(app.has("tree-name"), "{item}: {:?}", app.texts());
        assert!(app.is_focused("tree-name"), "{item}");
        assert!(!has_row(&mut app, name), "{item}");
        app.press("enter");
        app.wait_until("the name is used", |app| has_row(app, name));
        assert!(!app.has("tree-name"), "{item}");
    }
    app.close();
}

#[gpui_kit::test]
fn the_name_of_a_collection_that_is_refused_stays_with_its_text(cx: &mut TestAppContext) {
    let shop = shop();
    let mut app = open_requests(&shop, cx);

    app.pick("new-item", 1);
    app.write("Users");
    shop.workspace.documents.fail_next(StoreError::DiskFull);
    app.press("enter");

    assert!(app.has("collection-name"), "{:?}", app.texts());
    assert!(app.is_focused("collection-name"));
    app.press("enter");
    app.wait_until("the collection is there", |app| has_row(app, "Users"));
    assert!(!app.has("collection-name"));
    app.close();
}

#[gpui_kit::test]
fn open_in_the_menu_keeps_the_tab_of_a_folder_and_of_a_collection(cx: &mut TestAppContext) {
    in_each_way(cx, |_, app, by| {
        for name in ["Orders", "Realtime"] {
            pick(app, name, by, ("tree-open", 0));
        }
        app.click_row("List");
        let tabs = app.tabs();
        for name in ["Orders", "Realtime", "List"] {
            assert!(tabs.iter().any(|tab| tab.contains(name)), "{by:?} {tabs:?}");
        }
    });
}

#[gpui_kit::test]
fn enter_on_the_row_that_is_shown_keeps_the_tab_of_a_folder(cx: &mut TestAppContext) {
    let shop = shop();
    let mut app = open_requests(&shop, cx);
    app.click_row("Orders");
    app.click_row("Realtime");
    let row = app.row("Realtime");
    tab_to(&mut app, || ("request", row).into());

    app.press("enter");
    assert!(has_row(&mut app, "Events"), "the folder stays open");
    app.press("enter");
    assert!(!has_row(&mut app, "Events"), "a kept folder folds");
    app.click_row("List");

    let tabs = app.tabs();
    assert!(tabs.iter().any(|tab| tab.contains("Realtime")), "{tabs:?}");
    assert!(tabs.iter().any(|tab| tab.contains("List")), "{tabs:?}");
    app.close();
}
