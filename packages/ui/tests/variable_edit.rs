mod common;

use std::time::{Duration, Instant};

use gpui_kit::test::{TestEventExt as _, TestQueryExt as _, TestWindowExt as _};
use gpui_kit::{ElementId, MouseButton, TestAppContext, point, px};
use pirap_application::ports::{DocumentStore as _, StoreError};
use pirap_domain::request::{
    Body, FormRow, FormValue, GraphQl, ProxyChoice, ProxyServer, RawLanguage, Request,
};
use pirap_domain::{
    AuthData, DocPath, Document, Environment, Globals, Group, HeaderEntry, Variable,
};
use pirap_ui::dev::states::variable;
use pirap_ui::screens::request::model::RequestCommand;
use pirap_ui::shared::{Command, Menu};

use common::Opened;
use common::requests::{in_orders, open_requests, path, request, shop_with};
use common::server::SlowServer;
use common::shop::{Shop, dev, staging, values};

const VARIABLE: &str = "{{base_url}}";
const OPENS: Duration = Duration::from_millis(260);

const PLACES: [(Option<&str>, &str); 5] = [
    (None, "url"),
    (Some("request-section-0"), "value-0"),
    (Some("request-section-2"), "value-0"),
    (Some("request-section-1"), "auth-username"),
    (Some("request-section-5"), "config-proxy-url"),
];

fn row() -> HeaderEntry {
    HeaderEntry::new("X-Base", VARIABLE)
}

fn shop() -> Shop {
    let basic = [("type", "basic"), ("username", VARIABLE)];
    let basic = basic.map(|(name, value)| (name.to_owned(), value.into()));
    let mut list = Request {
        url: VARIABLE.to_owned(),
        headers: vec![row()],
        auth: Some(AuthData(basic.into_iter().collect())),
        ..request("List", "GET")
    };
    list.params = vec![row()];
    list.settings.proxy = ProxyChoice::Custom(ProxyServer {
        url: VARIABLE.to_owned(),
        ..ProxyServer::default()
    });
    shop_with([(in_orders("list"), list)])
}

fn at<'a>(shop: &Shop, section: Option<&'static str>, cx: &'a mut TestAppContext) -> Opened<'a> {
    let mut app = open_requests(shop, cx);
    app.send(Command::UseEnvironment(Some(dev())));
    app.click_row("Orders");
    app.click_row("List");
    if let Some(section) = section {
        app.click(section);
    }
    app
}

fn assert_the_card_shows_the_value(app: &mut Opened<'_>, field: &str) {
    assert!(app.has("variable-card"), "{field}");
    assert_eq!(
        app.find("variable-card-environment").value(),
        Some("http://localhost:3000"),
        "{field}"
    );
}

#[gpui_kit::test]
fn the_keyboard_opens_the_card_from_every_kind_of_field(cx: &mut TestAppContext) {
    let shop = shop();
    let mut app = at(&shop, None, cx);
    for (section, field) in PLACES {
        if let Some(section) = section {
            app.click(section);
        }
        app.click(field);
        app.press("cmd-left");
        app.press("alt-enter");
        assert_the_card_shows_the_value(&mut app, field);
        app.press("escape");
        assert!(!app.has("variable-card"), "{field}");
    }
}

#[gpui_kit::test]
fn the_mouse_opens_the_card_from_every_kind_of_field(cx: &mut TestAppContext) {
    let shop = shop();
    let mut app = at(&shop, None, cx);
    for (section, field) in PLACES {
        if let Some(section) = section {
            app.click(section);
        }
        let bounds = app.find(field).bounds();
        let over = point(
            bounds.left() + px(30.),
            bounds.top() + bounds.size.height / 2.,
        );
        app.cx
            .update(|window, cx| window.pointer_move(over, None::<MouseButton>, cx));
        app.settle();
        app.cx.executor().advance_clock(OPENS);
        app.settle();
        assert_the_card_shows_the_value(&mut app, field);
        app.press("escape");
        assert!(!app.has("variable-card"), "{field}");
    }
}

