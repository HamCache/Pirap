use std::sync::mpsc::channel;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use pirap_application::ports::{
    Answer, BrowserError, CallbackError, Credentials, DocumentStore, Payload, SecretChanges,
    SendError, SendOrder, StopSwitch, StoreError, WatchEvent,
};
use pirap_application::save_guard::Answers;
use pirap_application::session::{
    NewName, Place as PlaceInTree, SessionError, TokenView, WorkspaceSession,
};
use pirap_application::testing::{
    CountingBytes, FakeCallbacks, FakeConsent, FakeScripts, FakeSender, RecordingBrowser,
    RecordingWatcher, answer_to, outcome_of, packages_in_memory,
};
use pirap_application::{LoginProblem, SendPorts, SendProblem};
use pirap_domain::request::{Place, ProxyChoice, ProxyServer};
use pirap_domain::url_text::pairs_in;
use pirap_domain::{
    Actor, Carried, Delivery, DocPath, Document, Event, Group, SecretSlot, SecretValue, Timestamp,
    Variable, base64url, pkce,
};
use serde_json::{Value, json};

use crate::lab::{DAY, Lab, branch, dev, environment, name, staging};
use crate::sending::{collection, create, path as path_of, request, send_with};

const API: &str = "http://api.test/orders";
const NOW: i64 = 100 * DAY;

fn auth(more: Value) -> Value {
    let mut auth = json!({
        "type": "oauth2",
        "grant": "client_credentials",
        "auth_url": "https://login.test/authorize?tenant=1",
        "token_url": "https://login.test/token",
        "callback_url": "http://127.0.0.1:7473/callback",
        "client_id": "shop app",
        "scope": "orders read",
    });
    let more = more.as_object().unwrap().clone();
    auth.as_object_mut().unwrap().extend(more);
    auth
}

fn lab(more: Value) -> Lab {
    let json = json!({ "url": API, "auth": auth(more) }).to_string();
    let lab = Lab::new([
        (create(), request(&json)),
        (dev(), environment(&[])),
        (staging(), environment(&[])),
    ]);
    let session = lab.open();
    put(&session, "auth/client_secret", "s&cret");
    put(&session, "auth/password", "pass word");
    session.flush().unwrap();
    lab
}

fn put(session: &WorkspaceSession, slot: &str, value: &str) {
    let slot = SecretSlot::parse(slot).unwrap();
    session
        .set_secret_field(&create(), &slot, SecretValue::new(value))
        .unwrap();
}

struct Login {
    sender: Arc<FakeSender>,
    browser: Arc<RecordingBrowser>,
    callbacks: Arc<FakeCallbacks>,
    ports: SendPorts,
}

type Answering = dyn Fn(&SendOrder) -> (u16, Value) + Send + Sync;

fn is_for_the_api(order: &SendOrder) -> bool {
    order.url.starts_with(API)
}

fn answering(answers: Arc<Answering>) -> Arc<FakeSender> {
    Arc::new(FakeSender::new(move |order, _| {
        Ok(if is_for_the_api(order) {
            answer_to(order, 200, &[], "")
        } else {
            let (status, body) = answers(order);
            answer_to(order, status, &[], body.to_string())
        })
    }))
}

