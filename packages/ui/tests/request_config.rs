mod common;

use std::time::{Duration, Instant};

use common::Opened;
use common::requests::{in_orders, open_requests, request, shop_with};
use common::server::SlowServer;
use common::shop::Shop;
use gpui_kit::base::test_support::ElementSnapshot;
use gpui_kit::test::TestQueryExt as _;
use gpui_kit::{Modifiers, TestAppContext};
use pirap_application::ports::DocumentStore as _;
use pirap_domain::request::Request;
use pirap_domain::{AuthData, DocPath, HeaderEntry, SecretSlot, SecretValue};
use pirap_ui::screens::request::model::{RequestCommand, TokenCommand, TokenModel};
use pirap_ui::screens::request::outcome::Reply;
use pirap_ui::shared::{Command, Menu};

const PARAMS: usize = 0;
const AUTH: usize = 1;
const HEADERS: usize = 2;
const BODY: usize = 3;
const SCRIPT: usize = 4;
const SETTINGS: usize = 5;
const DOCS: usize = 6;

fn shop(request: Request) -> Shop {
    shop_with([(in_orders("list"), request)])
}

fn open_list<'a>(shop: &Shop, cx: &'a mut TestAppContext) -> Opened<'a> {
    let mut app = open_requests(shop, cx);
    app.click_row("Orders");
    app.click_row("List");
    app
}

impl Opened<'_> {
    fn section(&mut self, section: usize) {
        self.click(format!("request-section-{section}"));
    }

    fn section_name(&mut self, section: usize) -> String {
        self.label(format!("request-section-{section}"))
    }

    fn labelled(&mut self, label: &str) -> ElementSnapshot {
        let mut elements = self.cx.update(|window, _| window.elements());
        let of_an_editor = format!("{label}. Press Esc, then Tab to leave.");
        let is_named = |one: &ElementSnapshot, name: &str| one.label() == Some(name);
        let place = elements.iter().position(|one| is_named(one, &of_an_editor));
        let place = place.or_else(|| elements.iter().rposition(|one| is_named(one, label)));
        let place = place.unwrap_or_else(|| panic!("no {label} in {:?}", self.labels()));
        elements.swap_remove(place)
    }

    fn write_in(&mut self, label: &str, text: &str) {
        self.click_label(label);
        self.replace(text);
    }

    fn click_label(&mut self, label: &str) {
        let place = self.labelled(label).bounds().center();
        self.cx.simulate_click(place, Modifiers::default());
        self.settle();
    }

    fn shown_in(&mut self, label: &str) -> String {
        self.labelled(label).value().unwrap_or_default().to_owned()
    }

    fn request(&mut self) -> Request {
        self.page().request
    }
}

fn basic() -> Request {
    let fields = [("type", "basic"), ("username", "shop-admin")];
    let fields = fields.map(|(key, value)| (key.to_owned(), value.into()));
    Request {
        auth: Some(AuthData(fields.into_iter().collect())),
        ..request("List", "GET")
    }
}

fn password() -> SecretSlot {
    SecretSlot::auth_field("password")
}

#[gpui_kit::test]
fn a_param_typed_in_the_table_is_in_the_url_and_the_other_way(cx: &mut TestAppContext) {
    let shop = shop(request("List", "GET"));
    let mut app = open_list(&shop, cx);
    app.change_url("http://shop.test/List?page=2");
    assert_eq!(app.section_name(PARAMS), "Params 1");
    assert_eq!(app.request().params, [HeaderEntry::new("page", "2")]);
    app.write_in("Value, row 1", "3");
    assert_eq!(app.shown_url(), "http://shop.test/List?page=3");
    app.click_label("Use row 1");
    assert_eq!(app.shown_url(), "http://shop.test/List");
    assert_eq!(app.section_name(PARAMS), "Params");
}