const ENVIRONMENT: &str = "variable-card-environment";
const ELSEWHERE: &str = "variable-card-elsewhere";
const EYE: (&str, usize) = ("variable-card-eye", 1);
const COPY: (&str, usize) = ("variable-card-copy", 1);
const OLD: &str = "http://localhost:3000";
const NEW: &str = "http://new.test";
const FULL_DISK: &str =
    "Could not save. The disk is full. Nothing was saved. Your text is still here";
const STORED: &str = "demo-token-not-real";

fn one_url(url: &str) -> Shop {
    let list = Request {
        url: url.to_owned(),
        ..request("List", "GET")
    };
    shop_with([
        (in_orders("list"), list),
        (in_orders("create"), request("Create", "POST")),
    ])
}

fn secret_url() -> Shop {
    one_url("{{api_token}}")
}

fn point_at_the_url(app: &mut Opened<'_>) {
    let bounds = app.find("url").bounds();
    let over = point(
        bounds.left() + px(30.),
        bounds.top() + bounds.size.height / 2.,
    );
    app.cx
        .update(|window, cx| window.pointer_move(over, None::<MouseButton>, cx));
    app.settle();
    app.cx.executor().advance_clock(OPENS);
    app.settle();
}

fn open_with_the_mouse<'a>(shop: &Shop, cx: &'a mut TestAppContext) -> Opened<'a> {
    let mut app = at(shop, None, cx);
    point_at_the_url(&mut app);
    assert!(app.has("variable-card"));
    app
}

fn open_with_the_keyboard<'a>(shop: &Shop, cx: &'a mut TestAppContext) -> Opened<'a> {
    let mut app = at(shop, None, cx);
    enter_the_card(&mut app);
    app
}

fn enter_the_card(app: &mut Opened<'_>) {
    app.click("url");
    app.press("cmd-left");
    app.press("alt-enter");
    assert!(app.has("variable-card"));
}

fn tab_to(app: &mut Opened<'_>, id: impl Into<ElementId>) {
    let id = id.into();
    for _ in 0..20 {
        if app.has(id.clone()) && app.is_focused(id.clone()) {
            return;
        }
        app.press("tab");
    }
    panic!("the keyboard does not reach {id:?}: {:?}", app.labels());
}

fn press_the_button(app: &mut Opened<'_>, id: impl Into<ElementId>) {
    tab_to(app, id);
    app.press("enter");
}

fn value_on_disk(shop: &Shop, name: &str) -> Option<String> {
    let mut values = shop.on_disk(&dev()).into_iter();
    values.find(|(one, _)| one == name).map(|(_, value)| value)
}

fn secret(shop: &Shop, name: &str) -> Option<String> {
    let value = shop.secret_on_disk(&dev(), name);
    value.map(|value| value.expose().to_owned())
}

fn type_over(app: &mut Opened<'_>, value: &str) {
    app.click(ENVIRONMENT);
    app.replace(value);
}

fn shows_anywhere(app: &mut Opened<'_>, words: &str) -> bool {
    let is_said = app.texts().iter().any(|text| text.contains(words));
    app.cx.update(|window, _| {
        let has = |text: Option<&str>| text.is_some_and(|text| text.contains(words));
        let elements = window.elements();
        is_said || (elements.iter()).any(|one| has(one.label()) || has(one.value()))
    })
}

#[gpui_kit::test]
fn the_save_button_writes_the_typed_value(cx: &mut TestAppContext) {
    let shop = one_url(VARIABLE);
    let mut app = open_with_the_mouse(&shop, cx);
    type_over(&mut app, NEW);
    app.click("variable-card-save");
    assert_eq!(value_on_disk(&shop, "base_url").as_deref(), Some(NEW));
    assert!(app.has("variable-card-undo"));
    assert_eq!(app.find(ENVIRONMENT).value(), Some(NEW));
}

