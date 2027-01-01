use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{
    ClipboardItem, Modifiers, MouseButton, ScrollDelta, ScrollEvent, TestAppContext, point, px,
    size,
};
use pirap_application::ports::DocumentStore as _;
use pirap_domain::request::Request;
use pirap_domain::{AuthData, DocPath, Document, Group, SecretSlot, SecretValue};
use pirap_ui::screens::request::model::{RequestCommand, TokenCommand, TokenModel};
use pirap_ui::screens::request::outcome::Reply;
use pirap_ui::shared::{Command, Menu};

use crate::common::requests::{document, in_orders, path, request};
use crate::common::server::SlowServer;
use crate::common::shop::{Shop, dev, dev_document, head};
use crate::common::{Opened, root};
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
    app.write_in("Password", "made-up-password");
    let written = format!("{:?}", app.page());
    assert!(!written.contains("made-up-password"), "{written}");
    assert_eq!(app.shown_in("Password"), "made-up-password");
    app.click("url");
    assert!(app.shown_in("Password").is_empty());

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
    assert!(app.shown_in("Password").is_empty());
    app.click("show-auth/password");
    wait(&mut app, "it is shown", |app| {
        app.shown_in("Password") == "made-up-password"
    });
    assert_eq!(app.label("show-auth/password"), "Hide Password");
    app.click("show-auth/password");
    assert!(app.shown_in("Password").is_empty());

    app.click("show-auth/password");
    wait(&mut app, "it is shown", |app| {
        app.shown_in("Password") == "made-up-password"
    });
    app.press("cmd-5");
    assert_ne!(app.menu(), Menu::Request);
    app.press("cmd-1");
    assert_eq!(app.menu(), Menu::Request);
    assert!(app.shown_in("Password").is_empty());
    assert!(app.page().item.draft.is_none(), "looking is not an edit");
}

#[gpui_kit::test]
fn one_press_hides_a_password_that_was_just_typed(cx: &mut TestAppContext) {
    let shop = shop(basic());
    let mut app = open_list(&shop, cx);
    app.section(AUTH);
    app.write_in("Password", "made-up-password");
    app.one_slow_press_hides("show-auth/password", "Password", "made-up-password");
}

#[gpui_kit::test]
fn a_press_that_ends_beside_the_eye_hides_and_the_keyboard_still_shows(cx: &mut TestAppContext) {
    let shop = shop(basic());
    let mut app = open_list(&shop, cx);
    app.section(AUTH);
    app.write_in("Password", "made-up-password");
    let eye = app.find("show-auth/password").bounds().center();
    let (button, held) = (MouseButton::Left, Modifiers::default());
    app.cx.simulate_mouse_down(eye, button, held);
    app.settle();
    let beside = app.find("url").bounds().center();
    app.cx.simulate_mouse_up(beside, button, held);
    app.settle();
    assert!(app.shown_in("Password").is_empty());
    app.tab_to("the eye", |app| app.is_focused("show-auth/password"));
    app.press("space");
    wait(&mut app, "the keyboard shows it", |app| {
        app.shown_in("Password") == "made-up-password"
    });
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
    assert!(app.shown_in("Password").is_empty());
}