#[gpui_kit::test]
fn a_variable_of_the_path_gets_its_row_from_the_url(cx: &mut TestAppContext) {
    let shop = shop(request("List", "GET"));
    let mut app = open_list(&shop, cx);
    assert!(!app.has("path-value-id"));
    app.change_url("http://shop.test/orders/:id");
    app.write_in("Value of id", "1042");
    let rows = app.request().path_variables;
    assert_eq!(
        (rows[0].name.as_str(), rows[0].value.as_str()),
        ("id", "1042")
    );
    app.change_url("http://shop.test/orders");
    assert!(!app.has("path-value-id"));
}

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
    shop.edit_outside(&in_orders("list"), common::requests::document(other));
    app.settle();
    assert_eq!(app.shown_in("Timeout (ms)"), "900");
    app.section(HEADERS);
    assert_eq!(app.shown_in("Value, row 1"), "second");
}

#[gpui_kit::test]
fn the_body_and_the_script_keep_what_is_typed(cx: &mut TestAppContext) {
    let shop = shop(request("List", "GET"));
    let mut app = open_list(&shop, cx);
    app.section(BODY);
    app.write_in("Body", "[1]");
    app.section(SCRIPT);
    app.write_in("Post-response", "let a = 1;");
    let request = app.request();
    assert_eq!(request.scripts.after_response, "let a = 1;");
    assert!(
        matches!(&request.body, pirap_domain::request::Body::Raw { text, .. } if text == "[1]"),
        "{:?}",
        request.body
    );
    assert_eq!(app.section_name(BODY), "Body, filled in");
}

#[gpui_kit::test]
fn settings_go_back_to_the_first_values(cx: &mut TestAppContext) {
    let shop = shop(request("List", "GET"));
    let mut app = open_list(&shop, cx);
    app.section(SETTINGS);
    app.write_in("Timeout (ms)", "1500");
    assert_eq!(app.request().settings.timeout_ms, 1500);
    app.write_in("Timeout (ms)", "soon");
    assert_eq!(app.request().settings.timeout_ms, 1500);
    app.click("reset-settings");
    assert!(app.request().settings.is_default());
}

#[gpui_kit::test]
fn a_request_without_docs_says_so(cx: &mut TestAppContext) {
    let shop = shop(request("List", "GET"));
    let mut app = open_list(&shop, cx);
    app.section(DOCS);
    assert!(app.says("No documentation yet"));
}

#[gpui_kit::test]
fn a_typed_secret_is_kept_out_of_the_request_and_hides_when_left(cx: &mut TestAppContext) {
    let shop = shop(basic());
    let mut app = open_list(&shop, cx);
    app.section(AUTH);
    app.write_in("password", "made-up-password");
    let written = format!("{:?}", app.page());
    assert!(!written.contains("made-up-password"), "{written}");
    assert_eq!(app.shown_in("password"), "made-up-password");
    app.click("url");
    assert!(app.shown_in("password").is_empty());

    app.click("save-request");
    wait(&mut app, "the request is saved", |app| {
        app.page().item.draft.is_none()
    });
    let on_disk = shop.workspace.documents.load(&in_orders("list"));
    let on_disk = on_disk.expect("the request is there");
    let secret = on_disk.secrets.get(&password());
    assert_eq!(secret, Some(&SecretValue::new("made-up-password")));
    let written = format!("{:?}", on_disk.document);
    assert!(!written.contains("made-up"), "{written}");
}

#[gpui_kit::test]
fn the_eye_shows_a_secret_until_it_is_closed_or_the_menu_is_left(cx: &mut TestAppContext) {
    let shop = shop(basic());
    shop.put_secret_in(&in_orders("list"), password(), "made-up-password");
    let mut app = open_list(&shop, cx);
    app.section(AUTH);
    assert!(app.shown_in("password").is_empty());
    app.click("show-auth/password");
    wait(&mut app, "it is shown", |app| {
        app.shown_in("password") == "made-up-password"
    });
    assert_eq!(app.label("show-auth/password"), "Hide password");
    app.click("show-auth/password");
    assert!(app.shown_in("password").is_empty());

    app.click("show-auth/password");
    wait(&mut app, "it is shown", |app| {
        app.shown_in("password") == "made-up-password"
    });
    app.press("cmd-5");
    assert_ne!(app.menu(), Menu::Request);
    app.press("cmd-1");
    assert_eq!(app.menu(), Menu::Request);
    assert!(app.shown_in("password").is_empty());
    assert!(app.page().item.draft.is_none(), "looking is not an edit");
}

