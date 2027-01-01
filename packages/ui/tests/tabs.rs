mod common;

use common::requests::{enter, in_orders, open_requests, path, shop};
use common::{Opened, open_as_saved};
use gpui_kit::TestAppContext;
use pirap_application::ports::DocumentStore as _;
use pirap_domain::{Document, HeaderEntry};
use pirap_ui::screens::request::model::RequestChange;
use pirap_ui::shared::Menu;

fn double_click(app: &mut Opened<'_>, name: &str) {
    let row = app.row(name);
    app.click_twice(("request", row));
}

fn says_start(app: &mut Opened<'_>, start: &str) -> bool {
    app.texts().iter().any(|text| text.starts_with(start))
}

#[gpui_kit::test]
fn the_request_menu_is_the_first_screen_with_the_tree(cx: &mut TestAppContext) {
    let shop = shop();
    let mut app = open_requests(&shop, cx);
    assert!(app.says("No open tabs"));
    assert_eq!(app.label(("request", 0_usize)), "Orders");
    assert!(!app.has(("request", 1_usize)));
    app.click_row("Orders");
    let rows = [1_usize, 2, 3].map(|row| app.label(("request", row)));
    assert_eq!(rows, ["GET List", "POST Create", "DELETE Cancel"]);
    app.click_row("Orders");
    assert!(!app.has(("request", 1_usize)));
}

#[gpui_kit::test]
fn one_click_shows_a_preview_and_a_double_click_keeps_the_tab(cx: &mut TestAppContext) {
    let shop = shop();
    let mut app = open_requests(&shop, cx);
    app.click_row("Orders");
    app.click_row("List");
    assert_eq!(app.tabs(), ["GET List, preview*"]);
    app.click_row("Create");
    assert_eq!(app.tabs(), ["POST Create, preview*"]);
    double_click(&mut app, "Create");
    assert_eq!(app.tabs(), ["POST Create*"]);
    app.click_row("List");
    assert_eq!(app.tabs(), ["POST Create", "GET List, preview*"]);
}

#[gpui_kit::test]
fn the_keyboard_moves_between_tabs_and_closes_them(cx: &mut TestAppContext) {
    let shop = shop();
    let mut app = open_requests(&shop, cx);
    app.click_row("Orders");
    for name in ["List", "Create", "Cancel"] {
        double_click(&mut app, name);
    }
    let all = ["GET List", "POST Create", "DEL Cancel"];
    let with_active = |active: usize| -> Vec<String> {
        let mark = |(index, tab): (usize, &&str)| {
            let mark = if index == active { "*" } else { "" };
            format!("{tab}{mark}")
        };
        all.iter().enumerate().map(mark).collect()
    };
    assert_eq!(app.tabs(), with_active(2));
    app.press("ctrl-tab");
    assert_eq!(app.tabs(), with_active(0));
    app.press("ctrl-shift-tab");
    assert_eq!(app.tabs(), with_active(2));
    app.click(("tab", 0_usize));
    app.press("right");
    assert_eq!(app.tabs(), with_active(1));
    assert!(app.is_focused(("tab", 1_usize)));
    app.press("cmd-w");
    assert_eq!(app.tabs(), ["GET List", "DEL Cancel*"]);
    app.click(("tab", 0_usize));
    assert_eq!(app.tabs(), ["GET List*", "DEL Cancel"]);
    app.click(("close-tab", 0_usize));
    assert_eq!(app.tabs(), ["DEL Cancel*"]);
    app.press("cmd-w");
    assert!(app.says("No open tabs"));
    app.press("cmd-t");
    assert_eq!(app.tabs(), ["GET New request, draft*"]);
}

#[gpui_kit::test]
fn the_list_behind_the_arrow_goes_to_a_tab(cx: &mut TestAppContext) {
    let shop = shop();
    let mut app = open_requests(&shop, cx);
    app.click_row("Orders");
    double_click(&mut app, "List");
    double_click(&mut app, "Create");
    assert!(app.label("all-tabs").starts_with("2 open tabs"));
    app.pick("all-tabs", 0);
    assert_eq!(app.tabs(), ["GET List*", "POST Create"]);
}