#[gpui_kit::test]
fn a_secret_is_not_copied_after_the_request_or_the_branch_was_left(cx: &mut TestAppContext) {
    for is_branch in [true, false] {
        let shop = shop(basic());
        shop.put_secret_in(&in_orders("list"), password(), "made-up-password");
        let mut app = open_list(&shop, cx);
        app.section(AUTH);
        let row = app.row("Orders");
        app.cx.update(|window, cx| {
            window.render_frame(cx);
            window.click("copy-auth/password", cx);
            if !is_branch {
                window.click(("request", row), cx);
            }
        });
        if is_branch {
            shop.switch_git_to("feature");
        }
        app.settle();
        assert!(shop.fakes.clipboard.copied().is_empty(), "{is_branch}");
        assert!(!app.says("Copied"));
        app.close();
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

#[derive(Clone, Copy)]
enum Step {
    Write(&'static str, &'static str, &'static str),
    Secret(&'static str, &'static str),
    Pick(&'static str, usize, &'static str),
    Tick(&'static str, &'static str),
    Advanced,
}

use Step::{Advanced, Pick, Secret, Tick, Write};

#[derive(Clone, Copy, PartialEq)]
enum By {
    Mouse,
    Keyboard,
}

const INHERIT: usize = 0;
const NO_AUTH: usize = 1;
const BEARER: usize = 2;
const BASIC: usize = 3;
const API_KEY: usize = 4;
const JWT: usize = 5;
const DIGEST: usize = 8;
const OAUTH1: usize = 9;
const AWS: usize = 10;
const NTLM: usize = 11;
const HAWK: usize = 12;
const EDGE_GRID: usize = 13;

impl Opened<'_> {
    fn tab_to(&mut self, what: &str, is_there: impl Fn(&mut Self) -> bool) {
        for _ in 0..120 {
            if is_there(self) {
                return;
            }
            self.press("tab");
        }
        panic!("the keyboard never reaches {what}");
    }

    fn turn(&mut self, id: &'static str, choice: usize, by: By) {
        if by == By::Mouse {
            self.click(id);
            if choice > 6 {
                self.scroll_to_the_end_of_the_choices();
            }
            self.click(("choice", choice));
            return;
        }
        self.tab_to(id, |app| app.is_focused(id));
        self.press("down");
        self.press("home");
        for _ in 0..choice {
            self.press("down");
        }
        self.press("enter");
    }

    fn scroll_to_the_end_of_the_choices(&mut self) {
        let position = self.find("choices").bounds().center();
        self.cx.simulate_event(ScrollEvent {
            position,
            delta: ScrollDelta::Pixels(point(px(0.), px(-2000.))),
            ..ScrollEvent::default()
        });
        self.settle();
    }

    fn activate(&mut self, id: &'static str, by: By) {
        if by == By::Mouse {
            self.click(id);
            return;
        }
        self.tab_to(id, |app| app.is_focused(id));
        self.press("space");
    }

    fn type_in(&mut self, label: &str, text: &str, by: By) {
        if by == By::Mouse {
            self.write_in(label, text);
            return;
        }
        self.tab_to(label, |app| app.labelled(label).focused() == Some(true));
        self.replace(text);
    }

    fn is_named(&mut self, label: &str) -> bool {
        self.labels().iter().any(|one| one == label)
    }

    fn auth_text(&mut self, field: &str) -> Option<String> {
        let auth = self.request().auth.expect("the request has its own login");
        auth.text(field)
    }

    fn take(&mut self, step: Step, by: By) {
        match step {
            Write(label, field, text) => {
                self.type_in(label, text, by);
                assert_eq!(self.auth_text(field).as_deref(), Some(text), "{field}");
                let is_an_editor = field == "payload" || field == "headers";
                if is_an_editor && by == By::Keyboard {
                    self.press("escape");
                }
            }
            Secret(label, field) => {
                let text = format!("made-up-{field}");
                self.type_in(label, &text, by);
                assert_eq!(self.shown_in(label), text, "{field}");
                assert_eq!(self.auth_text(field), None, "{field} is in the request");
                let debug = format!("{:?}", self.page());
                assert!(!debug.contains(&text), "{field} is in the page");
            }
            Pick(id, choice, value) => {
                self.turn(id, choice, by);
                let field = id.trim_start_matches("auth-");
                assert_eq!(self.auth_text(field).as_deref(), Some(value), "{field}");
            }
            Tick(id, value) => {
                self.activate(id, by);
                let field = id.trim_start_matches("auth-");
                assert_eq!(self.auth_text(field).as_deref(), Some(value), "{field}");
            }
            Advanced => self.activate("auth-advanced", by),
        }
    }
}

fn fill(cx: &mut TestAppContext, kind: usize, key: &str, steps: &[Step]) {
    for by in [By::Mouse, By::Keyboard] {
        let shop = shop(request("List", "GET"));
        let mut cx = cx.clone();
        let mut app = open_list(&shop, &mut cx);
        app.cx.simulate_resize(size(px(1280.), px(1600.)));
        app.section(AUTH);
        app.turn("auth-kind", kind, by);
        assert_eq!(app.auth_text("type").as_deref(), Some(key));
        for step in steps {
            app.take(*step, by);
        }
        app.close();
    }
}

#[gpui_kit::test]
fn a_bearer_token_is_filled_by_mouse_and_by_keyboard(cx: &mut TestAppContext) {
    let steps = [Secret("Token", "token"), Write("Prefix", "prefix", "Token")];
    fill(cx, BEARER, "bearer", &steps);
}

#[gpui_kit::test]
fn a_basic_login_is_filled_by_mouse_and_by_keyboard(cx: &mut TestAppContext) {
    let steps = [
        Write("Username", "username", "{{admin}}"),
        Secret("Password", "password"),
    ];
    fill(cx, BASIC, "basic", &steps);
}

#[gpui_kit::test]
fn an_api_key_is_filled_by_mouse_and_by_keyboard(cx: &mut TestAppContext) {
    let steps = [
        Write("Key", "key", "X-API-Key"),
        Secret("Value", "value"),
        Pick("auth-place", 2, "cookie"),
    ];
    fill(cx, API_KEY, "api_key", &steps);
}

#[gpui_kit::test]
fn a_jwt_login_is_filled_by_mouse_and_by_keyboard(cx: &mut TestAppContext) {
    let steps = [
        Pick("auth-algorithm", 1, "HS384"),
        Secret("Secret", "secret"),
        Tick("auth-secret_is_base64", "true"),
        Write("Payload", "payload", r#"{"sub": "user-1"}"#),
        Advanced,
        Write("Header prefix", "prefix", "JWT"),
        Write("JWT headers", "headers", r#"{"kid": "one"}"#),
        Pick("auth-place", 1, "query"),
        Write("Parameter name", "query_name", "jwt"),
    ];
    fill(cx, JWT, "jwt", &steps);
}

#[gpui_kit::test]
fn a_digest_login_is_filled_by_mouse_and_by_keyboard(cx: &mut TestAppContext) {
    let steps = [
        Write("Username", "username", "shop"),
        Secret("Password", "password"),
        Tick("auth-never_retries", "true"),
        Advanced,
        Write("Realm", "realm", "shop.test"),
        Write("Nonce", "nonce", "abc"),
        Pick("auth-algorithm", 3, "SHA-256"),
        Write("qop", "qop", "auth"),
        Write("Nonce Count", "nonce_count", "00000001"),
        Write("Client Nonce", "client_nonce", "def"),
        Write("Opaque", "opaque", "ghi"),
    ];
    fill(cx, DIGEST, "digest", &steps);
}

#[gpui_kit::test]
fn an_oauth1_login_is_filled_by_mouse_and_by_keyboard(cx: &mut TestAppContext) {
    let steps = [
        Write("Consumer Key", "consumer_key", "shop"),
        Secret("Consumer Secret", "consumer_secret"),
        Write("Access Token", "token", "ticket"),
        Secret("Token Secret", "token_secret"),
        Advanced,
        Write("Callback URL", "callback", "http://shop.test/back"),
        Write("Verifier", "verifier", "v1"),
        Write("Timestamp", "timestamp", "1700000000"),
        Write("Nonce", "nonce", "abc"),
        Write("Version", "version", "1.0a"),
        Write("Realm", "realm", "shop.test"),
        Tick("auth-adds_body_hash", "true"),
        Tick("auth-signs_empty_values", "true"),
        Tick("auth-encodes_header", "false"),
        Pick("auth-place", 1, "query"),
        Pick("auth-method", 3, "RSA-SHA1"),
        Secret("Private Key", "private_key"),
    ];
    fill(cx, OAUTH1, "oauth1", &steps);
}

#[gpui_kit::test]
fn an_aws_signature_is_filled_by_mouse_and_by_keyboard(cx: &mut TestAppContext) {
    let steps = [
        Write("Access Key", "access_key", "made-up-access"),
        Secret("Secret Key", "secret_key"),
        Write("Region", "region", "ap-southeast-1"),
        Write("Service", "service", "execute-api"),
        Pick("auth-place", 1, "query"),
        Advanced,
        Secret("Session Token", "session_token"),
    ];
    fill(cx, AWS, "aws_signature", &steps);
}

#[gpui_kit::test]
fn an_ntlm_login_is_filled_by_mouse_and_by_keyboard(cx: &mut TestAppContext) {
    let steps = [
        Write("Username", "username", "shop"),
        Secret("Password", "password"),
        Tick("auth-never_retries", "true"),
        Advanced,
        Write("Domain", "domain", "SHOP"),
        Write("Workstation", "workstation", "desk"),
    ];
    fill(cx, NTLM, "ntlm", &steps);
}

#[gpui_kit::test]
fn a_hawk_login_is_filled_by_mouse_and_by_keyboard(cx: &mut TestAppContext) {
    let steps = [
        Write("Auth ID", "id", "shop"),
        Secret("Auth Key", "key"),
        Pick("auth-algorithm", 1, "sha1"),
        Advanced,
        Write("User", "user", "ann"),
        Write("Nonce", "nonce", "abc"),
        Write("ext", "ext", "more"),
        Write("app", "app", "one"),
        Write("dlg", "dlg", "two"),
        Write("Timestamp", "timestamp", "{{now}}"),
        Tick("auth-adds_payload_hash", "true"),
    ];
    fill(cx, HAWK, "hawk", &steps);
}

#[gpui_kit::test]
fn an_edgegrid_login_is_filled_by_mouse_and_by_keyboard(cx: &mut TestAppContext) {
    let steps = [
        Secret("Access Token", "access_token"),
        Secret("Client Token", "client_token"),
        Secret("Client Secret", "client_secret"),
        Advanced,
        Write("Nonce", "nonce", "abc"),
        Write("Timestamp", "timestamp", "20270101T00:00:00+0000"),
        Write("Base URL", "base_url", "http://shop.test"),
        Write("Headers to sign", "headers_to_sign", "X-One,X-Two"),
        Write("Max body size", "most_body_bytes", "2048"),
    ];
    fill(cx, EDGE_GRID, "akamai_edgegrid", &steps);
}

#[gpui_kit::test]
fn the_keyboard_never_leads_out_of_sight_in_auth(cx: &mut TestAppContext) {
    let shop = shop(request("List", "GET"));
    let mut app = open_list(&shop, cx);
    app.section(AUTH);
    app.turn("auth-kind", HAWK, By::Mouse);
    app.cx.simulate_resize(size(px(1280.), px(420.)));
    app.settle();
    assert!(!app.is_inside("auth", "auth-advanced"));
    app.keyboard_shows("auth", "tab", &["auth-advanced"]);
    app.press("space");
    app.keyboard_shows("auth", "tab", &["auth-timestamp"]);
    app.keyboard_shows("auth", "shift-tab", &["auth-advanced", "auth-kind"]);
}

#[gpui_kit::test]
fn a_number_field_takes_only_a_number_or_a_variable(cx: &mut TestAppContext) {
    let shop = shop(request("List", "GET"));
    let mut app = open_list(&shop, cx);
    app.cx.simulate_resize(size(px(1280.), px(1600.)));
    app.section(AUTH);
    app.turn("auth-kind", HAWK, By::Mouse);
    app.click("auth-advanced");
    app.write_in("Timestamp", "soon");
    assert_eq!(app.auth_text("timestamp"), None);
    app.write_in("Timestamp", "12");
    assert_eq!(app.auth_text("timestamp").as_deref(), Some("12"));
    app.write_in("Timestamp", "{{now}}");
    assert_eq!(app.auth_text("timestamp").as_deref(), Some("{{now}}"));
}

#[gpui_kit::test]
fn a_number_field_that_goes_wrong_while_it_is_typed_is_not_kept_in_part(cx: &mut TestAppContext) {
    let shop = shop(request("List", "GET"));
    let mut app = open_list(&shop, cx);
    app.cx.simulate_resize(size(px(1280.), px(1600.)));
    app.section(AUTH);
    app.turn("auth-kind", HAWK, By::Mouse);
    app.click("auth-advanced");
    let keys = |app: &mut Opened<'_>, text: &str| {
        app.click_label("Timestamp");
        app.press("cmd-a");
        for one in text.chars() {
            app.press(&one.to_string());
        }
    };
    keys(&mut app, "10s");
    assert_eq!(app.auth_text("timestamp"), None);
    keys(&mut app, "12");
    app.press("tab");
    keys(&mut app, "30x");
    assert_eq!(app.auth_text("timestamp").as_deref(), Some("12"));
    app.section(crate::HEADERS);
    app.section(AUTH);
    assert_eq!(app.shown_in("Timestamp"), "12");
}

#[gpui_kit::test]
fn only_the_fields_that_count_for_the_choice_are_shown(cx: &mut TestAppContext) {
    let shop = shop(request("List", "GET"));
    let mut app = open_list(&shop, cx);
    app.cx.simulate_resize(size(px(1280.), px(1600.)));
    app.section(AUTH);
    app.turn("auth-kind", JWT, By::Mouse);
    assert!(app.has("auth-secret_is_base64"));
    assert!(!app.has("auth-query_name"));
    app.turn("auth-algorithm", 3, By::Mouse);
    assert!(!app.has("auth-secret_is_base64"));
    assert!(app.is_named("Private Key"));

    app.turn("auth-kind", OAUTH1, By::Mouse);
    assert!(app.is_named("Consumer Secret"));
    assert!(!app.is_named("Private Key"));
    app.turn("auth-method", 4, By::Mouse);
    assert!(!app.is_named("Consumer Secret"));
    assert!(!app.is_named("Token Secret"));
    assert!(app.is_named("Private Key"));
    app.click("auth-advanced");
    assert!(app.has("auth-encodes_header"));
    app.turn("auth-place", 1, By::Mouse);
    assert!(!app.has("auth-encodes_header"));
}

#[gpui_kit::test]
fn changing_the_kind_and_back_keeps_what_was_typed(cx: &mut TestAppContext) {
    let shop = shop(request("List", "GET"));
    let mut app = open_list(&shop, cx);
    app.section(AUTH);
    app.turn("auth-kind", BASIC, By::Mouse);
    app.write_in("Username", "ann");
    app.write_in("Password", "made-up-password");
    app.turn("auth-kind", API_KEY, By::Mouse);
    app.write_in("Key", "X-Key");
    assert_eq!(app.auth_text("username"), None);
    app.turn("auth-kind", BASIC, By::Mouse);
    assert_eq!(app.auth_text("username").as_deref(), Some("ann"));
    app.click("show-auth/password");
    wait(&mut app, "it is shown", |app| {
        app.shown_in("Password") == "made-up-password"
    });
    app.turn("auth-kind", NO_AUTH, By::Mouse);
    assert_eq!(app.auth_text("type").as_deref(), Some("none"));
    assert!(!app.has("show-auth/password"));
    assert!(app.says("This request sends no credentials, even when the collection has some."));
    app.turn("auth-kind", INHERIT, By::Mouse);
    assert_eq!(app.request().auth, None);
    app.turn("auth-kind", API_KEY, By::Mouse);
    assert_eq!(app.auth_text("key").as_deref(), Some("X-Key"));
}

fn shop_with_a_collection_login(value: &str) -> Shop {
    let fields = [("type", "bearer"), ("token", value)];
    let fields = fields.map(|(key, value)| (key.to_owned(), value.into()));
    let orders = Group {
        name: "Orders".to_owned(),
        auth: Some(AuthData(fields.into_iter().collect())),
        ..Group::default()
    };
    Shop::with([
        (dev(), dev_document()),
        (
            path("collections/orders/collection.yaml"),
            Document::Collection(orders),
        ),
        (in_orders("list"), document(request("List", "GET"))),
    ])
}

#[gpui_kit::test]
fn the_inherit_choice_tells_where_the_login_comes_from(cx: &mut TestAppContext) {
    let shop = shop_with_a_collection_login("{{api_token}}");
    let mut app = open_list(&shop, cx);
    app.section(AUTH);
    assert_eq!(app.label("auth-kind"), "Auth type: Inherit from Orders");
    assert!(app.says("Orders uses Bearer Token with the value"));
    assert!(app.says("{{api_token}}"));
}

#[gpui_kit::test]
fn a_value_written_in_the_collection_is_not_shown(cx: &mut TestAppContext) {
    let shop = shop_with_a_collection_login("made-up-literal");
    let mut app = open_list(&shop, cx);
    app.section(AUTH);
    assert!(app.says("Orders uses Bearer Token."));
    assert!(!app.says("made-up-literal"));
    let labels = app.labels();
    assert!(!labels.iter().any(|label| label.contains("made-up-literal")));
}

#[gpui_kit::test]
fn a_private_key_pasted_over_lines_keeps_its_lines(cx: &mut TestAppContext) {
    let shop = shop(request("List", "GET"));
    let mut app = open_list(&shop, cx);
    app.section(AUTH);
    app.turn("auth-kind", JWT, By::Mouse);
    app.turn("auth-algorithm", 3, By::Mouse);
    app.click_label("Private Key");
    let pasted = ClipboardItem::new_string("made-up-one\nmade-up-two".to_owned());
    app.cx.write_to_clipboard(pasted);
    app.press("cmd-v");
    app.click("save-request");
    wait(&mut app, "the request is saved", |app| {
        app.page().item.draft.is_none()
    });
    let on_disk = shop.workspace.documents.load(&in_orders("list"));
    let on_disk = on_disk.expect("the request is there");
    let secret = on_disk.secrets.get(&SecretSlot::auth_field("secret"));
    assert_eq!(secret, Some(&SecretValue::new("made-up-one\nmade-up-two")));
}

fn switch_branch(app: &mut Opened<'_>, shop: &Shop, branch: &str) {
    let before = app.label("branch");
    shop.switch_git_to(branch);
    wait(app, "the branch is shown", |app| {
        app.label("branch") != before
    });
}

fn reveal_and_enter_the_password(app: &mut Opened<'_>) {
    app.section(AUTH);
    app.click("show-auth/password");
    wait(app, "it is shown", |app| {
        app.shown_in("Password") == "made-up-password"
    });
    app.click_label("Password");
    app.press("end");
}

#[gpui_kit::test]
fn a_shown_secret_is_closed_by_a_switch_of_branch(cx: &mut TestAppContext) {
    let shop = shop(basic());
    shop.put_secret_in(&in_orders("list"), password(), "made-up-password");
    let mut app = open_list(&shop, cx);
    reveal_and_enter_the_password(&mut app);
    switch_branch(&mut app, &shop, "feature");
    assert!(app.shown_in("Password").is_empty());
    app.press("x");
    assert!(app.page().item.draft.is_none(), "nothing was typed here");
}

#[gpui_kit::test]
fn a_shown_secret_is_closed_by_a_switch_of_folder(cx: &mut TestAppContext) {
    let shop = shop(basic());
    shop.put_secret_in(&in_orders("list"), password(), "made-up-password");
    let other = crate::shop(basic());
    let folder = pirap_ui::dev::states::root("/work/blog");
    shop.fakes
        .workspaces
        .add(folder.clone(), other.workspace.clone());
    let mut app = open_list(&shop, cx);
    reveal_and_enter_the_password(&mut app);
    app.send(Command::OpenWorkspace(folder));
    app.click_row("Orders");
    app.click_row("List");
    app.section(AUTH);
    assert!(app.shown_in("Password").is_empty());
    assert!(app.page().item.draft.is_none());
}

#[gpui_kit::test]
fn a_login_typed_on_one_branch_is_not_offered_on_another(cx: &mut TestAppContext) {
    let bearer = [("type".to_owned(), "bearer".into())];
    let shop = shop(Request {
        auth: Some(AuthData(bearer.into_iter().collect())),
        ..request("List", "GET")
    });
    let mut app = open_list(&shop, cx);
    app.section(AUTH);
    app.turn("auth-kind", BASIC, By::Mouse);
    app.write_in("Username", "main-user");
    app.turn("auth-kind", BEARER, By::Mouse);

    switch_branch(&mut app, &shop, "feature");
    app.turn("auth-kind", BASIC, By::Mouse);
    assert_eq!(app.auth_text("username"), None);
    assert!(app.shown_in("Username").is_empty());
}

#[gpui_kit::test]
fn a_secret_stays_open_while_typing_passes_over_the_stored_value(cx: &mut TestAppContext) {
    let shop = shop(basic());
    shop.put_secret_in(&in_orders("list"), password(), "made-up-password");
    let mut app = open_list(&shop, cx);
    reveal_and_enter_the_password(&mut app);
    app.press("x");
    assert!(app.page().item.draft.is_some());
    app.press("backspace");
    assert!(app.page().item.draft.is_none(), "it is the stored value");
    assert_eq!(app.shown_in("Password"), "made-up-password");
    app.press("N");
    assert_eq!(app.shown_in("Password"), "made-up-passwordN");
}

#[gpui_kit::test]
fn a_cleared_size_stays_empty_and_shows_the_usual_one_as_a_hint(cx: &mut TestAppContext) {
    let fields = [("type".to_owned(), "akamai_edgegrid".into())];
    let shop = shop(Request {
        auth: Some(AuthData(fields.into_iter().collect())),
        ..request("List", "GET")
    });
    let mut app = open_list(&shop, cx);
    app.cx.simulate_resize(size(px(1280.), px(1600.)));
    app.section(AUTH);
    app.click("auth-advanced");
    assert!(app.shown_in("Max body size").is_empty());
    app.write_in("Max body size", "12");
    app.press("backspace");
    app.press("backspace");
    assert!(app.shown_in("Max body size").is_empty());
    assert_eq!(app.auth_text("most_body_bytes"), None);
    app.press("9");
    assert_eq!(app.shown_in("Max body size"), "9");
    assert_eq!(app.auth_text("most_body_bytes").as_deref(), Some("9"));
    app.write_in("Max body size", "131072");
    assert_eq!(app.shown_in("Max body size"), "131072");
}

const SHOWN: &str = "made-up-password";
const ITS_OWN: &str = "made-up-other";

fn with_another_workspace(shop: &Shop) -> Shop {
    let other = crate::shop(basic());
    let workspaces = &shop.fakes.workspaces;
    workspaces.add(root("/work/other"), other.workspace.clone());
    other.put_secret_in(&in_orders("list"), password(), ITS_OWN);
    other
}

fn open_in_both<'a>(shop: &Shop, cx: &'a mut TestAppContext) -> Opened<'a> {
    let mut app = open_list(shop, cx);
    app.send(Command::OpenWorkspace(root("/work/other")));
    app.click_row("Orders");
    app.click_row("List");
    app.send(Command::OpenWorkspace(shop.root.clone()));
    app
}

impl Opened<'_> {
    fn show_the_password(&mut self) {
        self.section(AUTH);
        self.click("show-auth/password");
        wait(self, "it is shown", |app| app.shown_in("Password") == SHOWN);
    }

    fn go_to_the_other(&mut self) {
        self.send(Command::OpenWorkspace(root("/work/other")));
        assert_eq!(self.label("workspace"), "Workspace: other");
    }

    fn shows_the_password(&mut self) -> bool {
        self.has("show-auth/password") && self.shown_in("Password") == SHOWN
    }
}