#[gpui_kit::test]
fn a_secret_can_be_copied_without_showing_it(cx: &mut TestAppContext) {
    let shop = shop(basic());
    shop.put_secret_in(&in_orders("list"), password(), "made-up-password");
    let mut app = open_list(&shop, cx);
    app.section(AUTH);
    app.click("copy-auth/password");
    wait(&mut app, "it is copied", |app| app.says("Copied"));
    let copied = shop.fakes.clipboard.copied();
    assert_eq!(copied, [SecretValue::new("made-up-password")]);
    assert!(app.shown_in("password").is_empty());
}

const TOKEN_URL: &str = "http://login.test/token";

fn with_a_login() -> Request {
    let fields = [
        ("type", "oauth2"),
        ("grant", "client_credentials"),
        ("token_url", TOKEN_URL),
        ("client_id", "shop"),
    ];
    let fields = fields.map(|(key, value)| (key.to_owned(), value.into()));
    Request {
        auth: Some(AuthData(fields.into_iter().collect())),
        ..request("List", "GET")
    }
}

impl Opened<'_> {
    fn ask(&mut self, command: fn(DocPath) -> TokenCommand) {
        let command = RequestCommand::Token(command(in_orders("list")));
        self.send(Command::Request(command));
        self.settle();
    }

    fn token(&mut self) -> TokenModel {
        self.page().token.expect("the login has a token")
    }

    fn has_a_token(&mut self) -> bool {
        self.token().view.is_some_and(|view| view.is_there)
    }
}

#[gpui_kit::test]
fn a_token_is_asked_for_stopped_and_forgotten(cx: &mut TestAppContext) {
    let server = SlowServer::default();
    let mut shop = shop(with_a_login());
    shop.fakes.sender = server.sender();
    let mut app = open_list(&shop, cx);
    assert!(!app.has_a_token());
    app.ask(TokenCommand::Get);
    assert!(app.token().getting.is_sending());
    assert_eq!(app.label("send"), "Send", "the token is not the request");
    wait(&mut app, "the login gets it", |_| {
        server.got() == [TOKEN_URL]
    });
    shop.fakes.clock.advance_millis(1000);
    app.ask(TokenCommand::Stop);
    assert_eq!(app.token().getting, Reply::Stopped);
    wait(&mut app, "the stop arrives", |_| {
        server.saw_a_stop(TOKEN_URL)
    });

    shop.fakes.clock.advance_millis(1000);
    app.ask(TokenCommand::Get);
    let token = r#"{"access_token":"made-up-token","token_type":"Bearer","expires_in":3600}"#;
    server.answer(TOKEN_URL, 200, token);
    wait(&mut app, "the token is there", |app| app.has_a_token());
    assert!(!format!("{:?}", app.page()).contains("made-up-token"));
    shop.fakes.clock.advance_millis(1000);
    app.ask(TokenCommand::Get);
    server.answer(TOKEN_URL, 500, "");
    wait(&mut app, "the login refuses", |app| {
        matches!(app.token().getting, Reply::Failed(_))
    });
    assert!(app.has_a_token(), "the token of before stays");
    app.ask(TokenCommand::Forget);
    wait(&mut app, "the token is gone", |app| !app.has_a_token());
}

fn wait(app: &mut Opened<'_>, what: &str, is_so: impl Fn(&mut Opened<'_>) -> bool) {
    let started = Instant::now();
    loop {
        app.settle();
        if is_so(app) {
            return;
        }
        let is_late = started.elapsed() > Duration::from_secs(20);
        assert!(!is_late, "{what}: {:?}", app.texts());
        std::thread::sleep(Duration::from_millis(2));
    }
}
