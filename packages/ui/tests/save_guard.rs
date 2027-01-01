mod common;

use common::requests::{enter, in_orders, open_requests, request, shop, shop_with};
use common::shop::Shop;
use common::{Opened, open, root};
use gpui_kit::TestAppContext;
use pirap_application::ports::DocumentStore as _;

use pirap_domain::{Document, HeaderEntry, LanguageCode, Settings};
use pirap_ui::screens::request::model::RequestChange;
use pirap_ui::shared::Command;

const KEY: &str = "made-up-9f8e7d6c5b4a39281706";
const IN_A_SCRIPT: &str = "made-up-1a2b3c4d5e6f70819203";
const IN_DOCS: &str = "made-up-5c6d7e8f90a1b2c3d4e5";
const IN_A_NOTE: &str = "made-up-0f1e2d3c4b5a69788796";
const TITLE: &str = "Save a credential in a workspace file?";

fn reads(app: &mut Opened<'_>, part: &str) -> bool {
    app.texts().iter().any(|text| text.contains(part))
}

fn shows_no_credential(app: &mut Opened<'_>) -> bool {
    let secrets = [KEY, IN_A_SCRIPT, IN_DOCS, IN_A_NOTE];
    !secrets.iter().any(|secret| reads(app, secret))
}

fn open_create<'a>(shop: &Shop, cx: &'a mut TestAppContext) -> Opened<'a> {
    let mut app = open_requests(shop, cx);
    app.click_row("Orders");
    app.click_row("Create");
    app
}

fn type_a_key(app: &mut Opened<'_>) {
    let header = HeaderEntry::new("X-Api-Key", KEY);
    app.change(RequestChange::Headers(vec![header]));
}

fn type_what_cannot_be_moved(app: &mut Opened<'_>) {
    let mut header = HeaderEntry::new("X-Api-Key", KEY);
    header.description = format!("Old password = \"{IN_A_NOTE}\"");
    app.change(RequestChange::Headers(vec![header]));
    app.change(RequestChange::AfterResponse(format!(
        "const a = 1;\nconst password = \"{IN_A_SCRIPT}\";"
    )));
    app.change(RequestChange::Docs(format!(
        "# Create\n\npassword = \"{IN_DOCS}\""
    )));
}

fn saved_request(shop: &Shop) -> pirap_domain::request::Request {
    let stored = shop.workspace.documents.load(&in_orders("create"));
    match stored.map(|loaded| loaded.document) {
        Ok(Document::Request(request)) => *request,
        _ => request("none", "GET"),
    }
}

#[gpui_kit::test]
fn the_window_groups_what_pirap_can_move_and_what_it_cannot(cx: &mut TestAppContext) {
    let shop = shop();
    let mut app = open_create(&shop, cx);
    type_what_cannot_be_moved(&mut app);

    app.click("save-request");

    assert!(app.says(TITLE));
    assert!(app.says("Pirap can move these"));
    assert!(app.says("Pirap cannot move these"));
    assert!(reads(&mut app, "{{x_api_key}}"));
    assert!(reads(&mut app, "const password = \"••••••••\";"));
    assert!(app.says("Go to line 2"));
    assert!(app.says("Go to line 3"));
    assert!(app.says("Go to row 1"));
    assert!(app.says("Move 1, then fix 3 more"));
    assert!(shows_no_credential(&mut app));
}

#[gpui_kit::test]
fn moving_then_fixing_keeps_the_request_unsaved_and_visits_each_place(cx: &mut TestAppContext) {
    let shop = shop();
    let mut app = open_create(&shop, cx);
    type_what_cannot_be_moved(&mut app);
    app.click("request-section-6");
    app.click("docs-edit");
    app.press("cmd-s");
    assert!(app.says(TITLE));

    app.press("enter");

    assert!(!app.says(TITLE));
    assert!(saved_request(&shop).headers.is_empty());
    assert!(shop.has_draft("main", &in_orders("create")));
    assert_eq!(app.page().request.headers[0].value, "{{x_api_key}}");
    assert!(reads(&mut app, "Not saved yet."));
    assert!(reads(&mut app, "Moved 1 to secret variables of Orders."));
    assert!(reads(&mut app, "Place 1 of 3:"));
    app.write("now ");
    let note = app.page().request.headers[0].description.clone();
    assert!(note.contains("now "), "the description has the cursor");

    app.click("next-place");

    assert!(reads(&mut app, "Place 2 of 3:"));
    app.write("here ");
    let script = app.page().request.scripts.after_response.clone();
    assert!(
        script.contains("\nhere const password"),
        "line 2 has the cursor"
    );

    app.click("next-place");

    assert!(reads(&mut app, "Place 3 of 3:"));
    app.write("there ");
    let docs = app.page().request.docs.clone();
    assert!(docs.contains("\nthere password"), "line 3 has the cursor");

    app.click("next-place");

    assert!(reads(&mut app, "Place 1 of 3:"));
}