#[gpui_kit::test]
fn a_secret_shown_in_one_workspace_is_hidden_in_another(cx: &mut TestAppContext) {
    let shop = shop(basic());
    shop.put_secret_in(&in_orders("list"), password(), SHOWN);
    with_another_workspace(&shop);
    let mut app = open_in_both(&shop, cx);
    app.show_the_password();
    app.go_to_the_other();
    assert!(!app.shows_the_password());
    assert!(!app.says(SHOWN));
    assert!(
        !app.has("show-auth/password"),
        "the page starts at its first tab"
    );
    app.section(AUTH);
    assert!(app.has("show-auth/password"));
    assert!(!app.shows_the_password());

    app.send(Command::OpenWorkspace(shop.root.clone()));
    assert!(!app.shows_the_password(), "the visit has ended");
}

#[gpui_kit::test]
fn a_letter_typed_in_another_workspace_brings_no_secret_along(cx: &mut TestAppContext) {
    let shop = shop(basic());
    shop.put_secret_in(&in_orders("list"), password(), SHOWN);
    let other = with_another_workspace(&shop);
    let mut app = open_in_both(&shop, cx);
    app.show_the_password();
    app.go_to_the_other();
    if !app.has("show-auth/password") {
        app.section(AUTH);
    }
    app.click_label("Password");
    app.press("end");
    app.write("z");
    let documents = &other.workspace.documents;
    wait(&mut app, "the draft is written", |_| {
        other.has_draft("main", &in_orders("list"))
    });
    let draft = documents.load_draft(&head("main").branch, &in_orders("list"));
    let draft = draft.expect("the drafts can be read");
    let secrets = draft.expect("there is a draft").secrets;
    let typed = secrets.get(&password()).map(SecretValue::expose);
    assert_eq!(typed, Some("made-up-otherz"));
}