#[gpui_kit::test]
fn return_writes_the_typed_value(cx: &mut TestAppContext) {
    let shop = one_url(VARIABLE);
    let mut app = open_with_the_keyboard(&shop, cx);
    app.replace(NEW);
    app.press("enter");
    assert_eq!(value_on_disk(&shop, "base_url").as_deref(), Some(NEW));
    assert!(app.has("variable-card-undo"));
}

#[gpui_kit::test]
fn a_second_save_in_the_same_card_is_written_too(cx: &mut TestAppContext) {
    let shop = one_url(VARIABLE);
    let mut app = open_with_the_keyboard(&shop, cx);
    for value in [NEW, "http://newer.test"] {
        app.replace(value);
        app.press("enter");
        assert_eq!(value_on_disk(&shop, "base_url").as_deref(), Some(value));
    }
}

#[gpui_kit::test]
fn a_secret_changed_elsewhere_is_not_written_over_at_once(cx: &mut TestAppContext) {
    let shop = secret_url();
    let mut app = open_with_the_keyboard(&shop, cx);
    shop.put_secret(&dev(), "api_token", "made-up-elsewhere");
    shop.reads_again(&dev());
    app.settle();
    app.write("made-up-typed");
    app.press("enter");
    assert_eq!(
        secret(&shop, "api_token").as_deref(),
        Some("made-up-elsewhere")
    );
    assert!(app.has("variable-card-alarm"));
    app.press("enter");
    assert_eq!(secret(&shop, "api_token").as_deref(), Some("made-up-typed"));
}

#[gpui_kit::test]
fn a_copy_of_a_secret_is_asked_about_and_saved_as_a_secret(cx: &mut TestAppContext) {
    let shop = one_url(VARIABLE);
    let mut app = open_with_the_mouse(&shop, cx);
    type_over(&mut app, STORED);
    app.click("variable-card-save");
    assert_eq!(value_on_disk(&shop, "base_url").as_deref(), Some(OLD));
    app.click("variable-card-secret");
    assert_eq!(value_on_disk(&shop, "base_url").as_deref(), Some("secret"));
    assert_eq!(secret(&shop, "base_url").as_deref(), Some(STORED));
}

fn save_new(app: &mut Opened<'_>) {
    app.replace(NEW);
    app.press("enter");
}

#[gpui_kit::test]
fn the_undo_link_puts_the_value_back(cx: &mut TestAppContext) {
    let shop = one_url(VARIABLE);
    let mut app = open_with_the_mouse(&shop, cx);
    type_over(&mut app, NEW);
    app.click("variable-card-save");
    app.click("variable-card-undo");
    assert_eq!(value_on_disk(&shop, "base_url").as_deref(), Some(OLD));
    assert_eq!(app.find(ENVIRONMENT).value(), Some(OLD));
}

#[gpui_kit::test]
fn the_keyboard_reaches_undo_and_puts_the_value_back(cx: &mut TestAppContext) {
    let shop = one_url(VARIABLE);
    let mut app = open_with_the_keyboard(&shop, cx);
    save_new(&mut app);
    press_the_button(&mut app, "variable-card-undo");
    assert_eq!(value_on_disk(&shop, "base_url").as_deref(), Some(OLD));
}

fn set_by_a_script() -> Shop {
    let shop = one_url(VARIABLE);
    shop.put_local(&dev(), "base_url", "http://from-script");
    shop
}

fn locals(shop: &Shop) -> usize {
    let loaded = shop.workspace.documents.load(&dev());
    loaded.expect("the document is there").locals.len()
}

#[gpui_kit::test]
fn the_clear_button_forgets_the_value_of_a_script(cx: &mut TestAppContext) {
    let shop = set_by_a_script();
    let mut app = open_with_the_mouse(&shop, cx);
    app.click(ELSEWHERE);
    assert_eq!(locals(&shop), 0);
    assert!(!app.has(ELSEWHERE));
}

#[gpui_kit::test]
fn the_keyboard_forgets_the_value_of_a_script(cx: &mut TestAppContext) {
    let shop = set_by_a_script();
    let mut app = open_with_the_keyboard(&shop, cx);
    press_the_button(&mut app, ELSEWHERE);
    assert_eq!(locals(&shop), 0);
}

