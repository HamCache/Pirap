use std::sync::Arc;

use gpui_kit::test::TestQueryExt as _;
use gpui_kit::{TestAppContext, px, size};
use pirap_application::ports::DocumentStore as _;
use pirap_application::testing::{FakeSender, answer_to};
use pirap_domain::request::Request;
use pirap_domain::{AuthData, DocPath, Document, HeaderEntry};

use crate::common::Opened;
use crate::common::requests::{document, in_orders, request};
use crate::common::shop::Shop;
use crate::{HEADERS, SETTINGS, open_list, shop, wait};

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

fn with_sets() -> Request {
    let off = HeaderEntry {
        enabled: false,
        ..HeaderEntry::new("X-Off", "no")
    };
    Request {
        headers: vec![HeaderEntry::new("X-Team", "orders"), off],
        ..request("List", "GET")
    }
}

fn set_names(shop: &Shop) -> Vec<String> {
    let document = shop.workspace.documents.load(&DocPath::workspace());
    let Document::Workspace(workspace) = document.expect("workspace.yaml").document else {
        panic!("workspace.yaml is not a workspace");
    };
    let sets = workspace.header_sets.into_iter();
    sets.map(|set| {
        let names: Vec<String> = set.headers.into_iter().map(|header| header.name).collect();
        format!("{}: {}", set.name, names.join(" "))
    })
    .collect()
}

fn sets_become(app: &mut Opened<'_>, shop: &Shop, expected: &[&str]) {
    app.wait_until("the sets on disk", |app| {
        app.settle();
        set_names(shop) == expected
    });
}

#[gpui_kit::test]
fn the_chosen_rows_are_saved_as_a_set_used_renamed_and_deleted_by_mouse(cx: &mut TestAppContext) {
    let shop = shop(with_sets());
    let mut app = open_list(&shop, cx);
    app.section(HEADERS);
    assert!(!app.has("manage-header-sets"));
    app.pick("header-sets", 0);
    app.replace("Team");
    app.click("save-header-set");
    sets_become(&mut app, &shop, &["Team: X-Team"]);
    app.wait_until("the toast", |app| {
        app.settle();
        app.says("Saved the set Team.")
    });
    assert!(!app.has("modal-panel"));

    app.pick("header-sets", 1);
    app.replace("Team");
    app.click("save-header-set");
    assert!(app.says("Another header set has this name"));
    app.replace("  ");
    app.click("save-header-set");
    assert!(app.says("Give the header set a name"));
    app.click("leave-question");

    app.pick("header-sets", 0);
    let headers = app.request().headers;
    let names: Vec<&str> = headers.iter().map(|header| header.name.as_str()).collect();
    assert_eq!(names, ["X-Team", "X-Off", "X-Team"]);

    app.click("manage-header-sets");
    app.click("rename-set-0");
    app.replace("Orders team");
    app.click("save-header-set");
    sets_become(&mut app, &shop, &["Orders team: X-Team"]);

    app.click("manage-header-sets");
    app.click("delete-set-0");
    app.click("keep-header-set");
    assert_eq!(set_names(&shop).len(), 1);
    app.click("manage-header-sets");
    app.click("delete-set-0");
    app.click("confirm-delete-header-set");
    sets_become(&mut app, &shop, &[]);
    assert!(!app.has("manage-header-sets"));
}

#[gpui_kit::test]
fn a_set_is_saved_renamed_and_deleted_by_keyboard(cx: &mut TestAppContext) {
    let shop = shop(with_sets());
    let mut app = open_list(&shop, cx);
    app.section(HEADERS);
    tab_to(&mut app, "header-sets");
    app.press("enter");
    app.press("down");
    app.press("enter");
    app.replace("Team");
    app.press("enter");
    sets_become(&mut app, &shop, &["Team: X-Team"]);

    tab_to(&mut app, "manage-header-sets");
    app.press("enter");
    app.press("enter");
    app.replace("Renamed");
    app.press("enter");
    sets_become(&mut app, &shop, &["Renamed: X-Team"]);

    tab_to(&mut app, "manage-header-sets");
    app.press("enter");
    app.press("down");
    app.press("enter");
    assert!(app.is_focused("keep-header-set"));
    app.press("enter");
    assert!(!app.has("modal-panel"));
    assert_eq!(set_names(&shop).len(), 1);
    tab_to(&mut app, "manage-header-sets");
    app.press("enter");
    app.press("end");
    app.press("enter");
    tab_to(&mut app, "confirm-delete-header-set");
    app.press("enter");
    sets_become(&mut app, &shop, &[]);
}