#[gpui_kit::test]
fn a_visit_to_the_folder_chooser_hides_a_shown_secret(cx: &mut TestAppContext) {
    let shop = shop(basic());
    shop.put_secret_in(&in_orders("list"), password(), SHOWN);
    shop.fakes.add_workspace("/work/other");
    let mut app = open_list(&shop, cx);
    app.show_the_password();
    app.press("cmd-o");
    app.cx
        .simulate_path_prompt_response(|_| Some(vec!["/work/other".into()]));
    app.settle();
    assert!(!app.has("rail"));
    app.click("leave-folder");
    assert!(app.has("rail"));
    assert!(app.has("show-auth/password"));
    assert!(!app.shows_the_password());
}

const OAUTH2: usize = 6;
const UNKNOWN: usize = 14;

fn shown_in_the_password(app: &mut Opened<'_>) -> String {
    let label = app.editor("Password");
    app.shown_in(&label)
}

#[gpui_kit::test]
fn variables_typed_side_by_side_in_a_secret_keep_the_space_between_them(cx: &mut TestAppContext) {
    let shop = shop(basic());
    let mut app = open_list(&shop, cx);
    app.section(AUTH);
    app.write_in("Password", "{{first}}");
    app.write(" ");
    assert_eq!(shown_in_the_password(&mut app), "{{first}} ");
    app.write("{{second}}");
    assert_eq!(shown_in_the_password(&mut app), "{{first}} {{second}}");
    app.replace("{{first}}");
    app.write(" ");
    app.click("url");
    assert_eq!(shown_in_the_password(&mut app), "{{first}}");
}