#[gpui_kit::test]
fn a_tab_with_a_draft_asks_before_it_closes(cx: &mut TestAppContext) {
    let shop = shop();
    let mut app = open_requests(&shop, cx);
    app.click_row("Orders");
    app.click_row("Create");
    let create = in_orders("create");
    app.change_url("http://shop.test/new");
    assert_eq!(app.tabs(), ["POST Create, draft*"]);
    assert!(app.says("Draft, 1 edit"));

    app.press("cmd-w");
    assert!(app.says("Close \"Create\" without saving?"));
    assert!(app.is_focused("leave-question"));
    app.press("escape");
    assert!(app.has("leave-question"));
    app.click("leave-question");
    assert_eq!(app.tabs(), ["POST Create, draft*"]);

    app.press("cmd-w");
    app.click("keep-and-close");
    assert!(app.says("No open tabs"));
    assert_eq!(app.label(("draft", 0_usize)), "POST Create");
    assert!(shop.has_draft("main", &create));

    app.click(("draft", 0_usize));
    app.press("cmd-w");
    app.click("discard-and-close");
    assert!(app.says("No open tabs"));
    assert!(!app.has(("draft", 0_usize)));
    assert!(!shop.has_draft("main", &create));

    app.click_row("Create");
    app.change_url("http://shop.test/saved");
    app.press("cmd-w");
    app.click("save-and-close");
    assert!(app.says("No open tabs"));
    let stored = shop.workspace.documents.load(&create).unwrap().document;
    assert!(matches!(stored, Document::Request(kept) if kept.url == "http://shop.test/saved"));
}

#[gpui_kit::test]
fn tabs_and_drafts_are_back_after_a_kill_and_after_the_branch(cx: &mut TestAppContext) {
    let shop = shop();
    let mut app = open_requests(&shop, cx);
    app.click_row("Orders");
    double_click(&mut app, "List");
    app.click_row("Create");
    app.change_url("http://shop.test/new");
    app.press("cmd-t");
    let before = ["GET List", "POST Create, draft", "GET New request, draft*"];
    assert_eq!(app.tabs(), before);

    shop.switch_git_to("feature");
    app.settle();
    assert_eq!(app.tabs(), ["GET List*"]);
    assert!(!app.has(("draft", 0_usize)));
    shop.switch_git_to("main");
    app.settle();
    assert_eq!(app.tabs(), before);

    app.close();
    let mut again = enter(&shop, open_as_saved(&shop.fakes, cx));
    assert_eq!(again.tabs(), before);
    again.click(("tab", 1_usize));
    assert!(again.says("Draft, 1 edit"));
}

fn url_on_screen(app: &mut Opened<'_>) -> String {
    app.find("url").value().unwrap_or_default().to_owned()
}

#[gpui_kit::test]
fn the_text_of_a_draft_is_on_screen_as_soon_as_its_branch_is_back(cx: &mut TestAppContext) {
    let shop = shop();
    let mut app = open_requests(&shop, cx);
    app.click_row("Orders");
    app.click_row("Create");
    app.click("url");
    app.replace("http://shop.test/new");
    assert_eq!(url_on_screen(&mut app), "http://shop.test/new");

    shop.switch_git_to("feature");
    app.settle();
    app.click_row("Create");
    assert_eq!(url_on_screen(&mut app), "http://shop.test/Create");

    shop.switch_git_to("main");
    app.settle();
    assert_eq!(app.tabs(), ["POST Create, draft*"]);
    assert_eq!(url_on_screen(&mut app), "http://shop.test/new");
    assert!(app.says("Draft, 1 edit"));
}

#[gpui_kit::test]
fn the_tabs_belong_to_the_request_menu(cx: &mut TestAppContext) {
    let shop = shop();
    let mut app = open_requests(&shop, cx);
    app.press("cmd-t");
    assert!(app.has(("tab", 0_usize)));
    for menu in [Menu::Environment, Menu::History, Menu::Flows] {
        app.click(("menu", menu as usize));
        assert!(!app.has(("tab", 0_usize)));
    }
    app.click(("menu", Menu::Request as usize));
    assert_eq!(app.tabs(), ["GET New request, draft*"]);
}