#[gpui_kit::test]
fn the_window_that_closes_a_tab_asks_the_same_and_goes_to_a_chosen_line(cx: &mut TestAppContext) {
    let shop = shop();
    let mut app = open_create(&shop, cx);
    app.change(RequestChange::AfterResponse(format!(
        "const password = \"{IN_A_SCRIPT}\";"
    )));
    app.press("cmd-w");
    app.click("save-and-close");

    assert!(app.says(TITLE));
    assert!(app.says("Fix it"));
    assert!(app.says("Pirap cannot move these"));
    assert!(!app.says("Pirap can move these"));

    app.click(("go-to", 0_usize));

    assert!(!app.says(TITLE));
    assert!(reads(&mut app, "Place 1 of 1:"));
    assert_eq!(app.tabs(), ["POST Create, draft*"]);
    app.write("x ");
    let script = app.page().request.scripts.after_response.clone();
    assert!(script.starts_with("x const password"));
}

#[gpui_kit::test]
fn a_row_that_is_no_credential_says_what_happens_and_is_remembered(cx: &mut TestAppContext) {
    let shop = shop();
    let mut app = open_create(&shop, cx);
    type_a_key(&mut app);
    app.click("save-request");
    assert!(!app.says("Pirap can move these"));

    app.click(("not-secret", 0_usize));

    assert!(app.says("Save as it is, and do not warn about this value again"));
    assert!(!reads(&mut app, "{{x_api_key}}"));
    assert!(!app.has("save-as-it-is"));
    app.click("move-and-save");
    assert!(reads(&mut app, "Remembered as not a credential."));
    assert_eq!(saved_request(&shop).headers[0].value, KEY);
}

#[gpui_kit::test]
fn a_first_save_offers_only_to_fix(cx: &mut TestAppContext) {
    let shop = shop_with([]);
    let mut app = open_requests(&shop, cx);
    app.press("cmd-t");
    type_what_cannot_be_moved(&mut app);
    app.click("save-request");
    app.write("Pay");

    app.click("save-here");

    assert!(app.says(TITLE));
    assert!(app.says("Fix 3 places"));
    app.click("move-and-save");
    assert!(reads(&mut app, "Place 1 of 3:"));
    assert!(!reads(&mut app, "secret variables of"));
    assert_eq!(app.page().request.headers[0].value, KEY);
}

#[gpui_kit::test]
fn the_window_and_the_bar_speak_thai(cx: &mut TestAppContext) {
    let shop = shop();
    let thai = Settings {
        language: LanguageCode::parse("th").expect("Thai is a language"),
        ..Settings::default()
    };
    let app = open(&shop.fakes, thai, cx);
    app.cx.executor().allow_parking();
    let mut app = enter(&shop, app);
    app.click_row("Orders");
    app.click_row("Create");
    type_what_cannot_be_moved(&mut app);

    app.click("save-request");

    assert!(app.says("พิราบย้ายให้ได้"));
    assert!(app.says("พิราบย้ายให้ไม่ได้"));
    assert!(app.says("ไปที่บรรทัด 2"));
    assert!(app.says("ย้าย 1 ค่า แล้วไปแก้อีก 3 จุด"));

    app.click("move-and-save");

    assert!(reads(&mut app, "ยังไม่ได้บันทึก"));
    assert!(reads(&mut app, "จุดที่ 1 จาก 3:"));
    assert!(app.says("จุดถัดไป"));
}

#[gpui_kit::test]
fn the_first_place_to_fix_is_shown_in_every_workspace(cx: &mut TestAppContext) {
    let (first, other) = (shop(), shop());
    let elsewhere = root("/work/other");
    let workspaces = &first.fakes.workspaces;
    workspaces.add(elsewhere.clone(), other.workspace.clone());
    let mut app = open_create(&first, cx);
    for is_the_second in [false, true] {
        if is_the_second {
            app.send(Command::OpenWorkspace(elsewhere.clone()));
            app.click_row("Orders");
            app.click_row("Create");
        }
        type_what_cannot_be_moved(&mut app);
        app.click("request-section-6");
        app.press("cmd-s");
        assert!(app.says(TITLE));
        app.press("enter");
        assert!(reads(&mut app, "Place 1 of 3:"));
        app.write("now ");
        let note = app.page().request.headers[0].description.clone();
        assert!(note.contains("now "), "the place has the cursor: {note}");
    }
}