#[gpui_kit::test]
fn the_eye_shows_the_stored_secret(cx: &mut TestAppContext) {
    let shop = secret_url();
    let mut app = open_with_the_mouse(&shop, cx);
    app.click(EYE);
    assert_eq!(app.find(ENVIRONMENT).value(), Some(STORED));
}

#[gpui_kit::test]
fn the_keyboard_reaches_the_eye_and_shows_the_stored_secret(cx: &mut TestAppContext) {
    let shop = secret_url();
    let mut app = open_with_the_keyboard(&shop, cx);
    press_the_button(&mut app, EYE);
    assert_eq!(app.find(ENVIRONMENT).value(), Some(STORED));
}

fn copied(shop: &Shop) -> Vec<String> {
    let copied = shop.fakes.clipboard.copied().into_iter();
    copied.map(|value| value.expose().to_owned()).collect()
}

#[gpui_kit::test]
fn the_copy_button_puts_the_stored_secret_on_the_clipboard(cx: &mut TestAppContext) {
    let shop = secret_url();
    let mut app = open_with_the_mouse(&shop, cx);
    app.click(COPY);
    assert_eq!(copied(&shop), [STORED]);
    assert!(app.says("Copied"));
    assert!(!shows_anywhere(&mut app, STORED));
}

#[gpui_kit::test]
fn the_keyboard_reaches_copy_and_copies_the_stored_secret(cx: &mut TestAppContext) {
    let shop = secret_url();
    let mut app = open_with_the_keyboard(&shop, cx);
    press_the_button(&mut app, COPY);
    assert_eq!(copied(&shop), [STORED]);
    assert!(app.says("Copied"));
}

fn only_in_globals() -> Shop {
    let shop = one_url("{{host}}");
    let globals = Document::Globals(Globals {
        variables: vec![Variable::plain(variable("host"), "http://global.test")],
        ..Globals::default()
    });
    let documents = &shop.workspace.documents;
    documents.edit_outside(DocPath::globals(), globals);
    shop
}

#[gpui_kit::test]
fn the_open_button_shows_the_page_that_holds_the_value(cx: &mut TestAppContext) {
    let shop = only_in_globals();
    let mut app = open_with_the_mouse(&shop, cx);
    app.click(ELSEWHERE);
    assert_eq!(app.menu(), Menu::Environment);
    assert!(!app.has("variable-card"));
}

#[gpui_kit::test]
fn the_keyboard_opens_the_page_that_holds_the_value(cx: &mut TestAppContext) {
    let shop = only_in_globals();
    let mut app = open_with_the_keyboard(&shop, cx);
    press_the_button(&mut app, ELSEWHERE);
    assert_eq!(app.menu(), Menu::Environment);
}

#[gpui_kit::test]
fn a_typed_value_is_saved_when_another_request_is_shown(cx: &mut TestAppContext) {
    let shop = one_url(VARIABLE);
    let mut app = open_with_the_keyboard(&shop, cx);
    app.replace(NEW);
    app.send(Command::Request(RequestCommand::Show(in_orders("create"))));
    assert_eq!(value_on_disk(&shop, "base_url").as_deref(), Some(NEW));
    assert!(!app.has("variable-card"));
}

#[gpui_kit::test]
fn the_card_closes_when_another_request_is_shown_while_it_saves(cx: &mut TestAppContext) {
    let shop = one_url(VARIABLE);
    let mut app = open_with_the_keyboard(&shop, cx);
    app.replace(NEW);
    let outbox = app.shell.read_with(app.cx, |shell, _| shell.outbox.clone());
    app.cx.update(|window, cx| window.press("enter", cx));
    app.cx.update(|_, cx| {
        let show = RequestCommand::Show(in_orders("create"));
        outbox.send(Command::Request(show), cx);
    });
    app.settle();
    assert_eq!(value_on_disk(&shop, "base_url").as_deref(), Some(NEW));
    assert!(!app.has("variable-card"));
}