impl Opened<'_> {
    fn secret_behind(&mut self, eye: &'static str, label: &str) -> String {
        self.click(eye);
        let hides = format!("Hide {label}");
        wait(self, "it is shown", |app| app.label(eye) == hides);
        self.shown_in(label)
    }
}

#[gpui_kit::test]
fn each_kind_of_login_keeps_the_secret_typed_for_it(cx: &mut TestAppContext) {
    for (one, other, eye, label) in [
        (BASIC, DIGEST, "show-auth/password", "Password"),
        (
            OAUTH2,
            EDGE_GRID,
            "show-auth/client_secret",
            "Client Secret",
        ),
    ] {
        let shop = shop(request("List", "GET"));
        let mut cx = cx.clone();
        let mut app = open_list(&shop, &mut cx);
        app.cx.simulate_resize(size(px(1280.), px(1600.)));
        app.section(AUTH);
        app.turn("auth-kind", one, By::Mouse);
        app.write_in(label, "made-up-first");
        app.turn("auth-kind", other, By::Mouse);
        app.write_in(label, "made-up-second");
        app.turn("auth-kind", one, By::Mouse);
        assert_eq!(app.secret_behind(eye, label), "made-up-first");
        app.turn("auth-kind", other, By::Mouse);
        assert_eq!(app.secret_behind(eye, label), "made-up-second");
        app.close();
    }
}

#[gpui_kit::test]
fn a_login_of_an_unknown_kind_can_be_picked_again(cx: &mut TestAppContext) {
    let fields = [("type", "made-up-kind"), ("realm", "shop")];
    let fields = fields.map(|(key, value)| (key.to_owned(), value.into()));
    let unknown = AuthData(fields.into_iter().collect());
    let mut one = request("List", "GET");
    one.auth = Some(unknown.clone());
    let shop = shop(one);
    let mut app = open_list(&shop, cx);
    app.section(AUTH);
    app.turn("auth-kind", BASIC, By::Keyboard);
    assert_eq!(app.auth_text("realm"), None);
    app.turn("auth-kind", UNKNOWN, By::Mouse);
    assert_eq!(app.request().auth, Some(unknown));
    assert!(app.page().item.draft.is_none());
}
