mod common;

use common::requests::{document, enter, in_orders, open_requests, path, request, shop, shop_with};
use common::shop::Shop;
use common::{Opened, open, root};
use gpui_kit::test::{TestInput, TestWindowExt as _};
use gpui_kit::{Bounds, ClipboardItem, ElementInputHandler, TestAppContext};
use pirap_application::ports::DocumentStore as _;
use pirap_application::session::{NewName, Place};
use pirap_domain::{
    DocPath, Document, Group, HeaderEntry, LanguageCode, Settings, VarName, Variable,
};
use pirap_ui::screens::request::model::{RequestChange, RequestCommand, SaveInto, TreeCommand};
use pirap_ui::shared::{Command, Menu};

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
    shop.fakes.clock.advance_millis(300);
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

const FIRST_VALUE: &str = "edit-value-0";
const CREATE_WAITS: &str = "Create is not saved yet. Open it to answer a question first.";

fn start(app: &mut Opened<'_>, command: RequestCommand) {
    let outbox = app.shell.read_with(app.cx, |shell, _| shell.outbox.clone());
    app.cx
        .update(|_, cx| outbox.send(Command::Request(command), cx));
}

fn type_before_the_answers(app: &mut Opened<'_>, text: &str) {
    app.cx.update(|window, cx| window.input(text, cx));
}

fn open_create_beside_a_draft<'a>(shop: &Shop, cx: &'a mut TestAppContext) -> Opened<'a> {
    let mut app = open_requests(shop, cx);
    app.click_row("Orders");
    for name in ["List", "Create"] {
        let row = app.row(name);
        app.click_twice(("request", row));
    }
    app.click(("tab", 0_usize));
    app.change_url("http://shop.test/mine");
    app.click(("tab", 1_usize));
    type_a_key(&mut app);
    app
}

#[gpui_kit::test]
fn the_question_of_a_save_waits_for_the_one_on_the_screen(cx: &mut TestAppContext) {
    let shop = shop();
    let mut app = open_create_beside_a_draft(&shop, cx);
    start(&mut app, RequestCommand::Save(in_orders("create")));
    start(&mut app, RequestCommand::Close(in_orders("list")));
    app.settle();
    assert!(app.has("discard-and-close"), "{:?}", app.texts());
    assert!(!app.says(TITLE));
    assert_eq!(app.label("toast"), CREATE_WAITS);

    app.click("discard-and-close");

    assert!(app.says(TITLE), "{:?}", app.texts());
    assert!(!app.has("toast"));
    app.click("save-as-it-is");
    assert!(app.says(TITLE), "the second click of a double click");
    shop.fakes.clock.advance_millis(300);
    app.click("save-as-it-is");
    assert!(!app.says(TITLE));
    assert_eq!(saved_request(&shop).headers[0].value, KEY);
}

#[gpui_kit::test]
fn the_question_of_a_save_keeps_the_form_that_is_being_filled(cx: &mut TestAppContext) {
    let shop = shop();
    let mut app = open_create(&shop, cx);
    type_a_key(&mut app);
    app.press("cmd-t");
    app.change_url("http://shop.test/refund");
    let fresh = app.page().item.path;
    start(&mut app, RequestCommand::Save(in_orders("create")));
    start(&mut app, RequestCommand::Save(fresh));
    app.settle();
    app.write("Refund");
    app.press("enter");
    assert!(app.says(TITLE), "{:?}", app.texts());
    assert!(app.tabs().iter().any(|tab| tab.starts_with("GET Refund")));
}

#[gpui_kit::test]
fn the_question_of_a_save_waits_while_the_user_types(cx: &mut TestAppContext) {
    let shop = shop();
    let mut app = open_create(&shop, cx);
    type_a_key(&mut app);
    app.click("url");
    start(&mut app, RequestCommand::Save(in_orders("create")));
    type_before_the_answers(&mut app, "x");
    app.settle();
    assert!(!app.says(TITLE), "{:?}", app.texts());
    assert!(app.is_focused("url"));
    assert_eq!(app.label("toast"), CREATE_WAITS);
    app.write("y");
    assert!(app.shown_url().contains("xy"), "{}", app.shown_url());
    assert!(!app.says(TITLE));

    app.click(("tab", 0_usize));

    assert!(app.says(TITLE), "{:?}", app.texts());
    assert!(!app.has("toast"));
}