#[gpui_kit::test]
fn a_clean_card_closes_when_the_keyboard_picks_another_section(cx: &mut TestAppContext) {
    let shop = one_url(VARIABLE);
    let mut app = at(&shop, None, cx);
    app.click("request-section-0");
    point_at_the_url(&mut app);
    assert!(app.has("variable-card"));
    app.press("right");
    assert!(!app.has("variable-card"));
}

#[gpui_kit::test]
fn a_revealed_secret_does_not_stay_open_on_another_menu(cx: &mut TestAppContext) {
    let shop = secret_url();
    let mut app = open_with_the_mouse(&shop, cx);
    app.click(EYE);
    assert_eq!(app.find(ENVIRONMENT).value(), Some(STORED));
    app.send(Command::UseEnvironment(Some(dev())));
    app.click(("menu", Menu::Environment as usize));
    app.click(("menu", Menu::Request as usize));
    assert!(!shows_anywhere(&mut app, STORED));
    assert!(!app.has("variable-card"));
}

#[gpui_kit::test]
fn a_value_typed_before_the_name_turns_secret_is_masked(cx: &mut TestAppContext) {
    let shop = one_url("{{later}}");
    let mut app = open_with_the_keyboard(&shop, cx);
    app.write("made-up-early");
    assert!(shows_anywhere(&mut app, "made-up-early"));
    let staging_has_it = Document::Environment(Environment {
        variables: vec![Variable::secret(variable("later"))],
        ..Environment::default()
    });
    shop.edit_outside(&staging(), staging_has_it);
    app.settle();
    assert!(!shows_anywhere(&mut app, "made-up-early"));
}

#[gpui_kit::test]
fn an_undo_after_a_change_elsewhere_says_so_and_keeps_the_other_value(cx: &mut TestAppContext) {
    let shop = secret_url();
    let mut app = open_with_the_keyboard(&shop, cx);
    app.write("made-up-typed");
    app.press("enter");
    shop.put_secret(&dev(), "api_token", "made-up-elsewhere");
    shop.reads_again(&dev());
    app.settle();
    press_the_button(&mut app, "variable-card-undo");
    assert_eq!(
        secret(&shop, "api_token").as_deref(),
        Some("made-up-elsewhere")
    );
    assert!(app.says("Could not undo, because dev.yaml changed elsewhere"));
}

const COLLECTION: &str = "variable-card-collection";

fn in_both() -> Shop {
    let shop = one_url(VARIABLE);
    let orders = Document::Collection(Group {
        name: "Orders".to_owned(),
        variables: vec![Variable::plain(
            variable("base_url"),
            "http://collection.test",
        )],
        ..Group::default()
    });
    let documents = &shop.workspace.documents;
    documents.edit_outside(path("collections/orders/collection.yaml"), orders);
    shop
}

#[gpui_kit::test]
fn the_second_place_is_undone_when_the_first_cannot_be(cx: &mut TestAppContext) {
    let shop = in_both();
    let mut app = open_with_the_keyboard(&shop, cx);
    app.click(COLLECTION);
    app.replace("http://new-collection.test");
    type_over(&mut app, NEW);
    app.press("enter");
    shop.edit_outside(&dev(), values(&[("base_url", "http://elsewhere.test")]));
    app.settle();
    press_the_button(&mut app, "variable-card-undo");
    assert_eq!(app.find(COLLECTION).value(), Some("http://collection.test"));
    assert!(app.says("Could not undo, because dev.yaml changed elsewhere"));
}

#[gpui_kit::test]
fn an_edited_secret_that_cannot_be_saved_is_masked_on_another_menu(cx: &mut TestAppContext) {
    let shop = secret_url();
    let mut app = open_with_the_mouse(&shop, cx);
    app.click(EYE);
    app.click(ENVIRONMENT);
    app.replace("made-up-edited");
    shop.put_secret(&dev(), "api_token", "made-up-elsewhere");
    shop.reads_again(&dev());
    app.settle();
    app.click(("menu", Menu::Environment as usize));
    app.click(("menu", Menu::Request as usize));
    assert!(app.has("variable-card"));
    assert!(!shows_anywhere(&mut app, "made-up-edited"));
    app.click(ENVIRONMENT);
    app.press("enter");
    assert_eq!(
        secret(&shop, "api_token").as_deref(),
        Some("made-up-edited")
    );
}

