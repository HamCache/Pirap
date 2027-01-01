use gpui_kit::TestAppContext;
use pirap_application::ports::DocumentStore as _;
use pirap_domain::request::Request;
use pirap_domain::{AuthData, DocPath, SecretSlot, SecretValue};
use pirap_ui::screens::request::model::{RequestCommand, TokenCommand, TokenModel};
use pirap_ui::screens::request::outcome::Reply;
use pirap_ui::shared::{Command, Menu};

use crate::common::Opened;
use crate::common::requests::{in_orders, request};
use crate::common::server::SlowServer;
use crate::{AUTH, open_list, shop, wait};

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