fn type_a_value_while_create_is_saved(app: &mut Opened<'_>, text: &str) {
    start(app, RequestCommand::Save(in_orders("create")));
    app.cx.update(|window, cx| {
        window.render_frame(cx);
        window.click(("variable-value", 0_usize), cx);
    });
    app.cx.update(|window, cx| window.render_frame(cx));
    type_before_the_answers(app, text);
    app.settle();
    assert!(!app.says(TITLE), "{:?}", app.texts());
    assert!(app.has(FIRST_VALUE));
    assert_eq!(app.label("toast"), CREATE_WAITS);
}

fn show_the_variables_of_orders(app: &mut Opened<'_>) {
    app.click_row("Orders");
    let mut tabs = (0..9).map(|place| format!("group-section-{place}"));
    let vars = tabs.find(|tab| app.has(tab.clone()) && app.label(tab.clone()).starts_with("Vars"));
    app.click(vars.expect("the page has the tab Vars"));
}

#[gpui_kit::test]
fn the_question_of_a_save_waits_while_the_user_types_a_variable(cx: &mut TestAppContext) {
    let (shop, _) = with_another_collection();
    let mut app = open_create(&shop, cx);
    type_a_key(&mut app);
    show_the_variables_of_orders(&mut app);
    type_a_value_while_create_is_saved(&mut app, "4");
    app.write("5");
    app.press("enter");
    assert!(app.says("452"), "{:?}", app.texts());

    app.click(("tab", 0_usize));

    assert!(app.says(TITLE), "{:?}", app.texts());
}

#[gpui_kit::test]
fn the_question_of_a_save_waits_while_the_user_types_in_an_environment(cx: &mut TestAppContext) {
    let shop = shop();
    let mut app = open_create(&shop, cx);
    type_a_key(&mut app);
    app.click(("menu", Menu::Environment as usize));
    type_a_value_while_create_is_saved(&mut app, "/v2");
    app.write("/all");
    app.press("enter");
    assert!(
        app.says("/v2/allhttp://localhost:3000"),
        "{:?}",
        app.texts()
    );
}

#[gpui_kit::test]
fn the_question_of_a_save_waits_while_the_user_pastes(cx: &mut TestAppContext) {
    let shop = shop();
    let mut app = open_create(&shop, cx);
    type_a_key(&mut app);
    app.click(("menu", Menu::Environment as usize));
    app.click(("variable-value", 0_usize));
    let copied = ClipboardItem::new_string("/pasted".to_owned());
    app.cx.write_to_clipboard(copied);
    start(&mut app, RequestCommand::Save(in_orders("create")));
    app.cx.update(|window, cx| window.press("cmd-v", cx));
    app.settle();
    assert!(!app.says(TITLE), "{:?}", app.texts());
    assert!(app.has(FIRST_VALUE));
}

#[gpui_kit::test]
fn the_question_of_a_save_waits_while_an_input_method_composes(cx: &mut TestAppContext) {
    let shop = shop();
    let mut app = open_create(&shop, cx);
    type_a_key(&mut app);
    app.press("cmd-k");
    let search = app.shell.read_with(app.cx, |shell, _| shell.search.clone());
    let field = search.read_with(app.cx, |search, _| search.field().clone());
    start(&mut app, RequestCommand::Save(in_orders("create")));
    app.cx.update(|window, cx| {
        let handler = ElementInputHandler::new(Bounds::default(), field.clone());
        TestInput::new(handler, window).compose_text(None, "ni", Some(2..2), cx);
    });
    app.settle();
    assert!(!app.says(TITLE), "{:?}", app.texts());
    assert!(field.read_with(app.cx, |field, _| field.is_composing()));
    assert_eq!(app.label("toast"), CREATE_WAITS);
}

#[gpui_kit::test]
fn the_question_of_a_save_comes_at_once_to_a_field_nobody_types_in(cx: &mut TestAppContext) {
    let shop = shop();
    let mut app = open_create(&shop, cx);
    type_a_key(&mut app);
    app.click(("menu", Menu::Environment as usize));
    app.click(("variable-value", 0_usize));
    app.write("/v2");
    app.send(Command::Request(RequestCommand::Save(in_orders("create"))));
    assert!(app.says(TITLE), "{:?}", app.texts());
}

