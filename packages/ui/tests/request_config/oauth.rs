use gpui_kit::{ScrollDelta, ScrollEvent, TestAppContext, point, px};
use pirap_domain::request::Request;
use pirap_domain::{AuthData, SecretSlot, SecretValue};
use pirap_ui::shared::Command;

use crate::common::Opened;
use crate::common::requests::{in_orders, request};
use crate::common::server::SlowServer;
use crate::common::shop::{Shop, dev};
use crate::{AUTH, open_list, shop, wait};

const TOKEN_URL: &str = "http://login.test/token";
const DISCOVERY_URL: &str = "http://login.test/.well-known/openid-configuration";
const GOOD_TOKEN: &str =
    r#"{"access_token":"made-up-token","token_type":"Bearer","expires_in":3600}"#;

const OAUTH2: usize = 6;
const OPENID: usize = 7;

const PKCE: usize = 0;
const CODE: usize = 1;
const CLIENT_CREDENTIALS: usize = 2;
const PASSWORD: usize = 3;
const IMPLICIT: usize = 4;

const EVERY_FIELD: [&str; 10] = [
    "Discovery URL",
    "Auth URL",
    "Access Token URL",
    "Callback URL",
    "Username",
    "Password",
    "Client ID",
    "Client Secret",
    "Scope",
    "State",
];

#[derive(Clone, Copy, PartialEq)]
enum By {
    Mouse,
    Keyboard,
}

fn login_of(fields: &[(&str, &str)]) -> Request {
    let fields = fields
        .iter()
        .map(|(key, value)| ((*key).to_owned(), (*value).into()));
    Request {
        auth: Some(AuthData(fields.collect())),
        ..request("List", "GET")
    }
}

fn client_login() -> Request {
    login_of(&[
        ("type", "oauth2"),
        ("grant", "client_credentials"),
        ("token_url", TOKEN_URL),
        ("client_id", "shop"),
    ])
}

fn implicit_login() -> Request {
    login_of(&[
        ("type", "oauth2"),
        ("grant", "implicit"),
        ("auth_url", "http://login.test/authorize"),
        ("callback_url", "http://127.0.0.1:7473/callback"),
        ("client_id", "shop"),
    ])
}

fn with_server(request: Request) -> (Shop, SlowServer) {
    let server = SlowServer::default();
    let mut shop = shop(request);
    shop.fakes.sender = server.sender();
    (shop, server)
}

fn open_login<'a>(shop: &Shop, cx: &'a mut TestAppContext) -> Opened<'a> {
    let mut app = open_list(shop, cx);
    app.send(Command::UseEnvironment(Some(dev())));
    app.section(AUTH);
    app
}