#[gpui_kit::test]
fn the_copy_button_puts_a_plain_value_on_the_clipboard(cx: &mut TestAppContext) {
    let shop = one_url(VARIABLE);
    let mut app = open_with_the_mouse(&shop, cx);
    app.click(COPY);
    assert_eq!(app.clipboard().as_deref(), Some(OLD));
    assert!(app.says("Copied"));
}

fn with_body(body: Body) -> Shop {
    let list = Request {
        body,
        ..request("List", "POST")
    };
    shop_with([(in_orders("list"), list)])
}

fn assert_the_card_opens_in_the_body(cx: &mut TestAppContext, body: Body, field: &'static str) {
    let shop = with_body(body);
    let mut app = at(&shop, Some("request-section-3"), cx);
    app.click(field);
    app.press("cmd-left");
    app.press("alt-enter");
    assert_the_card_shows_the_value(&mut app, field);
}

#[gpui_kit::test]
fn the_card_opens_from_a_form_data_cell(cx: &mut TestAppContext) {
    let body = Body::FormData {
        rows: vec![FormRow {
            extra: Default::default(),
            name: "base".to_owned(),
            value: FormValue::Value(VARIABLE.to_owned()),
            content_type: String::new(),
            enabled: true,
            description: String::new(),
        }],
        extra: Default::default(),
    };
    assert_the_card_opens_in_the_body(cx, body, "value-0");
}

#[gpui_kit::test]
fn the_card_opens_from_a_urlencoded_cell(cx: &mut TestAppContext) {
    let body = Body::Urlencoded {
        rows: vec![row()],
        extra: Default::default(),
    };
    assert_the_card_opens_in_the_body(cx, body, "value-0");
}

fn assert_the_card_opens_in_the_editor(app: &mut Opened<'_>, named: &str) {
    let labels = app.labels();
    let editor = labels.iter().find(|label| label.starts_with(named));
    let place = app.cx.update(|window, _| {
        let found = window.elements().into_iter().find(|element| {
            element
                .label()
                .is_some_and(|label| Some(label) == editor.map(String::as_str))
        });
        found.map(|element| element.bounds().center())
    });
    let place = place.unwrap_or_else(|| panic!("{labels:?}"));
    app.cx.simulate_click(place, Default::default());
    app.settle();
    app.press("cmd-up");
    app.press("alt-enter");
    assert_the_card_shows_the_value(app, named);
}

#[gpui_kit::test]
fn the_card_opens_from_the_raw_body_editor(cx: &mut TestAppContext) {
    let body = Body::Raw {
        language: RawLanguage::Text,
        text: VARIABLE.to_owned(),
        extra: Default::default(),
    };
    let shop = with_body(body);
    let mut app = at(&shop, Some("request-section-3"), cx);
    assert_the_card_opens_in_the_editor(&mut app, "Body. ");
}

fn graphql(query: &str, variables: &str) -> Body {
    Body::GraphQl(GraphQl {
        query: query.to_owned(),
        variables: variables.to_owned(),
        ..GraphQl::default()
    })
}

#[gpui_kit::test]
fn the_card_opens_from_the_graphql_query_editor(cx: &mut TestAppContext) {
    let shop = with_body(graphql(VARIABLE, ""));
    let mut app = at(&shop, Some("request-section-3"), cx);
    assert_the_card_opens_in_the_editor(&mut app, "Query. ");
}

#[gpui_kit::test]
fn the_card_opens_from_the_graphql_variables_editor(cx: &mut TestAppContext) {
    let shop = with_body(graphql("", VARIABLE));
    let mut app = at(&shop, Some("request-section-3"), cx);
    assert_the_card_opens_in_the_editor(&mut app, "Variables. ");
}

const LOOKS_SECRET: &str = "Bearer made-up-token-55";
const PIN: &str = "4711";