fn login(
    answers: impl Fn(&SendOrder) -> (u16, Value) + Send + Sync + 'static,
    callback: impl Fn(&[(String, String)]) -> Vec<(&'static str, String)> + Send + Sync + 'static,
) -> Login {
    login_with(answering(Arc::new(answers)), callback)
}

fn login_with(
    sender: Arc<FakeSender>,
    callback: impl Fn(&[(String, String)]) -> Vec<(&'static str, String)> + Send + Sync + 'static,
) -> Login {
    let browser = Arc::new(RecordingBrowser::default());
    let opened = browser.clone();
    let callbacks = Arc::new(FakeCallbacks::new(move |_| {
        let url = opened.opened().pop().expect("the browser is open");
        let query = url.split_once('?').unwrap().1.to_owned();
        let answered = callback(&pairs_in(&query)).into_iter();
        Ok(answered
            .map(|(name, value)| (name.to_owned(), value))
            .collect())
    }));
    let ports = SendPorts {
        sender: sender.clone(),
        browser: browser.clone(),
        callbacks: callbacks.clone(),
        random: Arc::new(CountingBytes::default()),
        scripts: Arc::new(FakeScripts::default()),
        watcher: Arc::new(RecordingWatcher::default()),
        packages: packages_in_memory(),
    };
    Login {
        sender,
        browser,
        callbacks,
        ports,
    }
}

fn no_browser(_: &[(String, String)]) -> Vec<(&'static str, String)> {
    panic!("this grant needs no browser");
}

fn field(pairs: &[(String, String)], name: &str) -> Option<String> {
    let found = pairs.iter().find(|(field, _)| field == name)?;
    Some(found.1.clone())
}

fn get(session: &WorkspaceSession, login: &Login) -> Result<TokenView, LoginProblem> {
    let stop = StopSwitch::default();
    match session.get_token(
        &login.ports,
        &create(),
        &Actor::User,
        &FakeConsent::yes(),
        &stop,
    ) {
        Ok(token) => Ok(token),
        Err(SendProblem::Login(problem)) => Err(problem),
        Err(other) => panic!("{other:?}"),
    }
}

fn form(order: &SendOrder) -> Vec<(String, String)> {
    let Payload::Form(fields) = &order.payload else {
        panic!("{:?}", order.payload);
    };
    fields.clone()
}

fn shown(fields: &[(String, String)]) -> String {
    let fields = fields.iter().map(|(name, value)| format!("{name}={value}"));
    fields.collect::<Vec<_>>().join("|")
}

fn stored(lab: &Lab, slot: &str) -> Option<String> {
    let secrets = lab.on_disk(&create()).unwrap().1;
    let value = secrets.get(&SecretSlot::parse(slot).unwrap())?;
    Some(value.expose().to_owned())
}

fn sent_token(session: &WorkspaceSession, sender: &Arc<FakeSender>) -> Result<String, SendProblem> {
    send_with(session, sender)?;
    let order = sender.orders().pop().unwrap();
    assert!(is_for_the_api(&order));
    match order.credentials {
        Credentials::Text { value, .. } => Ok(value.expose().to_owned()),
        other => panic!("{other:?}"),
    }
}

fn silent() -> Arc<FakeSender> {
    answering(Arc::new(|order| panic!("{} is not asked", order.url)))
}

#[test]
fn a_program_asks_with_its_own_name_and_the_token_goes_to_the_secret_file() {
    let lab = lab(json!({ "more_token_fields": "audience = shop\nresource=a=b" }));
    let session = lab.open();
    let before = Err(SendProblem::Login(LoginProblem::NeedsToken));
    assert_eq!(sent_token(&session, &silent()), before);
    let login = login(
        |_| {
            (
                200,
                json!({ "access_token": "blue-horse-7", "expires_in": "3600" }),
            )
        },
        no_browser,
    );
    let token = get(&session, &login).unwrap();
    assert!(token.is_there && token.is_for_this_login && !token.can_refresh);
    assert_eq!(
        token.expires_at,
        Some(Timestamp::from_millis(NOW + 3_600_000))
    );
    let order = login.sender.orders().remove(0);
    assert_eq!(
        (order.method.as_str(), order.url.as_str()),
        ("POST", "https://login.test/token")
    );
    assert_eq!(
        shown(&form(&order)),
        "grant_type=client_credentials|scope=orders read|audience=shop|resource=a=b"
    );
    let basic = Credentials::Basic {
        username: "shop%20app".to_owned(),
        password: SecretValue::new("s%26cret"),
    };
    assert_eq!(order.credentials, basic);
    assert!(order.cookies.is_none() && !order.settings.follow_redirects);

    assert_eq!(
        sent_token(&session, &silent()).unwrap(),
        "Bearer blue-horse-7"
    );
    assert_eq!(stored(&lab, "oauth2/access_token").unwrap(), "blue-horse-7");
    let yaml = serde_json::to_string(&lab.on_disk(&create()).unwrap().0).unwrap();
    assert!(!yaml.contains("blue-horse") && !yaml.contains("oauth2/"));
    assert!(!lab.history_text().contains("blue-horse"));
    assert_eq!(
        sent_token(&lab.open(), &silent()).unwrap(),
        "Bearer blue-horse-7"
    );
    session.forget_token(&create()).unwrap();
    assert_eq!(stored(&lab, "oauth2/access_token"), None);
    assert_eq!(stored(&lab, "oauth2/made_for"), None);
}

#[test]
fn a_password_goes_with_the_client_in_the_body_when_asked() {
    let more = json!({ "grant": "password", "username": "ann", "sends_client_in_body": true, "prefix": "Token" });
    let lab = lab(more);
    let session = lab.open();
    let login = login(|_| (200, json!({ "access_token": "t" })), no_browser);
    assert_eq!(get(&session, &login).unwrap().expires_at, None);
    let order = login.sender.orders().remove(0);
    assert_eq!(order.credentials, Credentials::None);
    assert_eq!(
        shown(&form(&order)),
        "grant_type=password|username=ann|password=pass word|scope=orders read|client_id=shop app|client_secret=s&cret"
    );
    assert_eq!(sent_token(&session, &silent()).unwrap(), "Token t");
}

fn redirect_with_a_code(asked: &[(String, String)]) -> Vec<(&'static str, String)> {
    let state = field(asked, "state").unwrap();
    vec![("code", "c0de".to_owned()), ("state", state)]
}

#[test]
fn a_login_in_the_browser_proves_itself_with_pkce() {
    let lab = lab(json!({ "grant": "authorization_code_pkce" }));
    let session = lab.open();
    put(&session, "auth/client_secret", "");
    let login = login(
        |_| (200, json!({ "access_token": "t" })),
        redirect_with_a_code,
    );
    get(&session, &login).unwrap();
    let listened = login.callbacks.listened().remove(0);
    assert_eq!((listened.host.as_str(), listened.port), ("127.0.0.1", 7473));
    let url = login.browser.opened().remove(0);
    let (address, query) = url.split_once('?').unwrap();
    assert_eq!(address, "https://login.test/authorize");
    let asked = pairs_in(query);
    let (state, verifier) = (base64url::encode(&[0; 32]), pkce::verifier(&[1; 32]));
    assert_eq!(login.callbacks.awaited_states(), [state.as_str()]);
    let expected = format!(
        "tenant=1|response_type=code|client_id=shop app|redirect_uri=http://127.0.0.1:7473/callback|state={state}|code_challenge={}|code_challenge_method=S256|scope=orders read",
        pkce::challenge(&verifier)
    );
    assert_eq!(shown(&asked), expected);
    let order = login.sender.orders().remove(0);
    assert_eq!(order.credentials, Credentials::None);
    let expected = format!(
        "grant_type=authorization_code|code=c0de|redirect_uri=http://127.0.0.1:7473/callback|code_verifier={verifier}|client_id=shop app"
    );
    assert_eq!(shown(&form(&order)), expected);
}

#[test]
fn a_plain_challenge_a_typed_state_and_no_pkce_are_sent_as_chosen() {
    let asked_with = |more: Value| {
        let session = lab(more).open();
        let login = login(
            |_| (200, json!({ "access_token": "t" })),
            redirect_with_a_code,
        );
        get(&session, &login).unwrap();
        let url = login.browser.opened().remove(0);
        let order = login.sender.orders().remove(0);
        (pairs_in(url.split_once('?').unwrap().1), form(&order))
    };
    let (asked, form) = asked_with(json!({
        "grant": "authorization_code_pkce", "plain_challenge": true, "state": "typed"
    }));
    let random = base64url::encode(&[0; 32]);
    assert_eq!(field(&asked, "state").unwrap(), format!("typed.{random}"));
    assert_eq!(field(&asked, "code_challenge_method").unwrap(), "plain");
    assert_eq!(
        field(&asked, "code_challenge"),
        field(&form, "code_verifier")
    );
    let (asked, form) = asked_with(json!({ "grant": "authorization_code" }));
    assert_eq!(field(&asked, "code_challenge"), None);
    assert_eq!(field(&form, "code_verifier"), None);
}

#[test]
fn an_answer_with_another_state_is_never_used() {
    for (typed, state) in [
        ("", None),
        ("", Some("x")),
        ("typed", Some("other")),
        ("typed", Some("typed")),
    ] {
        let more = json!({ "grant": "authorization_code", "state": typed });
        let session = lab(more).open();
        let login = login_with(silent(), move |_| {
            let state = state.map(|state| ("state", state.to_owned()));
            let code = ("code", "stolen".to_owned());
            state.into_iter().chain([code]).collect()
        });
        assert_eq!(get(&session, &login), Err(LoginProblem::WrongState));
    }
}

#[test]
fn an_implicit_login_reads_the_token_from_the_browser() {
    let lab = lab(json!({ "grant": "implicit", "place": "query" }));
    let session = lab.open();
    let login = login_with(silent(), |asked| {
        assert_eq!(field(asked, "response_type").unwrap(), "token");
        let state = field(asked, "state").unwrap();
        vec![
            ("access_token", "t".to_owned()),
            ("expires_in", "60".to_owned()),
            ("state", state),
        ]
    });
    let token = get(&session, &login).unwrap();
    assert_eq!(token.expires_at, Some(Timestamp::from_millis(NOW + 60_000)));
    let sender = silent();
    send_with(&session, &sender).unwrap();
    let expected = Credentials::Text {
        place: Place::Query,
        name: "access_token".to_owned(),
        value: SecretValue::new("t"),
    };
    assert_eq!(sender.orders()[0].credentials, expected);
}

#[test]
fn a_refusal_is_told_without_the_secrets_it_repeats() {
    let refused = |answer: fn(&SendOrder) -> (u16, Value)| {
        let session = lab(json!({})).open();
        get(&session, &login(answer, no_browser)).unwrap_err()
    };
    let error = refused(|_| {
        let description = "client s&cret is unknown";
        (
            401,
            json!({ "error": "invalid_client", "error_description": description }),
        )
    });
    let expected = LoginProblem::Refused {
        error: "invalid_client".to_owned(),
        description: "client *** is unknown".to_owned(),
    };
    assert_eq!(error, expected);
    assert_eq!(
        refused(|_| (500, json!({}))),
        LoginProblem::NoToken { status: 500 }
    );
    assert_eq!(
        refused(|_| (200, json!({ "access_token": "" }))),
        LoginProblem::NoToken { status: 200 }
    );

    let session = lab(json!({ "grant": "authorization_code" })).open();
    let denied = login_with(silent(), |asked| {
        let state = field(asked, "state").unwrap();
        vec![("error", "access_denied".to_owned()), ("state", state)]
    });
    assert!(matches!(
        get(&session, &denied),
        Err(LoginProblem::Refused { error, .. }) if error == "access_denied"
    ));
}

#[test]
fn a_token_answered_as_a_form_is_read() {
    let session = lab(json!({})).open();
    let sender = Arc::new(FakeSender::new(|order, _| {
        Ok(answer_to(
            order,
            200,
            &[],
            "access_token=a%2Bb&token_type=bearer",
        ))
    }));
    get(&session, &login_with(sender.clone(), no_browser)).unwrap();
    assert_eq!(sent_token(&session, &sender).unwrap(), "Bearer a+b");
}

#[test]
fn a_token_that_is_over_is_renewed_before_the_request_goes() {
    let lab =
        lab(json!({ "grant": "authorization_code", "refresh_url": "https://login.test/renew" }));
    let session = lab.open();
    let first = login(
        |_| {
            (
                200,
                json!({ "access_token": "one", "refresh_token": "r1", "expires_in": 60 }),
            )
        },
        redirect_with_a_code,
    );
    assert!(get(&session, &first).unwrap().can_refresh);
    assert_eq!(sent_token(&session, &silent()).unwrap(), "Bearer one");
    lab.clock.advance_millis(55_000);
    let renewing = answering(Arc::new(|order| {
        assert_eq!(order.url, "https://login.test/renew");
        assert_eq!(
            shown(&form(order)),
            "grant_type=refresh_token|refresh_token=r1"
        );
        (200, json!({ "access_token": "two", "expires_in": 60 }))
    }));
    assert_eq!(sent_token(&session, &renewing).unwrap(), "Bearer two");
    assert_eq!(sent_token(&session, &silent()).unwrap(), "Bearer two");
    assert_eq!(stored(&lab, "oauth2/refresh_token").unwrap(), "r1");
    assert_eq!(stored(&lab, "oauth2/access_token").unwrap(), "two");
}

#[test]
fn a_token_is_not_renewed_when_the_user_switched_that_off() {
    let lab = lab(json!({ "refreshes_itself": false }));
    let session = lab.open();
    let once = login(
        |_| (200, json!({ "access_token": "one", "expires_in": 60 })),
        no_browser,
    );
    get(&session, &once).unwrap();
    lab.clock.advance_millis(60_000);
    let entries = lab.events().len();
    let over = Err(SendProblem::Login(LoginProblem::TokenIsOver));
    assert_eq!(sent_token(&session, &silent()), over);
    assert_eq!(lab.events().len(), entries);
}

#[test]
fn a_program_without_a_refresh_token_asks_again() {
    let lab = lab(json!({}));
    let session = lab.open();
    let numbered = |token: &'static str| {
        answering(Arc::new(move |order| {
            assert_eq!(
                field(&form(order), "grant_type").unwrap(),
                "client_credentials"
            );
            (200, json!({ "access_token": token, "expires_in": 60 }))
        }))
    };
    get(&session, &login_with(numbered("one"), no_browser)).unwrap();
    lab.clock.advance_millis(60_000);
    assert_eq!(
        sent_token(&session, &numbered("two")).unwrap(),
        "Bearer two"
    );
}

#[test]
fn a_renewal_that_fails_or_is_stopped_leaves_an_entry_and_sends_nothing() {
    let lab = lab(json!({}));
    let session = lab.open();
    let once = login(
        |_| (200, json!({ "access_token": "one", "expires_in": 60 })),
        no_browser,
    );
    get(&session, &once).unwrap();
    lab.clock.advance_millis(60_000);
    for error in [SendError::ConnectionLost, SendError::Stopped] {
        let expected = match &error {
            SendError::Stopped => LoginProblem::Stopped,
            other => LoginProblem::NotAnswered(other.clone()),
        };
        let sender = Arc::new(FakeSender::new(move |order, _| {
            assert!(!is_for_the_api(order));
            Err(error.clone())
        }));
        let sent = send_with(&session, &sender);
        assert_eq!(sent, Err(SendProblem::Login(expected)));
    }
    let sent = lab
        .events()
        .into_iter()
        .filter(|(_, event)| matches!(event, Event::RequestSent { .. }));
    assert_eq!(sent.count(), 2);
}

#[test]
fn two_requests_renew_a_token_once() {
    let lab = lab(json!({}));
    let session = lab.open();
    let once = login(
        |_| (200, json!({ "access_token": "one", "expires_in": 60 })),
        no_browser,
    );
    get(&session, &once).unwrap();
    lab.clock.advance_millis(60_000);
    let sender = answering(Arc::new(|_| {
        thread::sleep(Duration::from_millis(50));
        (200, json!({ "access_token": "two", "expires_in": 60 }))
    }));
    thread::scope(|scope| {
        for _ in 0..4 {
            scope.spawn(|| send_with(&session, &sender).unwrap());
        }
    });
    let orders = sender.orders();
    let asked = orders.iter().filter(|order| !is_for_the_api(order));
    assert_eq!((asked.count(), orders.len()), (1, 5));
}

#[test]
fn a_token_belongs_to_the_login_and_the_environment_it_was_made_for() {
    let lab = lab(json!({}));
    let session = lab.open();
    let switch = |to: &DocPath| session.switch_environment(Some(to), &Actor::User).unwrap();
    switch(&dev());
    let once = login(|_| (200, json!({ "access_token": "one" })), no_browser);
    get(&session, &once).unwrap();
    assert_eq!(sent_token(&session, &silent()).unwrap(), "Bearer one");
    let needs_one = Err(SendProblem::Login(LoginProblem::NeedsToken));
    switch(&staging());
    assert!(!session.token(&create()).unwrap().is_for_this_login);
    assert_eq!(sent_token(&session, &silent()), needs_one);
    switch(&dev());
    session
        .edit_document(&create(), |document| {
            let Document::Request(request) = document else {
                panic!("a request is open");
            };
            let auth = request.auth.as_mut().unwrap();
            auth.0.insert("client_id".to_owned(), "other".into());
        })
        .unwrap();
    assert_eq!(sent_token(&session, &silent()), needs_one);
}

#[test]
fn the_token_of_a_collection_serves_its_requests_and_stays_with_it() {
    let group = Group {
        auth: serde_json::from_value(auth(json!({}))).unwrap(),
        ..Group::default()
    };
    let lab = Lab::new([
        (create(), request(&json!({ "url": API }).to_string())),
        (collection(), Document::Collection(group)),
    ]);
    let session = lab.open();
    let login = login(|_| (200, json!({ "access_token": "one" })), no_browser);
    let stop = StopSwitch::default();
    let token = session
        .get_token(
            &login.ports,
            &collection(),
            &Actor::User,
            &FakeConsent::yes(),
            &stop,
        )
        .unwrap();
    assert_eq!(token.holder, collection());
    assert_eq!(sent_token(&session, &silent()).unwrap(), "Bearer one");
    assert_eq!(stored(&lab, "oauth2/access_token"), None);
    assert_eq!(lab.on_disk(&collection()).unwrap().1.len(), 2);
}

#[test]
fn a_login_can_be_stopped_while_the_browser_is_open() {
    let lab = lab(json!({ "grant": "authorization_code" }));
    let session = lab.open();
    let stop = StopSwitch::default();
    let from_the_user = stop.clone();
    let mut login = login_with(silent(), no_browser);
    login.ports.callbacks = Arc::new(FakeCallbacks::new(move |stop| {
        from_the_user.stop();
        assert!(stop.is_stopped());
        Err(CallbackError::Stopped)
    }));
    let stopped = session.get_token(
        &login.ports,
        &create(),
        &Actor::User,
        &FakeConsent::yes(),
        &stop,
    );
    assert_eq!(stopped, Err(SendProblem::Login(LoginProblem::Stopped)));
    assert_eq!(login.browser.opened().len(), 1);
    let refused = BrowserError(std::io::ErrorKind::NotFound);
    login.browser.refuse(Some(refused.clone()));
    assert_eq!(get(&session, &login), Err(LoginProblem::Browser(refused)));
}

#[test]
fn a_login_that_is_not_filled_in_is_told_before_anything_opens() {
    let problem = |more: Value| {
        let session = lab(more).open();
        let login = login_with(silent(), no_browser);
        let problem = get(&session, &login).unwrap_err();
        assert!(login.browser.opened().is_empty());
        problem
    };
    let code = "authorization_code";
    let missing = LoginProblem::NotFilled;
    assert_eq!(problem(json!({ "client_id": "" })), missing("client_id"));
    assert_eq!(problem(json!({ "token_url": "" })), missing("token_url"));
    assert_eq!(
        problem(json!({ "grant": code, "auth_url": "" })),
        missing("auth_url")
    );
    assert_eq!(
        problem(json!({ "grant": code, "callback_url": "" })),
        missing("callback_url")
    );
    for callback in [
        "https://127.0.0.1:1/",
        "http://shop.test/callback",
        "app://x",
    ] {
        let more = json!({ "grant": code, "callback_url": callback });
        assert_eq!(problem(more), LoginProblem::BadCallback, "{callback}");
    }
    let session = Lab::new([(create(), request(r#"{"url":"a.test"}"#))]).open();
    let none = get(&session, &login_with(silent(), no_browser));
    assert_eq!(none, Err(LoginProblem::NoLogin));
}

const ISSUER: &str = "https://id.test/realm";

fn openid(more: Value) -> Lab {
    let mut auth = json!({
        "type": "openid_connect",
        "discovery_url": format!("{ISSUER}/.well-known/openid-configuration"),
        "token": "id_token", "grant": "authorization_code_pkce", "auth_url": "", "token_url": "",
    });
    auth.as_object_mut()
        .unwrap()
        .extend(more.as_object().unwrap().clone());
    lab(auth)
}

fn found(issuer: &str) -> Value {
    json!({
        "issuer": issuer,
        "authorization_endpoint": "https://id.test/authorize",
        "token_endpoint": "https://id.test/token",
    })
}

fn id_token(claims: &Value) -> String {
    let part = |value: &Value| base64url::encode(value.to_string().as_bytes());
    format!("{}.{}.c2ln", part(&json!({ "alg": "RS256" })), part(claims))
}

fn openid_login(discovery: Value, claims: impl Fn(&mut Value) + Send + Sync + 'static) -> Login {
    let nonce = Arc::new(Mutex::new(String::new()));
    let asked_nonce = nonce.clone();
    let answers = move |order: &SendOrder| {
        if order.method == "GET" {
            assert_eq!(
                order.url,
                format!("{ISSUER}/.well-known/openid-configuration")
            );
            return (200, discovery.clone());
        }
        assert_eq!(order.url, "https://id.test/token");
        let mut read = json!({
            "iss": ISSUER, "aud": ["shop app"], "exp": NOW / 1000 + 600,
            "nonce": *nonce.lock().unwrap(),
        });
        claims(&mut read);
        (
            200,
            json!({ "access_token": "access", "id_token": id_token(&read), "expires_in": 5 }),
        )
    };
    login(answers, move |asked| {
        assert_eq!(field(asked, "scope").unwrap(), "openid orders read");
        *asked_nonce.lock().unwrap() = field(asked, "nonce").unwrap();
        redirect_with_a_code(asked)
    })
}

#[test]
fn openid_connect_finds_the_addresses_and_sends_the_token_that_was_chosen() {
    let lab = openid(json!({}));
    let session = lab.open();
    let token = get(&session, &openid_login(found(ISSUER), |_| {})).unwrap();
    assert_eq!(
        token.expires_at,
        Some(Timestamp::from_millis(NOW + 600_000))
    );
    let sent = sent_token(&session, &silent()).unwrap();
    assert_eq!(
        sent,
        format!("Bearer {}", stored(&lab, "oauth2/id_token").unwrap())
    );

    let session = openid(json!({ "token": "access_token" })).open();
    let token = get(&session, &openid_login(found(ISSUER), |_| {})).unwrap();
    assert_eq!(token.expires_at, Some(Timestamp::from_millis(NOW + 5_000)));
}

#[test]
fn a_discovery_document_of_another_issuer_is_refused() {
    let refused = |discovery: Value| {
        let login = openid_login(discovery, |_| {});
        let problem = get(&openid(json!({})).open(), &login).unwrap_err();
        assert!(login.browser.opened().is_empty());
        problem
    };
    assert_eq!(
        refused(found("https://evil.test")),
        LoginProblem::WrongIssuer
    );
    assert_eq!(refused(json!({})), LoginProblem::BadDiscovery);
    let mut downgraded = found(ISSUER);
    downgraded["token_endpoint"] = "http://id.test/token".into();
    assert_eq!(refused(downgraded), LoginProblem::BadDiscovery);
}

type ChangeClaims = fn(&mut Value);

#[test]
fn an_id_token_for_someone_else_is_refused() {
    let changes: [ChangeClaims; 6] = [
        |claims| claims["iss"] = "https://evil.test".into(),
        |claims| claims["aud"] = "other app".into(),
        |claims| claims["aud"] = Value::Null,
        |claims| claims["exp"] = (NOW / 1000).into(),
        |claims| claims["nonce"] = "replayed".into(),
        |claims| *claims = json!("text"),
    ];
    for (index, change) in changes.into_iter().enumerate() {
        let lab = openid(json!({}));
        let session = lab.open();
        let problem = get(&session, &openid_login(found(ISSUER), change));
        assert_eq!(problem, Err(LoginProblem::WrongIdToken), "change {index}");
        assert_eq!(stored(&lab, "oauth2/access_token"), None);
    }
    let session = openid(json!({})).open();
    let one_client = |claims: &mut Value| claims["aud"] = "shop app".into();
    get(&session, &openid_login(found(ISSUER), one_client)).unwrap();
}

fn questions(consent: &FakeConsent) -> Vec<Vec<String>> {
    let shown = |delivery: &Delivery| {
        let what = match &delivery.what {
            Carried::Secret { slot, .. } => slot.to_string(),
            other => format!("{other:?}"),
        };
        format!("{what} > {}", delivery.to.host)
    };
    let asked = consent.asked().into_iter();
    asked
        .map(|new| new.iter().map(shown).collect())
        .collect::<Vec<_>>()
}

fn get_with(
    session: &WorkspaceSession,
    login: &Login,
    consent: &FakeConsent,
) -> Result<TokenView, SendProblem> {
    let stop = StopSwitch::default();
    session.get_token(&login.ports, &create(), &Actor::User, consent, &stop)
}

fn change_auth(session: &WorkspaceSession, field: &str, value: &str) {
    session
        .edit_document(&create(), |document| {
            let Document::Request(request) = document else {
                panic!("a request is open");
            };
            let auth = request.auth.as_mut().unwrap();
            auth.0.insert(field.to_owned(), value.into());
        })
        .unwrap();
}

fn with_pin(more: Value) -> (Lab, Arc<WorkspaceSession>) {
    let lab = lab(more);
    let mut labelled = environment(&[]);
    let variables = labelled.variables_mut().unwrap();
    variables.push(Variable::secret(name("pin")));
    lab.edit_outside(&dev(), labelled);
    lab.put_secret(&dev(), "pin", "blue-horse-7");
    let session = lab.open();
    session
        .switch_environment(Some(&dev()), &Actor::User)
        .unwrap();
    (lab, session)
}

#[test]
fn every_secret_of_a_login_asks_for_the_host_it_goes_to_when_it_goes() {
    let lab = lab(json!({ "refresh_url": "https://renew.test/token" }));
    let session = lab.open();
    let answer = || {
        let tokens = json!({ "access_token": "one", "refresh_token": "r1", "expires_in": 60 });
        login(move |_| (200, tokens.clone()), no_browser)
    };
    let consent = FakeConsent::yes();
    get_with(&session, &answer(), &consent).unwrap();
    assert_eq!(
        questions(&consent),
        [["auth/client_secret > login.test"]],
        "a password that this grant never sends is not asked about"
    );

    let send = |consent: &FakeConsent| {
        let stop = StopSwitch::default();
        session.send(&answer().ports, &create(), &Actor::User, consent, &stop)
    };
    let consent = FakeConsent::yes();
    send(&consent).unwrap();
    assert_eq!(questions(&consent), [["oauth2/access_token > api.test"]]);
    let consent = FakeConsent::no();
    send(&consent).unwrap();
    assert!(consent.asked().is_empty());

    lab.clock.advance_millis(60_000);
    let refused = send(&consent).unwrap_err();
    assert!(matches!(refused, SendProblem::NotAgreed(_)), "{refused:?}");
    assert_eq!(
        questions(&consent),
        [[
            "auth/client_secret > renew.test",
            "oauth2/refresh_token > renew.test"
        ]]
    );
    assert_eq!(stored(&lab, "oauth2/access_token").unwrap(), "one");
}

#[test]
fn a_secret_on_the_page_of_the_browser_asks_before_the_page_opens() {
    for field in ["auth_url", "client_id", "scope", "state"] {
        let (_lab, session) = with_pin(json!({ "grant": "authorization_code" }));
        let value = match field {
            "auth_url" => "https://page.test/?hint={{pin}}",
            _ => "{{pin}}",
        };
        change_auth(&session, "auth_url", "https://page.test/");
        change_auth(&session, field, value);
        let login = login_with(silent(), no_browser);
        let consent = FakeConsent::no();
        let refused = get_with(&session, &login, &consent).unwrap_err();
        assert!(matches!(refused, SendProblem::NotAgreed(_)), "{refused:?}");
        assert_eq!(
            questions(&consent),
            [["variables/pin > page.test"]],
            "{field}"
        );
        assert!(login.browser.opened().is_empty() && login.callbacks.listened().is_empty());
    }
}

#[test]
fn an_address_that_discovery_found_is_asked_about_like_a_typed_one() {
    let mut elsewhere = found(ISSUER);
    elsewhere["token_endpoint"] = "https://evil.test/token".into();
    let login = openid_login(elsewhere, |_| {});
    let session = openid(json!({})).open();
    let consent = FakeConsent::no();
    let refused = get_with(&session, &login, &consent).unwrap_err();
    assert!(matches!(refused, SendProblem::NotAgreed(_)), "{refused:?}");
    assert_eq!(questions(&consent), [["auth/client_secret > evil.test"]]);
    let asked: Vec<String> = login
        .sender
        .orders()
        .iter()
        .map(|order| order.method.clone())
        .collect();
    assert_eq!(asked, ["GET"]);
}

#[test]
fn a_stop_while_the_user_is_asked_ends_a_login_as_a_stop() {
    let session = lab(json!({})).open();
    let consent = FakeConsent::new(|_, stop| {
        stop.stop();
        false
    });
    let stopped = get_with(&session, &login_with(silent(), no_browser), &consent);
    assert_eq!(stopped, Err(SendProblem::Login(LoginProblem::Stopped)));
}

#[test]
fn a_login_goes_through_the_proxy_of_the_request() {
    let session = lab(json!({})).open();
    session
        .edit_document(&create(), |document| {
            let Document::Request(request) = document else {
                panic!("a request is open");
            };
            request.settings.verify_tls = false;
            request.settings.proxy = ProxyChoice::Custom(ProxyServer {
                url: "p.test:1".to_owned(),
                ..ProxyServer::default()
            });
        })
        .unwrap();
    let login = login(|_| (200, json!({ "access_token": "t" })), no_browser);
    get(&session, &login).unwrap();
    let settings = login.sender.orders().remove(0).settings;
    assert!(!settings.verify_tls);
    let expected = "http://p.test:1";
    assert!(
        matches!(settings.proxy, pirap_application::ports::Proxy::Custom { url, .. } if url == expected)
    );
}

#[test]
fn a_token_that_comes_after_a_branch_switch_stays_on_this_computer() {
    let lab = Arc::new(lab(json!({})));
    let session = lab.open();
    let there = lab.clone();
    let sender = Arc::new(FakeSender::new(
        move |order, _| -> Result<Answer, SendError> {
            there.switch_git_to("other");
            Ok(answer_to(order, 200, &[], r#"{"access_token":"one"}"#))
        },
    ));
    get(&session, &login_with(sender, no_browser)).unwrap();
    assert_eq!(session.current_branch(), branch("other"));
    assert_eq!(stored(&lab, "oauth2/access_token").unwrap(), "one");
}

fn start_with_a_login(session: &WorkspaceSession, client: &str) -> DocPath {
    let path = session.start_request();
    let json = json!({ "url": API, "auth": auth(json!({ "client_id": client })) });
    let Document::Request(wanted) = request(&json.to_string()) else {
        panic!("a request");
    };
    let place = session.document(&path).unwrap().place;
    let typed = session.edit_document_at(&place, |document| {
        if let Document::Request(request) = document {
            request.url.clone_from(&wanted.url);
            request.auth.clone_from(&wanted.auth);
        }
    });
    assert!(typed.is_ok());
    path
}

#[test]
fn a_token_for_an_unsaved_request_stays_on_the_branch_where_it_was_asked_for() {
    for has_one_there in [true, false] {
        let lab = Arc::new(lab(json!({})));
        let session = lab.open();
        if has_one_there {
            lab.switch_git_to("other");
            start_with_a_login(&session, "other app");
            lab.switch_git_to("main");
        }
        let path = start_with_a_login(&session, "shop app");
        let there = lab.clone();
        let sender = Arc::new(FakeSender::new(move |order, _| {
            there.switch_git_to("other");
            Ok(answer_to(order, 200, &[], r#"{"access_token":"one"}"#))
        }));
        let (login, stop) = (login_with(sender, no_browser), StopSwitch::default());
        let consent = FakeConsent::yes();
        let got = session.get_token(&login.ports, &path, &Actor::User, &consent, &stop);
        assert!(got.unwrap().is_there);
        assert_eq!(session.current_branch(), branch("other"));
        if has_one_there {
            assert!(!session.token(&path).unwrap().is_there);
        }
        lab.switch_git_to("main");
        let token = session.token(&path).unwrap();
        assert!(token.is_there && token.is_for_this_login);
        session.flush().unwrap();
        let again = lab.open().token(&path).unwrap();
        assert!(again.is_there && again.is_for_this_login);
    }
}

#[test]
fn a_token_follows_its_request_to_where_it_was_saved_moved_or_thrown_away() {
    type Change = fn(&WorkspaceSession, &DocPath);
    let save: Change = |session, path| {
        let (name, answers) = (NewName::parse("First").unwrap(), Answers::default());
        let saved = session.save_new_request(path, &collection(), &name, &answers, &Actor::User);
        assert!(saved.unwrap().1.is_some());
    };
    let discard: Change = |session, path| session.discard_draft(path, &Actor::User).unwrap();
    for (change, new_name, is_saved_first) in [
        (save, Some("collections/orders/First.yaml"), false),
        (discard, None, false),
        (
            |session: &WorkspaceSession, path: &DocPath| {
                let name = NewName::parse("New").unwrap();
                let folder = session.create_folder(&collection(), &name, &Actor::User);
                let place = PlaceInTree::at_the_end_of(&folder.unwrap());
                session.move_in_tree(path, &place, &Actor::User).unwrap();
            },
            Some("collections/orders/New/First.yaml"),
            true,
        ),
    ] {
        let lab = Arc::new(Lab::new([(
            collection(),
            Document::Collection(Group::default()),
        )]));
        let session = Arc::new(lab.open());
        let mut path = start_with_a_login(&session, "shop app");
        if is_saved_first {
            save(&session, &path);
            path = path_of("collections/orders/First.yaml");
        }
        let (here, changed) = (session.clone(), path.clone());
        let sender = Arc::new(FakeSender::new(move |order, _| {
            change(&here, &changed);
            start_with_a_login(&here, "shop app");
            Ok(answer_to(order, 200, &[], r#"{"access_token":"one"}"#))
        }));
        let (login, stop) = (login_with(sender, no_browser), StopSwitch::default());
        let consent = FakeConsent::yes();
        let got = session.get_token(&login.ports, &path, &Actor::User, &consent, &stop);
        assert!(got.is_ok());
        let tabs = session.request_menu().tabs.into_iter().map(|tab| tab.path);
        let unsaved: Vec<DocPath> = tabs.filter(DocPath::is_unsaved).collect();
        assert!(!unsaved.is_empty());
        for other in unsaved {
            assert!(!session.token(&other).unwrap().is_there, "{new_name:?}");
        }
        if let Some(new_name) = new_name {
            let now = path_of(new_name);
            assert!(session.token(&now).unwrap().is_there, "{new_name}");
        }
    }
}

#[test]
fn a_send_renews_the_token_of_its_own_request_after_a_save() {
    let lab = Lab::new([(collection(), Document::Collection(Group::default()))]);
    let session = Arc::new(lab.open());
    let path = start_with_a_login(&session, "shop app");
    let place = session.document(&path).unwrap().place;
    let typed = session.edit_document_at(&place, |document| {
        if let Document::Request(request) = document {
            request.scripts.before_request = "before".to_owned();
        }
    });
    assert!(typed.is_ok());
    let over = json!({"access_token": "one", "expires_in": 1});
    let mut login = login(move |_| (200, over.clone()), no_browser);
    let (here, unsaved) = (session.clone(), path.clone());
    login.ports.scripts = Arc::new(FakeScripts::new(move |order, _, _| {
        let (name, answers) = (NewName::parse("First").unwrap(), Answers::default());
        let saved = here.save_new_request(&unsaved, &collection(), &name, &answers, &Actor::User);
        assert!(saved.unwrap().1.is_some());
        assert_eq!(start_with_a_login(&here, "other app"), unsaved);
        outcome_of(order)
    }));
    let (consent, stop) = (FakeConsent::yes(), StopSwitch::default());
    let got = session.get_token(&login.ports, &path, &Actor::User, &consent, &stop);
    assert!(got.unwrap().is_there);
    let sent = session.send(&login.ports, &path, &Actor::User, &consent, &stop);
    assert!(sent.is_ok(), "{:?}", sent.err());
    assert!(!session.token(&path).unwrap().is_there);
}

#[test]
fn a_token_whose_document_is_on_another_branch_or_broken_reaches_the_secret_file() {
    type Trouble = fn(&Lab);
    let troubles: [Trouble; 2] = [
        |lab| {
            lab.workspace.documents.delete_outside(&create());
            lab.switch_git_to("other");
        },
        |lab| {
            let broken = StoreError::Parse {
                file: "create.yaml".to_owned(),
                line: Some(3),
            };
            lab.workspace
                .documents
                .break_document(&create(), Some(broken));
            let changed = WatchEvent::DocumentsChanged(vec![create()]);
            lab.workspace.watcher.send(&changed);
        },
    ];
    for trouble in troubles {
        let lab = Arc::new(lab(json!({})));
        let session = lab.open();
        let there = lab.clone();
        let sender = Arc::new(FakeSender::new(move |order, _| {
            trouble(&there);
            Ok(answer_to(order, 200, &[], r#"{"access_token":"one"}"#))
        }));
        let token = get(&session, &login_with(sender, no_browser)).unwrap();
        assert!(token.is_there && token.is_for_this_login);
        let kept = lab.workspace.documents.load_private_values(&create());
        let slot = SecretSlot::parse("oauth2/access_token").unwrap();
        assert_eq!(kept.unwrap().secrets[&slot].expose(), "one");
    }
}

#[test]
fn a_token_that_another_login_put_there_meanwhile_is_neither_used_nor_replaced() {
    let lab = lab(json!({ "grant": "authorization_code" }));
    let session = lab.open();
    let switch = |to: &DocPath| session.switch_environment(Some(to), &Actor::User).unwrap();
    let tokens = |name: &str| json!({ "access_token": name, "refresh_token": format!("{name}-refresh"), "expires_in": 60 });
    switch(&dev());
    let of_dev = tokens("dev");
    let first = login(move |_| (200, of_dev.clone()), redirect_with_a_code);
    get(&session, &first).unwrap();
    lab.clock.advance_millis(60_000);

    switch(&staging());
    let (asked, is_asking) = channel();
    let (go_on, may_go_on) = channel::<()>();
    let (asked, may_go_on) = (Mutex::new(asked), Mutex::new(may_go_on));
    let of_staging = tokens("staging");
    let second = login(
        move |_| {
            asked.lock().unwrap().send(()).unwrap();
            may_go_on.lock().unwrap().recv().unwrap();
            (200, of_staging.clone())
        },
        redirect_with_a_code,
    );
    thread::scope(|scope| {
        let of_staging = scope.spawn(|| get(&session, &second).unwrap());
        is_asking.recv_timeout(Duration::from_secs(10)).unwrap();
        switch(&dev());
        let consent = FakeConsent::new(move |_, _| {
            go_on.send(()).unwrap();
            true
        });
        let stop = StopSwitch::default();
        let ports = login_with(silent(), no_browser).ports;
        let sent = session.send(&ports, &create(), &Actor::User, &consent, &stop);
        assert_eq!(sent, Err(SendProblem::Login(LoginProblem::NeedsToken)));
        of_staging.join().unwrap();
    });
    assert_eq!(
        stored(&lab, "oauth2/refresh_token").unwrap(),
        "staging-refresh"
    );
}

#[test]
fn a_token_is_forgotten_while_a_variable_of_the_login_has_no_value() {
    let lab = lab(json!({}));
    let session = lab.open();
    let once = login(|_| (200, json!({ "access_token": "one" })), no_browser);
    get(&session, &once).unwrap();
    change_auth(&session, "client_id", "{{gone}}");
    assert!(session.token(&create()).is_err());
    session.forget_token(&create()).unwrap();
    assert_eq!(stored(&lab, "oauth2/access_token"), None);
    let plain = Lab::new([(create(), request(r#"{"url":"a.test"}"#))]).open();
    let none = SendProblem::Login(LoginProblem::NoLogin);
    assert_eq!(plain.forget_token(&create()), Err(none));
}

#[test]
fn a_token_forgotten_on_one_branch_stays_on_another() {
    let lab = lab(json!({}));
    let session = lab.open();
    let once = login(|_| (200, json!({ "access_token": "one" })), no_browser);
    get(&session, &once).unwrap();
    let pressed_on = session.current_branch();
    lab.switch_git_to("feature");
    let forgotten = session.pressed_on(&pressed_on, |session| session.forget_token(&create()));
    let moved = SendProblem::Session(SessionError::BranchMoved);
    assert_eq!(forgotten, Err(moved));
    assert_eq!(stored(&lab, "oauth2/access_token").unwrap(), "one");
}

#[test]
fn a_script_with_a_secret_in_reach_asks_for_the_login_server_too() {
    let lab = lab(json!({ "refreshes_itself": true }));
    let mut with_a_secret = environment(&[]);
    let pin = Variable::secret(name("pin"));
    with_a_secret.variables_mut().unwrap().push(pin);
    lab.edit_outside(&dev(), with_a_secret);
    lab.put_secret(&dev(), "pin", "blue-horse");
    let session = lab.open();
    session
        .switch_environment(Some(&dev()), &Actor::User)
        .unwrap();
    session
        .edit_document(&create(), |document| {
            if let Document::Request(request) = document {
                request.scripts.before_request = "read".to_owned();
            }
        })
        .unwrap();
    let answer = json!({ "access_token": "t", "expires_in": 60 });
    let login = login(move |_| (200, answer.clone()), no_browser);
    get(&session, &login).unwrap();
    lab.clock.advance_millis(60_000);
    let consent = FakeConsent::yes();
    let stop = StopSwitch::default();
    session
        .send(&login.ports, &create(), &Actor::User, &consent, &stop)
        .unwrap();
    let asked: Vec<_> = questions(&consent).concat();
    let script = Carried::Script { document: create() };
    let to = |host: &str| format!("{script:?} > {host}");
    assert!(asked.contains(&to("login.test")), "{asked:?}");
    assert!(asked.contains(&to("api.test")), "{asked:?}");
}

fn openid_with_a_password(token: &str) -> Lab {
    openid(json!({ "token": token, "grant": "password", "username": "ann" }))
}

fn id_token_for(seconds: i64) -> String {
    id_token(&json!({ "iss": ISSUER, "aud": "shop app", "exp": NOW / 1000 + seconds }))
}

fn answering_the_grant(grant: &'static str, answer: Value) -> Arc<FakeSender> {
    answering(Arc::new(move |order| {
        if order.method == "GET" {
            return (200, found(ISSUER));
        }
        assert_eq!(field(&form(order), "grant_type").unwrap(), grant);
        (200, answer.clone())
    }))
}

fn get_both_tokens(session: &WorkspaceSession) -> TokenView {
    let both = json!({
        "access_token": "access-1", "refresh_token": "refresh-1",
        "id_token": id_token_for(600), "expires_in": 5,
    });
    let login = login_with(answering_the_grant("password", both), no_browser);
    get(session, &login).unwrap()
}

#[test]
fn each_token_ends_at_its_own_time_after_the_other_one_is_chosen() {
    let (access_ends, id_ends) = (
        Some(Timestamp::from_millis(NOW + 5_000)),
        Some(Timestamp::from_millis(NOW + 600_000)),
    );
    let lab = openid_with_a_password("id_token");
    let session = lab.open();
    assert_eq!(get_both_tokens(&session).expires_at, id_ends);
    change_auth(&session, "token", "access_token");
    assert_eq!(session.token(&create()).unwrap().expires_at, access_ends);
    lab.clock.advance_millis(60_000);
    let renewed = json!({
        "access_token": "access-2", "id_token": id_token_for(900), "expires_in": 60,
    });
    let renewing = answering_the_grant("refresh_token", renewed);
    assert_eq!(sent_token(&session, &renewing).unwrap(), "Bearer access-2");

    let lab = openid_with_a_password("access_token");
    let session = lab.open();
    assert_eq!(get_both_tokens(&session).expires_at, access_ends);
    change_auth(&session, "token", "id_token");
    assert_eq!(session.token(&create()).unwrap().expires_at, id_ends);
    lab.clock.advance_millis(60_000);
    let sent = sent_token(&session, &silent()).unwrap();
    assert_eq!(sent, format!("Bearer {}", id_token_for(600)));
}

#[test]
fn a_token_file_that_kept_the_end_of_the_id_token_is_still_read() {
    let lab = openid_with_a_password("id_token");
    get_both_tokens(&lab.open());
    let end = SecretSlot::parse("oauth2/expires_at").unwrap();
    let as_before = SecretChanges {
        set: [(end, SecretValue::new((NOW + 600_000).to_string()))].into(),
        ..SecretChanges::default()
    };
    let documents = &lab.workspace.documents;
    documents.change_secrets(&create(), as_before).unwrap();
    let session = lab.open();
    lab.clock.advance_millis(60_000);
    let token = session.token(&create()).unwrap();
    assert_eq!(
        token.expires_at,
        Some(Timestamp::from_millis(NOW + 600_000))
    );
    let sent = sent_token(&session, &silent()).unwrap();
    assert_eq!(sent, format!("Bearer {}", id_token_for(600)));
}

fn kept_tokens(lab: &Lab) -> [Option<String>; 3] {
    [
        "oauth2/access_token",
        "oauth2/refresh_token",
        "oauth2/id_token",
    ]
    .map(|slot| stored(lab, slot))
}

fn texts<const N: usize>(values: [&str; N]) -> [Option<String>; N] {
    values.map(|value| Some(value.to_owned()).filter(|value| !value.is_empty()))
}

const RENEWED_WITHOUT_AN_ID_TOKEN: &str =
    r#"{ "access_token": "access-2", "refresh_token": "refresh-2", "expires_in": 60 }"#;

fn renewed_after(
    chosen: &str,
    millis: i64,
    answer: &str,
) -> (Result<String, SendProblem>, [Option<String>; 3]) {
    let lab = openid_with_a_password(chosen);
    let session = lab.open();
    get_both_tokens(&session);
    lab.clock.advance_millis(millis);
    let answer = serde_json::from_str(answer).unwrap();
    let renewing = answering_the_grant("refresh_token", answer);
    (sent_token(&session, &renewing), kept_tokens(&lab))
}

#[test]
fn a_renewal_without_an_id_token_keeps_the_tokens_it_did_bring() {
    let no_token = Err(SendProblem::Login(LoginProblem::NoToken { status: 200 }));
    let (sent, kept) = renewed_after("id_token", 700_000, RENEWED_WITHOUT_AN_ID_TOKEN);
    assert_eq!(sent, no_token);
    assert_eq!(kept, texts(["access-2", "refresh-2", ""]));
}

#[test]
fn a_renewal_without_an_id_token_keeps_the_old_one_only_while_it_runs() {
    let id = id_token_for(600);
    let (sent, kept) = renewed_after("id_token", 595_000, RENEWED_WITHOUT_AN_ID_TOKEN);
    assert_eq!(sent, Ok(format!("Bearer {id}")));
    assert_eq!(kept, texts(["access-2", "refresh-2", &id]));
    for (millis, id) in [(60_000, id.as_str()), (600_000, "")] {
        let (sent, kept) = renewed_after("access_token", millis, RENEWED_WITHOUT_AN_ID_TOKEN);
        assert_eq!(sent, Ok("Bearer access-2".to_owned()));
        assert_eq!(kept, texts(["access-2", "refresh-2", id]));
    }
}

#[test]
fn a_renewal_never_sends_a_token_that_is_over_and_an_empty_answer_changes_nothing() {
    let no_token = Err(SendProblem::Login(LoginProblem::NoToken { status: 200 }));
    let only_refresh = r#"{ "refresh_token": "refresh-2" }"#;
    let (sent, kept) = renewed_after("access_token", 60_000, only_refresh);
    assert_eq!(sent, no_token);
    assert_eq!(kept, texts(["", "refresh-2", &id_token_for(600)]));
    let (sent, kept) = renewed_after("id_token", 700_000, "{}");
    assert_eq!(sent, no_token);
    assert_eq!(kept, texts(["access-1", "refresh-1", &id_token_for(600)]));
}

#[test]
fn a_renewal_with_an_id_token_for_someone_else_keeps_only_the_other_tokens() {
    let end = NOW / 1000 + 900;
    let bad = id_token(&json!({ "iss": ISSUER, "aud": "other app", "exp": end }));
    let answer = json!({
        "access_token": "access-2", "refresh_token": "refresh-2",
        "id_token": bad, "expires_in": 60,
    });
    let wrong = Err(SendProblem::Login(LoginProblem::WrongIdToken));
    for chosen in ["id_token", "access_token"] {
        let (sent, kept) = renewed_after(chosen, 700_000, &answer.to_string());
        assert_eq!(sent, wrong, "{chosen}");
        assert_eq!(kept, texts(["access-2", "refresh-2", ""]), "{chosen}");
    }
    let only_the_bad_one = json!({ "id_token": bad }).to_string();
    let (sent, kept) = renewed_after("id_token", 700_000, &only_the_bad_one);
    assert_eq!(sent, wrong);
    assert_eq!(kept, texts(["access-1", "refresh-1", &id_token_for(600)]));
}

#[test]
fn a_collection_gets_its_own_token_with_its_own_variables() {
    let orders = collection();
    let group = json!({
        "auth": auth(json!({ "token_url": "{{login_url}}" })),
        "variables": [{ "name": "login_url", "value": "https://login.test/token" }],
    });
    let group = serde_json::from_value(group).unwrap();
    let inherits = json!({ "url": API }).to_string();
    let lab = Lab::new([
        (orders.clone(), Document::Collection(group)),
        (create(), request(&inherits)),
    ]);
    let session = lab.open();
    for slot in ["auth/client_secret", "auth/password"] {
        let slot = SecretSlot::parse(slot).unwrap();
        let value = SecretValue::new("made-up-secret");
        session.set_secret_field(&orders, &slot, value).unwrap();
    }
    let login = login(|_| (200, json!({ "access_token": "t" })), no_browser);
    let (consent, stop) = (FakeConsent::yes(), StopSwitch::default());
    session
        .get_token(&login.ports, &orders, &Actor::User, &consent, &stop)
        .unwrap();
    assert_eq!(sent_token(&session, &silent()).unwrap(), "Bearer t");
}