impl Opened<'_> {
    fn reach(&mut self, what: &str, is_there: impl Fn(&mut Self) -> bool) {
        for _ in 0..160 {
            if is_there(self) {
                return;
            }
            self.press("tab");
        }
        panic!("the keyboard never reaches {what}");
    }

    fn choose(&mut self, id: &'static str, choice: usize, by: By) {
        if by == By::Mouse {
            let at = self.find(id).bounds().center();
            self.scroll_until_seen(at);
            self.click(id);
            if choice > 6 {
                let position = self.find("choices").bounds().center();
                self.cx.simulate_event(ScrollEvent {
                    position,
                    delta: ScrollDelta::Pixels(point(px(0.), px(-2000.))),
                    ..ScrollEvent::default()
                });
                self.settle();
            }
            self.click(("choice", choice));
            return;
        }
        self.reach(id, |app| app.is_focused(id));
        self.press("down");
        self.press("home");
        for _ in 0..choice {
            self.press("down");
        }
        self.press("enter");
    }

    fn push(&mut self, id: &'static str, by: By) {
        if by == By::Mouse {
            let at = self.find(id).bounds().center();
            self.scroll_until_seen(at);
            self.click(id);
            return;
        }
        self.reach(id, |app| app.is_focused(id));
        self.press("space");
    }

    fn put(&mut self, label: &str, text: &str, by: By) {
        if by == By::Mouse {
            self.bring_up(label);
            self.write_in(label, text);
            return;
        }
        self.reach(label, |app| app.labelled(label).focused() == Some(true));
        self.replace(text);
    }

    fn bring_up(&mut self, label: &str) {
        let at = self.labelled(label).bounds().center();
        self.scroll_until_seen(at);
    }

    fn scroll_until_seen(&mut self, at: gpui_kit::Point<gpui_kit::Pixels>) {
        let height = self.cx.update(|window, _| window.viewport_size().height);
        let (highest, lowest) = (px(260.), height - px(80.));
        if at.y > highest && at.y < lowest {
            return;
        }
        let position = self.find("auth-kind").bounds().center();
        self.cx.simulate_event(ScrollEvent {
            position: point(position.x, height / 2.),
            delta: ScrollDelta::Pixels(point(px(0.), height / 2. - at.y)),
            ..ScrollEvent::default()
        });
        self.settle();
    }

    fn has_field(&mut self, label: &str) -> bool {
        let of_an_editor = format!("{label}. Press Esc, then Tab to leave.");
        self.labels()
            .iter()
            .any(|one| one == label || *one == of_an_editor)
    }

    fn fields_shown(&mut self) -> Vec<&'static str> {
        EVERY_FIELD
            .into_iter()
            .filter(|label| self.has_field(label))
            .collect()
    }

    fn value_of(&mut self, key: &str) -> Option<String> {
        self.request().auth.and_then(|auth| auth.text(key))
    }

    fn said_of_the_token(&mut self) -> String {
        match self.has("auth-token-status") {
            true => self.label("auth-token-status"),
            false => String::new(),
        }
    }

    fn said_of_the_problem(&mut self) -> String {
        match self.has("auth-token-problem") {
            true => self.label("auth-token-problem"),
            false => String::new(),
        }
    }

    fn is_getting(&mut self) -> bool {
        self.page()
            .token
            .is_some_and(|token| token.getting.is_sending())
    }

    fn holds_a_token(&mut self) -> bool {
        self.page()
            .token
            .and_then(|token| token.view)
            .is_some_and(|view| view.is_there)
    }
}

fn shows_for_each_grant(cx: &mut TestAppContext, by: By) {
    let shop = shop(request("List", "GET"));
    let mut app = open_login(&shop, cx);
    app.choose("auth-kind", OAUTH2, by);
    assert_eq!(
        app.value_of("callback_url").as_deref(),
        Some("http://127.0.0.1:7473/callback")
    );
    let grants: [(usize, &str, &[&str]); 5] = [
        (
            CODE,
            "authorization_code",
            &[
                "Auth URL",
                "Access Token URL",
                "Callback URL",
                "Client ID",
                "Client Secret",
                "Scope",
                "State",
            ],
        ),
        (
            CLIENT_CREDENTIALS,
            "client_credentials",
            &["Access Token URL", "Client ID", "Client Secret", "Scope"],
        ),
        (
            PASSWORD,
            "password",
            &[
                "Access Token URL",
                "Username",
                "Password",
                "Client ID",
                "Client Secret",
                "Scope",
            ],
        ),
        (
            IMPLICIT,
            "implicit",
            &["Auth URL", "Callback URL", "Client ID", "Scope", "State"],
        ),
        (
            PKCE,
            "authorization_code_pkce",
            &[
                "Auth URL",
                "Access Token URL",
                "Callback URL",
                "Client ID",
                "Client Secret",
                "Scope",
                "State",
            ],
        ),
    ];
    for (choice, key, fields) in grants {
        app.choose("auth-grant", choice, by);
        assert_eq!(
            app.value_of("grant")
                .as_deref()
                .unwrap_or("authorization_code_pkce"),
            key
        );
        assert_eq!(app.fields_shown(), fields, "{key}");
        assert_eq!(
            app.has("auth-sends_client_in_body"),
            choice != IMPLICIT,
            "{key}"
        );
        assert_eq!(
            app.has("auth-refreshes_itself"),
            choice != IMPLICIT,
            "{key}"
        );
        assert!(app.has("auth-get-token"), "{key}");
    }
}