#[gpui_kit::test]
fn a_yes_to_move_and_save_counts_only_once_the_question_can_be_read(cx: &mut TestAppContext) {
    let shop = shop();
    let mut app = open_create(&shop, cx);
    type_a_key(&mut app);
    app.click("save-request");
    app.click("move-and-save");
    assert!(app.says(TITLE), "{:?}", app.texts());
    assert!(saved_request(&shop).headers.is_empty());

    shop.fakes.clock.advance_millis(300);
    app.click("move-and-save");

    assert!(!app.says(TITLE), "{:?}", app.texts());
    assert_eq!(saved_request(&shop).headers[0].value, "{{x_api_key}}");
}

fn let_the_question_wait(app: &mut Opened<'_>, command: RequestCommand) {
    app.click("url");
    start(app, command);
    type_before_the_answers(app, "x");
    app.settle();
    assert!(!app.says(TITLE), "{:?}", app.texts());
    assert!(app.has("toast"));
}

fn has_no_question_and_no_draft(shop: &Shop, app: &mut Opened<'_>) {
    app.settle();
    assert!(!app.says(TITLE), "{:?}", app.texts());
    assert!(!app.has("toast"), "{:?}", app.label("toast"));
    assert!(!shop.has_draft("main", &in_orders("create")));
}

fn open_create_while_its_question_waits<'a>(shop: &Shop, cx: &'a mut TestAppContext) -> Opened<'a> {
    let mut app = open_create(shop, cx);
    type_a_key(&mut app);
    let_the_question_wait(&mut app, RequestCommand::Save(in_orders("create")));
    app
}

#[gpui_kit::test]
fn what_waits_is_forgotten_when_the_draft_is_discarded(cx: &mut TestAppContext) {
    let shop = shop();
    let mut app = open_create_while_its_question_waits(&shop, cx);
    app.click("restore-request");
    app.click("confirm-discard");
    has_no_question_and_no_draft(&shop, &mut app);
}

#[gpui_kit::test]
fn what_waits_is_forgotten_when_the_tab_closes_without_its_draft(cx: &mut TestAppContext) {
    let shop = shop();
    let mut app = open_create_while_its_question_waits(&shop, cx);
    app.press("cmd-w");
    app.click("discard-and-close");
    has_no_question_and_no_draft(&shop, &mut app);
}

#[gpui_kit::test]
fn what_waits_is_forgotten_when_the_file_is_used(cx: &mut TestAppContext) {
    let shop = shop();
    let mut app = open_create_while_its_question_waits(&shop, cx);
    let mut outside = request("Create", "POST");
    outside.url = "http://shop.test/outside".to_owned();
    shop.edit_outside(&in_orders("create"), document(outside));
    app.settle();
    app.click("use-file");
    has_no_question_and_no_draft(&shop, &mut app);
}

#[gpui_kit::test]
fn a_question_that_is_open_ends_when_its_draft_is_gone(cx: &mut TestAppContext) {
    let shop = shop();
    let mut app = open_create(&shop, cx);
    type_a_key(&mut app);
    start(&mut app, RequestCommand::Discard(in_orders("create")));
    start(&mut app, RequestCommand::Save(in_orders("create")));
    has_no_question_and_no_draft(&shop, &mut app);

    type_a_key(&mut app);
    app.click("save-request");
    assert!(app.says(TITLE), "{:?}", app.texts());
    app.send(Command::Request(RequestCommand::Discard(in_orders(
        "create",
    ))));
    has_no_question_and_no_draft(&shop, &mut app);
}

fn open_new_while_its_save_into_orders_waits<'a>(
    shop: &Shop,
    cx: &'a mut TestAppContext,
) -> Opened<'a> {
    let mut app = open_requests(shop, cx);
    app.press("cmd-t");
    type_a_key(&mut app);
    let into_orders = RequestCommand::SaveTo {
        path: app.page().item.path,
        into: SaveInto::Group(path("collections/orders/collection.yaml")),
        name: NewName::parse("Foo").expect("a name"),
    };
    let_the_question_wait(&mut app, into_orders);
    app
}

fn save_as_bar_in_users(app: &mut Opened<'_>) {
    app.write("Bar");
    app.pick("save-where", 1);
    app.click("save-here");
    assert!(app.says(TITLE), "{:?}", app.texts());
}

#[gpui_kit::test]
fn the_question_belongs_to_the_last_place_the_user_saved_to(cx: &mut TestAppContext) {
    let (shop, _) = with_another_collection();
    let mut app = open_new_while_its_save_into_orders_waits(&shop, cx);
    app.click("save-request");
    save_as_bar_in_users(&mut app);

    shop.fakes.clock.advance_millis(300);
    app.click("move-and-save");

    let documents = &shop.workspace.documents;
    assert!(documents.load(&in_orders("Foo")).is_err());
    assert!(documents.load(&path("collections/users/Bar.yaml")).is_ok());
}