#[gpui_kit::test]
fn a_new_request_goes_to_a_collection_with_its_name(cx: &mut TestAppContext) {
    let shop = shop();
    let mut app = open_requests(&shop, cx);
    app.press("cmd-t");
    app.change_url("http://shop.test/refund");
    assert!(app.says("Draft, not in a collection"));
    app.click("save-request");
    app.press("enter");
    assert!(app.says("Enter a name"));
    app.write("Refund");
    app.press("enter");
    assert_eq!(app.tabs(), ["GET Refund*"]);
    assert!(app.says("Saved."));
    assert_eq!(app.row("Refund"), 4);
    let kept = shop.workspace.documents.load(&in_orders("Refund"));
    assert!(kept.is_ok());
}

#[gpui_kit::test]
fn a_new_request_can_make_its_collection(cx: &mut TestAppContext) {
    let shop = common::requests::shop_with([]);
    let mut app = open_requests(&shop, cx);
    app.press("cmd-t");
    app.click("save-request");
    app.write("Pay");
    app.pick("save-where", 1);
    app.write("orders");
    app.click("save-here");
    assert!(app.says("This name is in use"));
    app.replace("Payments");
    app.click("save-here");
    assert_eq!(app.tabs(), ["GET Pay*"]);
    let made = path("collections/Payments/Pay.yaml");
    assert!(shop.workspace.documents.load(&made).is_ok());
}

#[gpui_kit::test]
fn a_new_collection_is_made_from_the_sidebar(cx: &mut TestAppContext) {
    let shop = shop();
    let mut app = open_requests(&shop, cx);
    app.pick("new-item", 1);
    app.write("Orders");
    app.press("enter");
    assert!(app.says("This name is in use"));
    app.replace("Payments");
    app.press("enter");
    assert_eq!(app.row("Payments"), 1);
    assert!(app.has("new-item"));
}

#[gpui_kit::test]
fn a_file_that_changed_elsewhere_leaves_the_choice_to_the_user(cx: &mut TestAppContext) {
    let shop = shop();
    let mut app = open_requests(&shop, cx);
    app.click_row("Orders");
    app.click_row("Create");
    let create = in_orders("create");
    app.change_url("http://shop.test/mine");
    let theirs = |url: &str| {
        let mut request = common::requests::request("Create", "PUT");
        url.clone_into(&mut request.url);
        shop.edit_outside(&create, common::requests::document(request));
    };
    theirs("http://shop.test/theirs");
    app.settle();
    let banner = "\"Create\" was changed outside Pirap";
    assert!(says_start(&mut app, banner));
    app.click("use-draft");
    assert!(!says_start(&mut app, banner));
    assert_eq!(app.shown_url(), "http://shop.test/mine");

    theirs("http://shop.test/theirs-again");
    app.settle();
    app.click("use-file");
    assert!(!says_start(&mut app, banner));
    assert_eq!(app.shown_url(), "http://shop.test/theirs-again");
    assert_eq!(app.tabs(), ["PUT Create*"]);
}

#[gpui_kit::test]
fn the_changes_of_a_draft_can_be_seen_and_undone(cx: &mut TestAppContext) {
    let shop = shop();
    let mut app = open_requests(&shop, cx);
    app.click_row("Orders");
    app.click_row("Create");
    app.change_url("http://shop.test/mine");
    app.click("view-changes");
    assert!(app.says("http://shop.test/Create"));
    assert!(app.says("http://shop.test/mine"));
    app.click("leave-question");
    app.click("restore-request");
    assert!(app.is_focused("leave-question"));
    app.click("confirm-discard");
    assert_eq!(app.shown_url(), "http://shop.test/Create");
    assert!(!says_start(&mut app, "Draft,"));
}