#[gpui_kit::test]
fn each_grant_shows_only_its_own_fields_by_mouse(cx: &mut TestAppContext) {
    shows_for_each_grant(cx, By::Mouse);
}

#[gpui_kit::test]
fn each_grant_shows_only_its_own_fields_by_keyboard(cx: &mut TestAppContext) {
    shows_for_each_grant(cx, By::Keyboard);
}

fn fills_every_field(cx: &mut TestAppContext, by: By) {
    let shop = shop(request("List", "GET"));
    let mut app = open_login(&shop, cx);
    app.choose("auth-kind", OAUTH2, by);
    app.choose("auth-grant", PASSWORD, by);
    for (label, text, key) in [
        ("Access Token URL", TOKEN_URL, "token_url"),
        ("Username", "ann", "username"),
        ("Client ID", "shop", "client_id"),
        ("Scope", "orders:read", "scope"),
    ] {
        app.put(label, text, by);
        assert_eq!(app.value_of(key).as_deref(), Some(text), "{label}");
    }
    app.put("Password", "made-up-password", by);
    app.put("Client Secret", "made-up-secret", by);
    app.choose("auth-sends_client_in_body", 1, by);
    assert_eq!(
        app.value_of("sends_client_in_body").as_deref(),
        Some("true")
    );
    app.choose("auth-place", 1, by);
    assert_eq!(app.value_of("place").as_deref(), Some("query"));
    app.push("auth-refreshes_itself", by);
    assert_eq!(app.value_of("refreshes_itself").as_deref(), Some("false"));

    app.choose("auth-grant", PKCE, by);
    app.put("Auth URL", "http://login.test/authorize", by);
    app.put("State", "fixed-state", by);
    assert_eq!(app.value_of("state").as_deref(), Some("fixed-state"));
    app.push("auth-advanced", by);
    app.put("Refresh Token URL", "http://login.test/refresh", by);
    app.choose("auth-plain_challenge", 1, by);
    app.put("Extra token parameters", "audience=shop", by);
    assert_eq!(app.value_of("plain_challenge").as_deref(), Some("true"));
    assert_eq!(
        app.value_of("refresh_url").as_deref(),
        Some("http://login.test/refresh")
    );
    assert_eq!(
        app.value_of("more_token_fields").as_deref(),
        Some("audience=shop")
    );

    let written = format!("{:?}", app.page());
    assert!(!written.contains("made-up"), "{written}");
    app.click("save-request");
    app.click_label("Save as it is");
    wait(&mut app, "the request is saved", |app| {
        app.page().item.draft.is_none()
    });
    use pirap_application::ports::DocumentStore as _;
    let on_disk = shop.workspace.documents.load(&in_orders("list"));
    let on_disk = on_disk.expect("the request is there");
    let secret = on_disk
        .secrets
        .get(&SecretSlot::auth_field("client_secret"));
    assert_eq!(secret, Some(&SecretValue::new("made-up-secret")));
    let written = format!("{:?}", on_disk.document);
    assert!(!written.contains("made-up"), "{written}");
}

#[gpui_kit::test]
fn an_oauth2_login_is_filled_by_mouse(cx: &mut TestAppContext) {
    fills_every_field(cx, By::Mouse);
}

#[gpui_kit::test]
fn an_oauth2_login_is_filled_by_keyboard(cx: &mut TestAppContext) {
    fills_every_field(cx, By::Keyboard);
}

fn fills_openid(cx: &mut TestAppContext, by: By) {
    let shop = shop(request("List", "GET"));
    let mut app = open_login(&shop, cx);
    app.choose("auth-kind", OPENID, by);
    assert_eq!(
        app.fields_shown(),
        [
            "Discovery URL",
            "Callback URL",
            "Client ID",
            "Client Secret",
            "Scope"
        ]
    );
    assert!(!app.has("auth-grant"));
    app.put("Discovery URL", DISCOVERY_URL, by);
    app.put("Client ID", "shop", by);
    app.choose("auth-token", 1, by);
    assert_eq!(
        app.value_of("discovery_url").as_deref(),
        Some(DISCOVERY_URL)
    );
    assert_eq!(app.value_of("client_id").as_deref(), Some("shop"));
    assert_eq!(app.value_of("token").as_deref(), Some("id_token"));
    app.push("auth-advanced", by);
    assert!(app.has("auth-sends_client_in_body"));
    assert!(app.has("auth-plain_challenge"));
}