#[gpui_kit::test]
fn the_question_of_an_older_place_does_not_follow_the_last_one(cx: &mut TestAppContext) {
    let (shop, _) = with_another_collection();
    let mut app = open_new_while_its_save_into_orders_waits(&shop, cx);
    app.press("cmd-s");
    save_as_bar_in_users(&mut app);
    app.click("leave-guard");
    app.click(("tab", 0_usize));
    assert!(!app.says(TITLE), "{:?}", app.texts());
}

#[gpui_kit::test]
fn a_new_save_asks_at_once_what_waited(cx: &mut TestAppContext) {
    let shop = shop();
    let mut app = open_create(&shop, cx);
    type_a_key(&mut app);
    app.click("url");
    start(&mut app, RequestCommand::Save(in_orders("create")));
    type_before_the_answers(&mut app, "x");
    app.settle();
    assert!(!app.says(TITLE));
    app.press("cmd-s");
    assert!(app.says(TITLE), "{:?}", app.texts());
    app.click("leave-guard");
    assert!(!app.says(TITLE), "{:?}", app.texts());
}

#[gpui_kit::test]
fn the_changes_of_a_draft_do_not_take_the_place_of_a_question(cx: &mut TestAppContext) {
    let shop = shop();
    let mut app = open_create_beside_a_draft(&shop, cx);
    start(&mut app, RequestCommand::ShowChanges(in_orders("create")));
    start(&mut app, RequestCommand::Close(in_orders("list")));
    app.settle();
    assert!(app.has("discard-and-close"), "{:?}", app.texts());
}

fn with_another_collection() -> (Shop, DocPath) {
    let mut list = request("List", "GET");
    list.url = "http://shop.test/{{page}}".to_owned();
    let create = request("Create", "POST");
    let shop = shop_with([(in_orders("list"), list), (in_orders("create"), create)]);
    let page = VarName::parse("page").expect("a name");
    let orders = Group {
        name: "Orders".to_owned(),
        variables: vec![Variable::plain(page, "2")],
        ..Group::default()
    };
    let users = Group {
        name: "Users".to_owned(),
        ..Group::default()
    };
    let into = path("collections/users/collection.yaml");
    let documents = &shop.workspace.documents;
    documents.edit_outside(
        path("collections/orders/collection.yaml"),
        Document::Collection(orders),
    );
    documents.edit_outside(into.clone(), Document::Collection(users));
    (shop, into)
}

#[gpui_kit::test]
fn the_question_of_a_move_does_not_take_the_place_of_another(cx: &mut TestAppContext) {
    let (shop, users) = with_another_collection();
    let mut app = open_create(&shop, cx);
    app.change_url("http://shop.test/mine");
    let item = in_orders("list");
    let place = Place::at_the_end_of(&users);
    let moves = || {
        RequestCommand::Tree(TreeCommand::Move {
            item: item.clone(),
            place: place.clone(),
        })
    };
    start(&mut app, moves());
    start(&mut app, RequestCommand::Close(in_orders("create")));
    app.settle();
    assert!(app.has("discard-and-close"), "{:?}", app.texts());
    let told = "List waits for an answer. Move or copy it again to see the question.";
    assert_eq!(app.label("toast"), told);
    app.click("leave-question");
    assert!(!app.has("confirm-across"));
    start(&mut app, moves());
    app.settle();
    assert!(app.has("confirm-across"), "{:?}", app.texts());
}

#[gpui_kit::test]
fn a_question_does_not_outlive_its_request(cx: &mut TestAppContext) {
    let shop = shop();
    let mut app = open_requests(&shop, cx);
    app.press("cmd-t");
    app.change_url("http://shop.test/refund");
    let fresh = app.page().item.path;
    app.press("cmd-s");
    app.write("Refund");
    app.cx.update(|window, cx| window.press("enter", cx));
    start(&mut app, RequestCommand::Close(fresh));
    app.settle();
    assert!(!app.has("discard-and-close"), "{:?}", app.texts());
    app.press("cmd-t");
    app.change_url("http://shop.test/other");
    assert!(!app.has("discard-and-close"), "{:?}", app.texts());
}