#[gpui_kit::test]
fn a_credential_in_the_chosen_rows_is_asked_about_before_it_is_saved(cx: &mut TestAppContext) {
    let credential = "Bearer made-up-8Jq2LxV0pRz7TnW4";
    let shop = shop(Request {
        headers: vec![HeaderEntry::new("Authorization", credential)],
        ..request("List", "GET")
    });
    let mut app = open_list(&shop, cx);
    app.section(HEADERS);
    app.pick("header-sets", 0);
    app.replace("Signed");
    app.click("save-header-set");
    app.wait_until("the question", |app| {
        app.settle();
        app.has("move-and-save")
    });
    assert!(
        shop.workspace
            .documents
            .load(&DocPath::workspace())
            .is_err()
    );
    shop.fakes.clock.advance_millis(300);
    app.click("move-and-save");
    sets_become(&mut app, &shop, &["Signed: Authorization"]);
    let saved = shop.workspace.documents.load(&DocPath::workspace());
    let saved = format!("{:?}", saved.expect("workspace.yaml").document);
    assert!(
        !saved.contains("made-up-8Jq2"),
        "the credential is in the file"
    );
    assert!(saved.contains("{{"), "{saved}");
}

#[gpui_kit::test]
fn a_header_typed_with_a_space_still_takes_the_place_of_the_login(cx: &mut TestAppContext) {
    let mut first = sends_a_token();
    first.headers = vec![HeaderEntry::new("Authorization ", "mine")];
    let shop = shop(first);
    let mut app = open_list(&shop, cx);
    app.section(HEADERS);
    app.click("show-added");
    assert!(!is_checked(&mut app, "send-Authorization"));
    assert!(!app.says("From the Auth tab"));
}

#[gpui_kit::test]
fn the_second_of_two_sets_of_one_name_is_the_one_renamed_and_deleted(cx: &mut TestAppContext) {
    let shop = shop(with_sets());
    let mut app = open_list(&shop, cx);
    app.section(HEADERS);
    app.pick("header-sets", 0);
    app.replace("Team");
    app.click("save-header-set");
    sets_become(&mut app, &shop, &["Team: X-Team"]);
    let workspace = shop.workspace.documents.load(&DocPath::workspace());
    let Document::Workspace(mut workspace) = workspace.expect("workspace.yaml").document else {
        panic!("workspace.yaml is not a workspace");
    };
    let mut second = workspace.header_sets[0].clone();
    second.headers = vec![HeaderEntry::new("X-Second", "2")];
    workspace.header_sets.push(second);
    shop.edit_outside(&DocPath::workspace(), Document::Workspace(workspace));
    app.settle();

    app.click("manage-header-sets");
    app.click("rename-set-1");
    app.replace("Other");
    app.click("save-header-set");
    sets_become(&mut app, &shop, &["Team: X-Team", "Other: X-Second"]);

    let workspace = shop.workspace.documents.load(&DocPath::workspace());
    let Document::Workspace(mut workspace) = workspace.expect("workspace.yaml").document else {
        panic!("workspace.yaml is not a workspace");
    };
    workspace.header_sets[1].name = "Team".to_owned();
    shop.edit_outside(&DocPath::workspace(), Document::Workspace(workspace));
    app.settle();
    app.click("manage-header-sets");
    app.click("delete-set-1");
    app.click("confirm-delete-header-set");
    sets_become(&mut app, &shop, &["Team: X-Team"]);
}

#[gpui_kit::test]
fn the_keyboard_reaching_a_low_header_or_param_scrolls_to_it(cx: &mut TestAppContext) {
    let many = |index| HeaderEntry::new(format!("X-{index}"), "v");
    let first = Request {
        headers: (1..=40).map(many).collect(),
        params: (1..=40).map(many).collect(),
        ..request("List", "GET")
    };
    let shop = shop(first);
    let mut app = open_list(&shop, cx);
    for (section, panel) in [(HEADERS, "headers"), (crate::PARAMS, "params")] {
        app.section(section);
        let label = "Value, row 30";
        let mut is_there = false;
        for _ in 0..400 {
            app.press("tab");
            let elements = app.cx.update(|window, _| window.elements());
            let is_the_row = elements
                .iter()
                .any(|one| one.label() == Some(label) && one.focused() == Some(true));
            if is_the_row {
                is_there = true;
                break;
            }
        }
        assert!(is_there, "{panel}: the keyboard never reaches {label}");
        let row = app.labelled(label).bounds();
        let height = app.cx.update(|window, _| window.viewport_size().height);
        assert!(row.bottom() <= height, "{panel}: {row:?} under {height:?}");
    }
}