#[gpui_kit::test]
fn an_openid_login_is_filled_by_mouse(cx: &mut TestAppContext) {
    fills_openid(cx, By::Mouse);
}

#[gpui_kit::test]
fn an_openid_login_is_filled_by_keyboard(cx: &mut TestAppContext) {
    fills_openid(cx, By::Keyboard);
}

fn gets_stops_renews_and_forgets(cx: &mut TestAppContext, by: By) {
    let (shop, server) = with_server(client_login());
    let mut app = open_login(&shop, cx);
    assert_eq!(app.said_of_the_token(), "No token yet");
    assert!(!app.has("auth-forget-token"));

    app.push("auth-get-token", by);
    assert_eq!(app.said_of_the_token(), "Asking for a token");
    assert_eq!(app.label("auth-get-token"), "Stop");
    wait(&mut app, "the login server gets it", |_| {
        server.got() == [TOKEN_URL]
    });
    shop.fakes.clock.advance_millis(1000);
    app.push("auth-get-token", by);
    assert_eq!(app.said_of_the_problem(), "Stopped. No new token.");
    assert_eq!(app.said_of_the_token(), "No token yet");
    assert_eq!(app.label("auth-get-token"), "Get new token");
    wait(&mut app, "the stop arrives", |_| {
        server.saw_a_stop(TOKEN_URL)
    });

    shop.fakes.clock.advance_millis(1000);
    app.push("auth-get-token", by);
    server.answer(TOKEN_URL, 200, GOOD_TOKEN);
    wait(&mut app, "the token is there", |app| app.holds_a_token());
    let said = app.said_of_the_token();
    assert!(
        said.starts_with("Got a token for dev. Valid until "),
        "{said}"
    );
    assert!(app.said_of_the_problem().is_empty());
    let written = format!("{:?} {:?} {:?}", app.page(), app.texts(), app.labels());
    assert!(!written.contains("made-up-token"), "{written}");

    shop.fakes.clock.advance_millis(1000);
    app.push("auth-get-token", by);
    server.answer(
        TOKEN_URL,
        400,
        r#"{"error":"invalid_client","error_description":"unknown shop"}"#,
    );
    wait(&mut app, "the login server refuses", |app| {
        !app.said_of_the_problem().is_empty()
    });
    assert_eq!(
        app.said_of_the_problem(),
        "The login server refused. invalid_client: unknown shop"
    );
    assert!(app.holds_a_token(), "the token of before stays");

    shop.fakes.clock.advance_millis(1000);
    let before = server.answered();
    app.push("auth-get-token", by);
    server.answer(TOKEN_URL, 200, GOOD_TOKEN);
    wait(&mut app, "the token is renewed", |app| {
        server.answered() > before && !app.is_getting()
    });
    assert!(app.said_of_the_problem().is_empty());

    app.send(Command::UseEnvironment(None));
    wait(&mut app, "the token is another one", |app| {
        app.said_of_the_token()
            .starts_with("The kept token was made for another")
    });
    app.send(Command::UseEnvironment(Some(dev())));
    wait(&mut app, "the token counts again", |app| {
        app.said_of_the_token().starts_with("Got a token for dev.")
    });

    app.push("auth-forget-token", by);
    wait(&mut app, "the token is gone", |app| {
        app.said_of_the_token() == "No token yet"
    });
    assert!(!app.has("auth-forget-token"));
}

#[gpui_kit::test]
fn a_token_is_got_stopped_renewed_and_forgotten_by_mouse(cx: &mut TestAppContext) {
    gets_stops_renews_and_forgets(cx, By::Mouse);
}