#[gpui_kit::test]
fn a_code_said_to_be_none_is_saved_plain_and_not_asked_about_again(cx: &mut TestAppContext) {
    let shop = one_url(VARIABLE);
    let mut app = open_with_the_keyboard(&shop, cx);
    app.replace(LOOKS_SECRET);
    app.press("enter");
    assert_eq!(value_on_disk(&shop, "base_url").as_deref(), Some(OLD));
    app.click("variable-card-not-secret");
    app.click("variable-card-as-is");
    let on_disk = value_on_disk(&shop, "base_url");
    assert_eq!(on_disk.as_deref(), Some(LOOKS_SECRET));
    assert_eq!(secret(&shop, "base_url"), None);
    type_over(&mut app, NEW);
    app.press("enter");
    type_over(&mut app, LOOKS_SECRET);
    app.press("enter");
    let on_disk = value_on_disk(&shop, "base_url");
    assert_eq!(on_disk.as_deref(), Some(LOOKS_SECRET));
    assert!(!app.has("variable-card-as-is"));
}

#[gpui_kit::test]
fn a_variable_that_is_not_there_is_added_to_the_environment(cx: &mut TestAppContext) {
    let shop = one_url("{{fresh}}");
    let mut app = open_with_the_keyboard(&shop, cx);
    type_over(&mut app, NEW);
    app.press("enter");
    assert_eq!(value_on_disk(&shop, "fresh").as_deref(), Some(NEW));
    press_the_button(&mut app, "variable-card-undo");
    assert_eq!(value_on_disk(&shop, "fresh"), None);
}

#[gpui_kit::test]
fn without_an_environment_the_typed_value_goes_to_global(cx: &mut TestAppContext) {
    let shop = one_url("{{fresh}}");
    let mut app = at(&shop, None, cx);
    app.send(Command::UseEnvironment(None));
    let dev_before = shop.on_disk(&dev());
    enter_the_card(&mut app);
    type_over(&mut app, NEW);
    app.press("enter");
    let loaded = shop.workspace.documents.load(&DocPath::globals());
    let Document::Globals(globals) = loaded.expect("globals are written").document else {
        panic!("globals.yaml holds globals");
    };
    assert_eq!(globals.variables, [Variable::plain(variable("fresh"), NEW)]);
    assert_eq!(shop.on_disk(&dev()), dev_before);
}

#[gpui_kit::test]
fn a_value_typed_over_a_script_is_saved_and_the_undo_brings_the_script_back(
    cx: &mut TestAppContext,
) {
    let shop = set_by_a_script();
    let mut app = open_with_the_keyboard(&shop, cx);
    type_over(&mut app, NEW);
    app.press("enter");
    assert_eq!(value_on_disk(&shop, "base_url").as_deref(), Some(NEW));
    assert_eq!(locals(&shop), 0);
    press_the_button(&mut app, "variable-card-undo");
    assert_eq!(value_on_disk(&shop, "base_url").as_deref(), Some(OLD));
    assert_eq!(locals(&shop), 1);
}

#[gpui_kit::test]
fn a_short_value_of_a_name_that_is_secret_in_another_environment_stays_secret(
    cx: &mut TestAppContext,
) {
    let shop = one_url("{{refund_pin}}");
    let staging_has_it = Document::Environment(Environment {
        variables: vec![Variable::secret(variable("refund_pin"))],
        ..Environment::default()
    });
    shop.workspace
        .documents
        .edit_outside(staging(), staging_has_it);
    let mut app = open_with_the_keyboard(&shop, cx);
    app.click(ENVIRONMENT);
    app.write(PIN);
    app.press("enter");
    assert_eq!(secret(&shop, "refund_pin").as_deref(), Some(PIN));
    let yaml = shop.on_disk(&dev());
    assert!(yaml.iter().all(|(_, value)| value != PIN), "{yaml:?}");
    assert!(!shows_anywhere(&mut app, PIN));
}