#[gpui_kit::test]
fn a_restored_request_is_not_said_to_be_saved(cx: &mut TestAppContext) {
    let shop = shop();
    let mut app = open_requests(&shop, cx);
    app.click_row("Orders");
    app.click_row("Create");
    app.change_url("http://shop.test/mine");
    app.click("save-request");
    assert!(says_start(&mut app, "Saved."));
    app.change_url("http://shop.test/later");
    assert!(!says_start(&mut app, "Saved."));
    app.click("restore-request");
    app.click("confirm-discard");
    assert_eq!(app.shown_url(), "http://shop.test/mine");
    assert!(!says_start(&mut app, "Saved."));
}

#[gpui_kit::test]
fn a_credential_moves_to_the_secrets_of_the_collection(cx: &mut TestAppContext) {
    let secret = "made-up-9f8e7d6c5b4a39281706";
    let shop = shop();
    let mut app = open_requests(&shop, cx);
    app.click_row("Orders");
    app.click_row("Create");
    let create = in_orders("create");
    let key = HeaderEntry::new("X-Api-Key", secret);
    app.change(RequestChange::Headers(vec![key]));
    app.click("save-request");
    assert!(app.says("Save a credential in a workspace file?"));
    assert!(!app.texts().iter().any(|text| text.contains(secret)));
    app.click("leave-guard");
    assert!(shop.has_draft("main", &create));
    app.click("save-request");
    shop.fakes.clock.advance_millis(300);
    app.click("move-and-save");
    assert!(says_start(&mut app, "Saved."));
    let stored = shop.workspace.documents.load(&create).unwrap().document;
    let Document::Request(stored) = stored else {
        panic!("a request is there");
    };
    assert_eq!(stored.headers[0].value, "{{x_api_key}}");
}

#[gpui_kit::test]
fn the_save_form_keeps_what_was_typed_when_collections_change_outside(cx: &mut TestAppContext) {
    let shop = shop();
    let mut app = open_requests(&shop, cx);
    app.press("cmd-t");
    app.click("save-request");
    app.write("Typed name");
    let other = pirap_domain::Group {
        name: "Other".to_owned(),
        ..Default::default()
    };
    shop.edit_outside(
        &path("collections/other/collection.yaml"),
        Document::Collection(other),
    );
    app.settle();
    app.click("save-here");
    assert_eq!(app.tabs(), ["GET Typed name*"]);
}

#[gpui_kit::test]
fn a_chosen_collection_that_is_gone_is_said_and_nothing_is_saved_until_another(
    cx: &mut TestAppContext,
) {
    let shop = shop();
    let other = pirap_domain::Group {
        name: "Other".to_owned(),
        ..Default::default()
    };
    let mut app = open_requests(&shop, cx);
    shop.edit_outside(
        &path("collections/other/collection.yaml"),
        Document::Collection(other),
    );
    app.settle();
    app.press("cmd-t");
    app.click("save-request");
    app.write("Typed name");
    for file in ["list", "create", "cancel", "collection"] {
        shop.delete_outside(&in_orders(file));
    }
    app.settle();
    assert!(app.says("That collection is gone. Choose another."));
    app.click("save-here");
    assert!(app.has("save-here"));
    app.pick("save-where", 0);
    assert!(!app.says("That collection is gone. Choose another."));
    app.click("save-here");
    assert_eq!(app.tabs(), ["GET Typed name*"]);
}

#[gpui_kit::test]
fn save_and_close_of_a_tab_behind_in_conflict_brings_it_forward_with_the_notice(
    cx: &mut TestAppContext,
) {
    let shop = shop();
    let mut app = open_requests(&shop, cx);
    app.click_row("Orders");
    for name in ["List", "Create"] {
        double_click(&mut app, name);
    }
    app.click(("tab", 0_usize));
    app.change_url("http://shop.test/mine");
    app.click(("tab", 1_usize));
    let mut other = common::requests::request("List", "GET");
    other.url = "http://shop.test/theirs".to_owned();
    shop.edit_outside(&in_orders("list"), common::requests::document(other));
    app.settle();
    app.send(pirap_ui::shared::Command::Request(
        pirap_ui::screens::request::model::RequestCommand::Close(in_orders("list")),
    ));
    app.click("save-and-close");
    assert_eq!(app.shown_url(), "http://shop.test/mine");
    assert!(app.has("use-file"));
}