#[gpui_kit::test]
fn the_keyboard_never_leads_out_of_sight_in_the_added_headers(cx: &mut TestAppContext) {
    let many = |index| HeaderEntry::new(format!("X-{index}"), "v");
    let shop = shop(Request {
        headers: (1..=8).map(many).collect(),
        ..request("List", "GET")
    });
    let mut app = open_list(&shop, cx);
    app.section(HEADERS);
    app.click("show-added");
    app.cx.simulate_resize(size(px(1280.), px(420.)));
    app.settle();
    assert!(!app.is_inside("headers", "send-Accept"));
    app.keyboard_shows("headers", "tab", &["send-Accept"]);
    app.keyboard_shows("headers", "shift-tab", &["show-added"]);
}

fn shop_that_answers(request: Request) -> Shop {
    let mut shop = shop(request);
    shop.fakes.sender = Arc::new(FakeSender::new(|order, _| {
        Ok(answer_to(order, 200, &[], b"{}".to_vec()))
    }));
    shop
}

fn headers_it_sends(app: &mut Opened<'_>, shop: &Shop) -> Vec<(String, String)> {
    app.click("send");
    wait(app, "the answer", |app| app.says("200 OK"));
    shop.fakes.sender.orders()[0].headers.clone()
}

fn off(name: &str, value: &str) -> HeaderEntry {
    HeaderEntry {
        enabled: false,
        ..HeaderEntry::new(name, value)
    }
}

fn header(name: &str, value: &str) -> (String, String) {
    (name.to_owned(), value.to_owned())
}

#[gpui_kit::test]
fn headers_typed_as_text_are_the_rows_and_are_sent_by_mouse(cx: &mut TestAppContext) {
    let about = HeaderEntry {
        description: "who asks".to_owned(),
        ..HeaderEntry::new("X-Team", "orders")
    };
    let shop = shop_that_answers(Request {
        headers: vec![about.clone(), off("X-Off", "no")],
        ..request("List", "GET")
    });
    let mut app = open_list(&shop, cx);
    app.section(HEADERS);
    app.click_label("Bulk edit");
    assert_eq!(
        app.shown_in("Headers as text"),
        "X-Team: orders\n//X-Off: no"
    );
    app.write_in("Headers as text", "X-Team: refunds\n//X-Off: no\nX-New: 1");
    let team = HeaderEntry {
        value: "refunds".to_owned(),
        ..about
    };
    assert_eq!(
        app.request().headers,
        [team, off("X-Off", "no"), HeaderEntry::new("X-New", "1")]
    );
    app.click_label("Back to the table");
    assert_eq!(app.shown_in("Value, row 1"), "refunds");
    assert_eq!(app.shown_in("Key, row 3"), "X-New");
    assert_eq!(
        headers_it_sends(&mut app, &shop),
        [header("X-Team", "refunds"), header("X-New", "1")]
    );
}

#[gpui_kit::test]
fn headers_typed_as_text_are_the_rows_and_are_sent_by_keyboard(cx: &mut TestAppContext) {
    let shop = shop_that_answers(request("List", "GET"));
    let mut app = open_list(&shop, cx);
    app.section(HEADERS);
    tab_to_label(&mut app, "Bulk edit");
    app.press("space");
    tab_to_label(&mut app, "Headers as text");
    app.replace("X-Team: orders\n//X-Off: no");
    assert_eq!(
        app.request().headers,
        [HeaderEntry::new("X-Team", "orders"), off("X-Off", "no")]
    );
    app.press("escape");
    tab_to_label(&mut app, "Back to the table");
    app.press("space");
    assert_eq!(app.shown_in("Key, row 1"), "X-Team");
    assert_eq!(app.shown_in("Key, row 2"), "X-Off");
    assert_eq!(
        headers_it_sends(&mut app, &shop),
        [header("X-Team", "orders")]
    );
}

fn tab_to_label(app: &mut Opened<'_>, label: &str) {
    for _ in 0..80 {
        if app.labelled(label).focused() == Some(true) {
            return;
        }
        app.press("tab");
    }
    panic!("tab does not reach {label}: {:?}", app.labels());
}