#[gpui_kit::test]
fn the_next_request_sends_the_value_saved_from_the_card(cx: &mut TestAppContext) {
    let server = SlowServer::default();
    let mut shop = one_url(VARIABLE);
    shop.fakes.sender = server.sender();
    let mut app = open_with_the_keyboard(&shop, cx);
    app.replace(NEW);
    app.press("enter");
    app.press("escape");
    app.click("send");
    let started = Instant::now();
    while server.got().is_empty() {
        assert!(
            started.elapsed() < Duration::from_secs(20),
            "{:?}",
            app.texts()
        );
        app.settle();
        std::thread::sleep(Duration::from_millis(2));
    }
    assert_eq!(server.got(), [NEW]);
}

#[gpui_kit::test]
fn a_save_that_failed_is_saved_by_the_next_return(cx: &mut TestAppContext) {
    let shop = one_url(VARIABLE);
    let mut app = open_with_the_keyboard(&shop, cx);
    app.replace(NEW);
    shop.workspace.documents.fail_next(StoreError::DiskFull);
    app.press("enter");
    assert_ne!(value_on_disk(&shop, "base_url").as_deref(), Some(NEW));
    assert!(!app.says("No value"), "{:?}", app.texts());

    app.press("enter");
    assert_eq!(value_on_disk(&shop, "base_url").as_deref(), Some(NEW));
}

#[gpui_kit::test]
fn a_disk_that_fills_up_during_a_save_keeps_the_old_value_and_the_text(cx: &mut TestAppContext) {
    let shop = one_url(VARIABLE);
    let mut app = open_with_the_keyboard(&shop, cx);
    app.replace(NEW);
    let documents = shop.workspace.documents.clone();
    let filling = documents.clone();
    documents.before_next_write(move || {
        filling.fail_next(StoreError::DiskFull);
        filling.break_document(&dev(), Some(StoreError::DiskFull));
    });
    app.press("enter");
    assert!(!app.says("No value"), "{:?}", app.texts());
    assert_eq!(app.find(ENVIRONMENT).value(), Some(NEW));
    assert!(app.says(FULL_DISK), "{:?}", app.texts());

    app.press("enter");
    assert!(app.says(FULL_DISK), "{:?}", app.texts());
    documents.break_document(&dev(), None);
    app.press("enter");
    assert_eq!(value_on_disk(&shop, "base_url").as_deref(), Some(NEW));
    assert!(!app.says(FULL_DISK), "{:?}", app.texts());
}

#[gpui_kit::test]
fn a_card_whose_save_failed_saves_and_closes_on_another_request(cx: &mut TestAppContext) {
    let shop = shop_with([
        (
            in_orders("list"),
            Request {
                url: VARIABLE.to_owned(),
                ..request("List", "GET")
            },
        ),
        (in_orders("create"), request("Create", "POST")),
    ]);
    let mut app = open_requests(&shop, cx);
    app.send(Command::UseEnvironment(Some(dev())));
    app.click_row("Orders");
    app.click_row("List");
    app.click("url");
    app.press("cmd-left");
    app.press("alt-enter");
    app.replace(NEW);
    shop.workspace.documents.fail_next(StoreError::DiskFull);
    app.press("enter");

    app.click_row("Create");
    assert_eq!(value_on_disk(&shop, "base_url").as_deref(), Some(NEW));
    assert!(!app.has("variable-card"), "{:?}", app.texts());
}

#[gpui_kit::test]
fn a_file_that_could_not_be_read_for_a_while_is_not_said_to_have_changed(cx: &mut TestAppContext) {
    let shop = one_url(VARIABLE);
    let mut app = open_with_the_keyboard(&shop, cx);
    app.replace(NEW);
    let broken = StoreError::Parse {
        file: "dev.yaml".to_owned(),
        line: Some(1),
    };
    shop.workspace
        .documents
        .break_document(&dev(), Some(broken));
    app.press("enter");

    shop.workspace.documents.break_document(&dev(), None);
    app.press("enter");
    assert_eq!(value_on_disk(&shop, "base_url").as_deref(), Some(NEW));
}