#[gpui_kit::test]
fn a_token_is_got_stopped_renewed_and_forgotten_by_keyboard(cx: &mut TestAppContext) {
    gets_stops_renews_and_forgets(cx, By::Keyboard);
}

#[gpui_kit::test]
fn a_browser_grant_that_gets_a_wrong_answer_says_why(cx: &mut TestAppContext) {
    let shop = shop(implicit_login());
    let mut app = open_login(&shop, cx);
    app.push("auth-get-token", By::Keyboard);
    wait(&mut app, "the login fails", |app| {
        !app.said_of_the_problem().is_empty()
    });
    assert_eq!(
        app.said_of_the_problem(),
        "The answer from the browser belongs to another login. Try again."
    );
    assert!(!app.holds_a_token());
}

#[gpui_kit::test]
fn a_login_with_a_field_missing_says_which(cx: &mut TestAppContext) {
    let shop = shop(login_of(&[
        ("type", "oauth2"),
        ("grant", "client_credentials"),
        ("client_id", "shop"),
    ]));
    let mut app = open_login(&shop, cx);
    app.push("auth-get-token", By::Mouse);
    wait(&mut app, "the login fails", |app| {
        !app.said_of_the_problem().is_empty()
    });
    assert_eq!(app.said_of_the_problem(), "Fill in Access Token URL first.");
}

#[gpui_kit::test]
fn an_openid_login_says_that_discovery_failed(cx: &mut TestAppContext) {
    let (shop, server) = with_server(login_of(&[
        ("type", "openid_connect"),
        ("discovery_url", DISCOVERY_URL),
        ("callback_url", "http://127.0.0.1:7473/callback"),
        ("client_id", "shop"),
    ]));
    let mut app = open_login(&shop, cx);
    app.push("auth-get-token", By::Mouse);
    assert_eq!(
        app.said_of_the_token(),
        "Waiting for you to sign in in the browser"
    );
    server.answer(DISCOVERY_URL, 404, "");
    wait(&mut app, "the login fails", |app| {
        !app.said_of_the_problem().is_empty()
    });
    assert_eq!(
        app.said_of_the_problem(),
        "The Discovery URL did not give a document Pirap can use."
    );
}

#[gpui_kit::test]
fn a_browser_login_that_is_waiting_says_so_and_offers_to_stop(cx: &mut TestAppContext) {
    let shop = shop(client_login());
    let mut app = open_login(&shop, cx);
    app.show("req-auth-token-waiting-browser");
    assert_eq!(
        app.said_of_the_token(),
        "Waiting for you to sign in in the browser"
    );
    assert_eq!(app.label("auth-get-token"), "Stop");
    assert!(!app.has("auth-forget-token"));
}

#[gpui_kit::test]
fn closing_the_tab_stops_a_token_that_is_being_got(cx: &mut TestAppContext) {
    let (shop, server) = with_server(client_login());
    let mut app = open_login(&shop, cx);
    app.push("auth-get-token", By::Mouse);
    wait(&mut app, "the login server gets it", |_| {
        server.got() == [TOKEN_URL]
    });
    app.press("cmd-w");
    wait(&mut app, "the stop arrives", |_| {
        server.saw_a_stop(TOKEN_URL)
    });
}

#[gpui_kit::test]
fn a_token_asked_for_before_a_switch_of_branch_stays_with_that_branch(cx: &mut TestAppContext) {
    let (shop, server) = with_server(client_login());
    let mut app = open_login(&shop, cx);
    app.push("auth-get-token", By::Mouse);
    wait(&mut app, "the login server gets it", |_| {
        server.got() == [TOKEN_URL]
    });
    shop.switch_git_to("feat/other");
    wait(&mut app, "the other branch waits for nothing", |app| {
        !app.is_getting()
    });
    assert!(!server.saw_a_stop(TOKEN_URL));
    shop.switch_git_to("main");
    wait(&mut app, "the branch still waits", |app| app.is_getting());
    server.answer(TOKEN_URL, 200, GOOD_TOKEN);
    wait(&mut app, "the token is there", |app| app.holds_a_token());
}
