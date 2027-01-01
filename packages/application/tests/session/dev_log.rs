use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use pirap_application::SendPorts;
use pirap_application::ports::{
    AddedHeader, Answer, Leg, LineKind, ScriptError, ScriptFault, ScriptHost, ScriptLine,
    ScriptMoment, ScriptOrder, ScriptOutcome, SendError, SendOrder, Sender, Sent, StopSwitch,
    Timings, TripWatch,
};
use pirap_application::save_guard::Answers;
use pirap_application::session::{
    ConsoleFilter, MOST_CONSOLE_ROWS, MOST_NETWORK_ROWS, NetworkFilter, NetworkRow, NewName, Place,
    RequestOrigin, RequestState, WorkspaceSession,
};
use pirap_application::testing::{FakeConsent, FakeScripts, FakeSender, answer_to, outcome_of};
use pirap_domain::{Actor, BranchKey, DocPath, Document, Group, Head, Timestamp, Variable};
use serde_json::json;

use crate::lab::{Lab, dev, environment, name};
use crate::sending::{collection, create, ports, request};

type Work = dyn Fn(&ScriptOrder, &dyn ScriptHost, &mut ScriptOutcome) + Send + Sync;

fn scripted(url: &str) -> Vec<(DocPath, Document)> {
    let request = json!({
        "name": "Create order", "url": url,
        "scripts": {"before_request": "before", "after_response": "after"},
    });
    vec![
        (dev(), with_a_key(environment(&[("host", "api.test")]))),
        (create(), self::request(&request.to_string())),
    ]
}

fn with_a_key(mut environment: Document) -> Document {
    let variables = environment.variables_mut().unwrap();
    variables.push(Variable::secret(name("key")));
    environment
}

fn running(work: Box<Work>) -> SendPorts {
    let mut ports = ports(&Arc::new(FakeSender::default()));
    ports.scripts = Arc::new(FakeScripts::new(move |order, host, _| {
        let mut outcome = outcome_of(order);
        work(order, host, &mut outcome);
        outcome
    }));
    ports
}

fn opened(lab: &Lab) -> Arc<WorkspaceSession> {
    let session = lab.open();
    session
        .switch_environment(Some(&dev()), &Actor::User)
        .unwrap();
    session
}

fn send(session: &WorkspaceSession, ports: &SendPorts) {
    let stop = StopSwitch::default();
    let consent = FakeConsent::yes();
    session
        .send(ports, &create(), &Actor::User, &consent, &stop)
        .unwrap();
}

fn line(kind: LineKind, text: impl Into<String>, number: u32) -> ScriptLine {
    ScriptLine {
        kind,
        text: text.into(),
        line: Some(number),
    }
}

#[test]
fn every_level_and_script_error_is_in_the_console_with_the_place_it_came_from() {
    let lab = Lab::new(scripted("{{host}}"));
    let session = opened(&lab);
    let ports = running(Box::new(|order, host, outcome| {
        if order.source == "before" {
            host.print(line(LineKind::Log, "one", 1));
            host.print(line(LineKind::Info, "two", 2));
        } else {
            host.print(line(LineKind::Warn, "three", 3));
            host.print(line(LineKind::Error, "four", 4));
            outcome.error = Some(ScriptError {
                fault: ScriptFault::Thrown("boom".to_owned()),
                line: Some(5),
                column: None,
            });
        }
    }));
    send(&session, &ports);
    let rows = session.console();
    let seen: Vec<_> = rows
        .iter()
        .map(|row| {
            let printed = &row.printed;
            let text = printed.text.as_str();
            (printed.kind, text, printed.line, printed.place.moment)
        })
        .collect();
    let before = ScriptMoment::BeforeRequest;
    let after = ScriptMoment::AfterAnswer;
    assert_eq!(seen.len(), 5, "{seen:?}");
    assert_eq!(seen[0], (LineKind::Log, "one", Some(1), before));
    assert_eq!(seen[1], (LineKind::Info, "two", Some(2), before));
    assert_eq!(seen[2], (LineKind::Warn, "three", Some(3), after));
    assert_eq!(seen[3], (LineKind::Error, "four", Some(4), after));
    assert_eq!(
        (seen[4].0, seen[4].2, seen[4].3),
        (LineKind::Error, Some(5), after)
    );
    assert!(seen[4].1.contains("boom"), "{seen:?}");
    for row in &rows {
        assert_eq!(row.request, create());
        assert_eq!(row.printed.place.document, create());
        assert_eq!(row.printed.place.title, "Create order");
        assert_eq!(
            row.printed.at,
            Timestamp::from_millis(100 * crate::lab::DAY)
        );
    }
    assert!(rows.windows(2).all(|two| two[0].id < two[1].id));
}

#[test]
fn the_console_keeps_the_newest_lines_past_what_one_report_holds() {
    let lab = Lab::new(scripted("{{host}}"));
    let session = opened(&lab);
    let ports = running(Box::new(|order, host, _| {
        if order.source == "before" {
            for number in 0..MOST_CONSOLE_ROWS + 10 {
                host.print(line(LineKind::Log, number.to_string(), 1));
            }
        }
    }));
    send(&session, &ports);
    let rows = session.console();
    assert_eq!(rows.len(), MOST_CONSOLE_ROWS);
    assert_eq!(rows[0].printed.text.as_str(), "10");
    let last = (MOST_CONSOLE_ROWS + 9).to_string();
    assert_eq!(rows[rows.len() - 1].printed.text.as_str(), last);
}

#[test]
fn a_long_line_is_cut_at_a_character() {
    let lab = Lab::new(scripted("{{host}}"));
    let session = opened(&lab);
    let ports = running(Box::new(|order, host, _| {
        if order.source == "before" {
            host.print(line(LineKind::Log, "ก".repeat(400_000), 1));
        }
    }));
    send(&session, &ports);
    let text = session.console()[0].printed.text.as_str().to_owned();
    assert!(text.len() <= 10 * 1024, "{}", text.len());
    assert!(text.starts_with("กกก"));
}

#[test]
fn the_screen_is_woken_once_until_it_reads_again() {
    let lab = Lab::new(scripted("{{host}}"));
    let session = opened(&lab);
    let woken = Arc::new(AtomicUsize::new(0));
    let counted = woken.clone();
    session.follow_dev_log(Arc::new(move || {
        counted.fetch_add(1, Ordering::SeqCst);
    }));
    let ports = running(Box::new(|_, host, _| {
        host.print(line(LineKind::Log, "again", 1));
    }));
    send(&session, &ports);
    assert_eq!(woken.load(Ordering::SeqCst), 1);
    let revision = session.dev_log_revision();
    assert_eq!(session.console().len(), 2);
    send(&session, &ports);
    assert_eq!(woken.load(Ordering::SeqCst), 2);
    assert!(session.dev_log_revision() > revision);
}

type Respond = dyn Fn(&SendOrder, &dyn TripWatch) -> Result<Answer, SendError> + Send + Sync;

struct Watched(Box<Respond>);

impl Sender for Watched {
    fn added_headers(&self, _: &SendOrder) -> Vec<AddedHeader> {
        Vec::new()
    }

    fn send(&self, order: &SendOrder, _: &StopSwitch) -> Result<Answer, SendError> {
        Ok(answer_to(order, 200, &[], ""))
    }

    fn send_watched(
        &self,
        order: &SendOrder,
        _: &StopSwitch,
        watch: &dyn TripWatch,
    ) -> Result<Answer, SendError> {
        (self.0)(order, watch)
    }
}

pub fn watched(
    respond: impl Fn(&SendOrder, &dyn TripWatch) -> Result<Answer, SendError> + Send + Sync + 'static,
) -> SendPorts {
    let mut ports = ports(&Arc::new(FakeSender::default()));
    ports.sender = Arc::new(Watched(Box::new(respond)));
    ports
}

fn plain(auth: &serde_json::Value) -> Vec<(DocPath, Document)> {
    let request = json!({ "name": "Create order", "url": "{{host}}", "auth": auth });
    vec![
        (dev(), environment(&[("host", "http://api.test")])),
        (create(), self::request(&request.to_string())),
    ]
}

fn status_of(row: &NetworkRow) -> u16 {
    match &row.state {
        RequestState::Answered { status, .. } => *status,
        state => panic!("{state:?}"),
    }
}

#[test]
fn a_request_under_way_is_a_row_that_changes_when_it_ends() {
    let lab = Lab::new(plain(&json!({ "type": "none" })));
    let session = opened(&lab);
    let looked = session.clone();
    let ports = watched(move |order, _| {
        let rows = looked.network();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].state, RequestState::UnderWay);
        assert_eq!(rows[0].url.as_str(), "http://api.test");
        Ok(answer_to(
            order,
            201,
            &[("X-Made", "yes")],
            "body never kept",
        ))
    });
    send(&session, &ports);
    let rows = session.network();
    assert_eq!(rows.len(), 1);
    let row = &rows[0];
    assert_eq!(status_of(row), 201);
    assert_eq!(row.origin, RequestOrigin::Send);
    assert_eq!(row.request, create());
    assert_eq!(row.method, "GET");
    assert_eq!(row.size, Some(15));
    assert_eq!(row.time.unwrap().as_millis(), 84);
    assert_eq!(row.received_headers[0].0, "X-Made");
    assert_eq!(row.received_headers[0].1.as_str(), "yes");
    assert!(!format!("{row:?}").contains("body never kept"));
}

#[test]
fn a_request_that_fails_keeps_its_row_with_the_error() {
    let lab = Lab::new(plain(&json!({ "type": "none" })));
    let session = opened(&lab);
    let ports = watched(|_, _| Err(SendError::ConnectionLost));
    let stop = StopSwitch::default();
    let consent = FakeConsent::yes();
    session
        .send(&ports, &create(), &Actor::User, &consent, &stop)
        .unwrap_err();
    let rows = session.network();
    assert_eq!(rows.len(), 1);
    let expected = SendError::ConnectionLost.to_string();
    assert!(
        matches!(&rows[0].state, RequestState::Failed(why) if why.as_str() == expected),
        "{:?}",
        rows[0].state
    );
    assert!(rows[0].time.is_some());
}

#[test]
fn every_step_of_a_redirect_is_a_row_of_its_own() {
    let lab = Lab::new(plain(&json!({ "type": "none" })));
    let session = opened(&lab);
    let ports = watched(|order, watch| {
        watch.arrived(Leg {
            status: 302,
            headers: vec![("Location".to_owned(), "/next".to_owned())],
            timings: Timings {
                total: Duration::from_millis(30),
                ..Timings::default()
            },
            size: Some(0),
        });
        watch.leaves(&Sent {
            method: order.method.clone(),
            url: "http://api.test/next".to_owned(),
            headers: Vec::new(),
            body_size: 0,
        });
        let mut answer = answer_to(order, 200, &[], "");
        answer.sent.url = "http://api.test/next".to_owned();
        Ok(answer)
    });
    send(&session, &ports);
    let rows = session.network();
    let seen: Vec<_> = rows
        .iter()
        .map(|row| {
            let time = row.time.unwrap().as_millis();
            (row.url.as_str(), status_of(row), time, row.origin)
        })
        .collect();
    let origin = RequestOrigin::Send;
    assert_eq!(
        seen,
        [
            ("http://api.test", 302, 30, origin),
            ("http://api.test/next", 200, 54, origin),
        ]
    );
}

#[test]
fn a_token_request_and_a_script_request_say_where_they_came_from() {
    let auth = json!({
        "type": "oauth2", "grant": "client_credentials",
        "token_url": "http://login.test/token", "client_id": "shop",
    });
    let mut documents = plain(&auth);
    let request = json!({
        "name": "Create order", "url": "{{host}}", "auth": auth,
        "scripts": {"before_request": "before"},
    });
    documents[1].1 = self::request(&request.to_string());
    let lab = Lab::new(documents);
    let session = opened(&lab);
    let mut ports = running(Box::new(|_, host, _| {
        let asked = serde_json::from_value(json!({ "url": "http://api.test/rate" })).unwrap();
        host.send(&asked, &[], &StopSwitch::default()).unwrap();
    }));
    ports.sender = Arc::new(FakeSender::new(|order, _| {
        let token = r#"{"access_token":"made-up-token","expires_in":60}"#;
        Ok(answer_to(order, 200, &[], token))
    }));
    let stop = StopSwitch::default();
    let consent = FakeConsent::yes();
    session
        .get_token(&ports, &create(), &Actor::User, &consent, &stop)
        .unwrap();
    lab.clock.advance_millis(60_000);
    send(&session, &ports);
    let rows = session.network();
    let seen: Vec<_> = rows
        .iter()
        .map(|row| (row.origin, row.url.as_str(), row.request.clone()))
        .collect();
    assert_eq!(
        seen,
        [
            (RequestOrigin::Token, "http://login.test/token", create()),
            (RequestOrigin::Script, "http://api.test/rate", create()),
            (RequestOrigin::Token, "http://login.test/token", create()),
            (RequestOrigin::Send, "http://api.test", create()),
        ]
    );
}

#[test]
fn the_network_list_keeps_the_newest_requests() {
    let lab = Lab::new(scripted("http://api.test"));
    let session = opened(&lab);
    let ports = running(Box::new(|order, host, _| {
        if order.source != "before" {
            return;
        }
        for number in 0..MOST_NETWORK_ROWS {
            let url = format!("http://api.test/{number}");
            let asked = serde_json::from_value(json!({ "url": url })).unwrap();
            host.send(&asked, &[], &StopSwitch::default()).unwrap();
        }
    }));
    send(&session, &ports);
    let rows = session.network();
    assert_eq!(rows.len(), MOST_NETWORK_ROWS);
    assert_eq!(rows[0].url.as_str(), "http://api.test/1");
}

const SECRET: &str = "made-up/secret+7Qk2 xV9";
const AS_BASE64: &str = "bWFkZS11cC9zZWNyZXQrN1FrMiB4Vjk=";
const AS_URL: &str = "made-up%2Fsecret%2B7Qk2%20xV9";
const LATER: &str = "made-up-token-learned-later-Zr81";

fn assert_hidden(shown: &str, values: &[&str]) {
    for value in values {
        assert!(!shown.contains(value), "{value} in {shown}");
    }
}

#[test]
fn a_secret_is_hidden_in_every_part_of_a_row_in_every_form() {
    let mut documents = scripted("{{host}}");
    let auth = json!({ "type": "none" });
    let request = json!({
        "name": "Create order",
        "url": "http://api.test/a?raw={{key}}&b64=bWFkZS11cC9zZWNyZXQrN1FrMiB4Vjk=",
        "auth": auth,
        "headers": [
            { "name": "X-Key", "value": "{{key}}" },
            { "name": "X-Encoded", "value": AS_BASE64 },
            { "name": "Cookie", "value": "theme=plain-cookie-value" },
            { "name": "Authorization", "value": "Token plain-typed-value" },
        ],
        "scripts": {"before_request": "before"},
    });
    documents[1].1 = self::request(&request.to_string());
    let lab = Lab::new(documents);
    lab.put_secret(&dev(), "key", SECRET);
    let session = opened(&lab);
    let mut ports = running(Box::new(|_, host, _| {
        for text in [SECRET, AS_BASE64, AS_URL] {
            host.print(line(LineKind::Log, format!("value {text}"), 1));
        }
    }));
    ports.sender = Arc::new(Watched(Box::new(|order, _| {
        let mut answer = answer_to(
            order,
            200,
            &[
                ("Set-Cookie", "session=plain-server-value; Path=/"),
                ("X-Echo", AS_BASE64),
                ("X-Url", AS_URL),
            ],
            "",
        );
        answer.reason = format!("OK {SECRET}");
        Ok(answer)
    })));
    send(&session, &ports);
    let console = format!("{:?}", session.console());
    let network = format!("{:?}", session.network());
    let forms = [
        SECRET,
        AS_BASE64,
        AS_URL,
        "plain-cookie-value",
        "plain-server-value",
        "plain-typed-value",
    ];
    assert_hidden(&console, &forms);
    assert_hidden(&network, &forms);
    let row = &session.network()[0];
    for (name, value) in row.sent_headers.iter().chain(&row.received_headers) {
        if ["cookie", "set-cookie", "authorization"]
            .iter()
            .any(|kept| name.eq_ignore_ascii_case(kept))
        {
            assert_eq!(value.as_str(), "***", "{name}");
        }
    }
}

#[test]
fn a_password_in_a_url_and_a_secret_in_an_error_are_hidden() {
    let lab = Lab::new(scripted("http://user:made-up-pass-w0rd@api.test/{{key}}"));
    lab.put_secret(&dev(), "key", SECRET);
    let session = opened(&lab);
    let ports = watched(|_, _| Err(SendError::BadAnswer(format!("saw {SECRET}"))));
    let stop = StopSwitch::default();
    let consent = FakeConsent::yes();
    session
        .send(&ports, &create(), &Actor::User, &consent, &stop)
        .unwrap_err();
    let network = format!("{:?}", session.network());
    assert_hidden(&network, &[SECRET, AS_URL, "made-up-pass-w0rd"]);
}

struct LearnsLater {
    lab: Lab,
    login: DocPath,
    ports: SendPorts,
}

impl LearnsLater {
    fn learn(&self, session: &WorkspaceSession) {
        let stop = StopSwitch::default();
        let consent = FakeConsent::yes();
        session
            .get_token(&self.ports, &self.login, &Actor::User, &consent, &stop)
            .expect("the token comes back");
    }
}

fn learns_later() -> LearnsLater {
    let auth = json!({
        "type": "oauth2", "grant": "client_credentials",
        "token_url": "http://login.test/token", "client_id": "shop",
    });
    let request = json!({
        "name": "Create order", "url": "http://api.test/{{seen}}",
        "headers": [{ "name": "X-Seen", "value": "{{seen}}" }],
        "scripts": {"before_request": "before"},
    });
    let mut documents = vec![
        (dev(), environment(&[("seen", LATER)])),
        (create(), self::request(&request.to_string())),
    ];
    let with_a_login = json!({ "name": "Create order", "url": "http://api.test", "auth": auth });
    let login: DocPath = crate::sending::path("collections/orders/new/login.yaml");
    documents.push((login.clone(), self::request(&with_a_login.to_string())));
    let lab = Lab::new(documents);
    let mut ports = running(Box::new(|_, host, _| {
        host.print(line(LineKind::Log, format!("got {LATER}"), 1));
        let cut = format!("{}{LATER}", "x".repeat(10 * 1024 - 12));
        host.print(line(LineKind::Log, cut, 2));
    }));
    ports.sender = Arc::new(FakeSender::new(|order, _| {
        let token = format!(r#"{{"access_token":"{LATER}","expires_in":60}}"#);
        Ok(answer_to(order, 200, &[("X-Back", LATER)], token))
    }));
    LearnsLater { lab, login, ports }
}

#[test]
fn a_secret_learned_later_hides_the_rows_kept_before_it() {
    let later = learns_later();
    let session = opened(&later.lab);
    send(&session, &later.ports);
    assert!(format!("{:?}", session.console()).contains(LATER));
    let revision = session.dev_log_revision();
    later.learn(&session);
    assert!(session.dev_log_revision() > revision);
    let console = format!("{:?}", session.console());
    let network = format!("{:?}", session.network());
    assert_hidden(&console, &[LATER, &LATER[..10]]);
    assert_hidden(&network, &[LATER]);
    let rows = session.console();
    assert!(rows[1].is_cut);
    assert!(rows[1].printed.text.as_str().starts_with("xxxx"));
}

fn noisy() -> SendPorts {
    let mut ports = running(Box::new(|order, host, _| {
        if order.source != "before" {
            return;
        }
        for (kind, text) in [
            (LineKind::Log, "Created Order"),
            (LineKind::Info, "stock left"),
            (LineKind::Warn, "order is slow"),
            (LineKind::Error, "no stock"),
        ] {
            host.print(line(kind, text, 1));
        }
        let asked = serde_json::from_value(json!({ "url": "http://api.test/rate" })).unwrap();
        host.send(&asked, &[], &StopSwitch::default()).unwrap();
    }));
    ports.sender = Arc::new(FakeSender::new(|order, _| {
        let status = if order.url.ends_with("rate") {
            200
        } else {
            503
        };
        Ok(answer_to(order, status, &[], ""))
    }));
    ports
}

fn texts(session: &WorkspaceSession, filter: ConsoleFilter, search: &str) -> Vec<String> {
    let found = session.find_in_console(filter, search, None).ids;
    let rows = found.iter().filter_map(|id| session.console_row(*id));
    let texts = rows.map(|row| row.printed.text.to_string());
    texts.collect()
}

fn urls(session: &WorkspaceSession, filter: NetworkFilter, search: &str) -> Vec<String> {
    let found = session.find_in_network(filter, search).ids;
    let rows = found.iter().filter_map(|id| session.network_row(*id));
    let urls = rows.map(|row| row.url.to_string());
    urls.collect()
}

#[test]
fn each_list_is_searched_and_filtered() {
    let lab = Lab::new(scripted("http://api.test/orders"));
    let session = opened(&lab);
    send(&session, &noisy());
    let all = ConsoleFilter::All;
    assert_eq!(texts(&session, all, "").len(), 4);
    assert_eq!(
        texts(&session, ConsoleFilter::Messages, ""),
        ["Created Order", "stock left"]
    );
    assert_eq!(
        texts(&session, ConsoleFilter::Warnings, ""),
        ["order is slow"]
    );
    assert_eq!(texts(&session, ConsoleFilter::Errors, ""), ["no stock"]);
    assert_eq!(texts(&session, all, "STOCK"), ["stock left", "no stock"]);
    assert_eq!(texts(&session, ConsoleFilter::Errors, "order is"), [""; 0]);
    let rate = "http://api.test/rate";
    let orders = "http://api.test/orders";
    assert_eq!(urls(&session, NetworkFilter::All, ""), [rate, orders]);
    assert_eq!(urls(&session, NetworkFilter::Errors, ""), [orders]);
    assert_eq!(urls(&session, NetworkFilter::Scripts, ""), [rate]);
    assert_eq!(urls(&session, NetworkFilter::All, "503"), [orders]);
    assert_eq!(urls(&session, NetworkFilter::All, "RATE"), [rate]);
}

#[test]
fn a_search_goes_on_from_the_last_row_it_saw() {
    let lab = Lab::new(scripted("http://api.test/orders"));
    let session = opened(&lab);
    let find = |since| session.find_in_console(ConsoleFilter::All, "stock", since);
    send(&session, &noisy());
    let first = find(None);
    assert!(!first.goes_on);
    assert_eq!(first.ids.len(), 2);
    send(&session, &noisy());
    let second = find(Some(first.up_to));
    assert!(second.goes_on);
    assert_eq!(second.ids.len(), 2);
    assert!(second.ids[0] > first.ids[1]);
    assert_eq!([first.ids, second.ids].concat(), find(None).ids);
}

#[test]
fn a_search_starts_again_after_a_secret_is_learned() {
    let later = learns_later();
    let session = opened(&later.lab);
    send(&session, &later.ports);
    let find = |since| session.find_in_console(ConsoleFilter::All, LATER, since);
    let before = find(None);
    assert_eq!(before.ids.len(), 1);
    assert_eq!(urls(&session, NetworkFilter::All, LATER).len(), 1);
    let request = session.find_in_network(NetworkFilter::All, LATER).ids[0];
    later.learn(&session);
    let after = find(Some(before.up_to));
    assert!(!after.goes_on);
    assert_eq!(after.ids, [0; 0]);
    assert_eq!(urls(&session, NetworkFilter::All, LATER), [""; 0]);
    let line = session.console_row(before.ids[0]).unwrap();
    let request = session.network_row(request).unwrap();
    assert_hidden(&format!("{line:?} {request:?}"), &[LATER]);
}

#[test]
fn a_row_read_alone_is_hidden_as_soon_as_a_secret_is_learned() {
    let later = learns_later();
    let session = opened(&later.lab);
    send(&session, &later.ports);
    let line = session.console()[0].id;
    let request = session.network()[0].id;
    let shown = || {
        let line = session.console_row(line).unwrap();
        let request = session.network_row(request).unwrap();
        [format!("{line:?}"), format!("{request:?}")]
    };
    assert!(shown().iter().all(|row| row.contains(LATER)));
    later.learn(&session);
    assert_hidden(&shown().concat(), &[LATER]);
}

#[test]
fn the_oldest_row_of_a_search_follows_the_rows_that_fall_off() {
    let lab = Lab::new(scripted("{{host}}"));
    let session = opened(&lab);
    let printing = |count: usize| {
        running(Box::new(move |order, host, _| {
            for number in 0..count * usize::from(order.source == "before") {
                host.print(line(LineKind::Log, number.to_string(), 1));
            }
        }))
    };
    let all = ConsoleFilter::All;
    assert_eq!(session.find_in_console(all, "", None).oldest, None);
    send(&session, &printing(MOST_CONSOLE_ROWS));
    let first = session.find_in_console(all, "", None);
    assert_eq!(first.oldest, Some(first.ids[0]));
    send(&session, &printing(10));
    let second = session.find_in_console(all, "", Some(first.up_to));
    assert_eq!(second.ids.len(), 10);
    assert_eq!(second.oldest, Some(first.ids[10]));
    assert!(session.console_row(first.ids[0]).is_none());
}

#[test]
fn each_list_is_cleared_on_its_own_and_another_opening_starts_empty() {
    let lab = Lab::new(scripted("http://api.test/orders"));
    let session = opened(&lab);
    send(&session, &noisy());
    let revision = session.dev_log_revision();
    session.clear_console();
    assert!(session.console().is_empty());
    assert_eq!(session.network().len(), 2);
    assert!(session.dev_log_revision() > revision);
    send(&session, &noisy());
    session.clear_network();
    assert!(session.network().is_empty());
    assert_eq!(session.console().len(), 4);
    drop(session);
    let again = opened(&lab);
    assert!(again.console().is_empty() && again.network().is_empty());
    assert!(!lab.history_text().contains("stock left"));
}

fn with_the_collection(url: &str) -> Vec<(DocPath, Document)> {
    let group = Document::Collection(Group {
        name: "Orders".to_owned(),
        ..Group::default()
    });
    let mut documents = scripted(url);
    documents.push((collection(), group));
    documents
}

fn prints_a_line() -> SendPorts {
    running(Box::new(|_, host, _| {
        host.print(line(LineKind::Log, "here", 1));
    }))
}

fn send_it(session: &WorkspaceSession, ports: &SendPorts, path: &DocPath) {
    let consent = FakeConsent::yes();
    session
        .send(ports, path, &Actor::User, &consent, &StopSwitch::default())
        .unwrap();
}

fn places_now(session: &WorkspaceSession) -> Vec<Option<DocPath>> {
    let console = session.console();
    let console = console.iter().map(|row| (&row.request, row.moves_seen));
    let network = session.network();
    let network = network.iter().map(|row| (&row.request, row.moves_seen));
    console
        .chain(network)
        .map(|(logged, moves_seen)| session.place_now(logged, moves_seen))
        .collect()
}

fn to_the_collection() -> Place {
    Place::at_the_end_of(&collection())
}

fn new_request(session: &WorkspaceSession) -> DocPath {
    let path = session.start_request();
    let place = session.document(&path).unwrap().place;
    let typed = session.edit_document_at(&place, |document| {
        if let Document::Request(request) = document {
            "{{host}}".clone_into(&mut request.url);
            request.scripts.before_request = "before".to_owned();
        }
    });
    assert!(typed.is_ok());
    path
}

#[test]
fn a_row_follows_its_request_to_each_place_it_is_moved_to_and_back() {
    let lab = Lab::new(with_the_collection("{{host}}"));
    let session = opened(&lab);
    send_it(&session, &prints_a_line(), &create());
    let moved = session
        .move_in_tree(&create(), &to_the_collection(), &Actor::User)
        .unwrap();
    assert_ne!(moved.path, create());
    assert_eq!(places_now(&session), vec![Some(moved.path.clone()); 3]);
    session
        .undo_move(&moved.undo.unwrap(), &Actor::User)
        .unwrap();
    assert_eq!(places_now(&session), vec![Some(create()); 3]);
}

#[test]
fn a_row_of_a_send_that_was_under_way_when_its_request_moved_follows_it_too() {
    let lab = Lab::new(with_the_collection("{{host}}"));
    let session = opened(&lab);
    let moving = session.clone();
    let ports = running(Box::new(move |order, host, _| {
        if order.source == "before" {
            let moved = moving.move_in_tree(&create(), &to_the_collection(), &Actor::User);
            assert!(moved.is_ok());
        }
        host.print(line(LineKind::Log, "after the move", 1));
    }));
    send_it(&session, &ports, &create());
    let target: DocPath = "collections/orders/create.yaml".parse().unwrap();
    assert_eq!(places_now(&session), vec![Some(target); 3]);
}

#[test]
fn a_row_of_a_new_request_follows_it_to_where_it_is_saved_and_not_to_the_next_new_one() {
    let lab = Lab::new(with_the_collection("{{host}}"));
    let session = opened(&lab);
    let new = new_request(&session);
    send_it(&session, &prints_a_line(), &new);
    let name = NewName::parse("Saved").unwrap();
    let saved = session.save_new_request(
        &new,
        &collection(),
        &name,
        &Answers::default(),
        &Actor::User,
    );
    let target = saved.unwrap().1.unwrap();
    let next = new_request(&session);
    assert_eq!(next, new);
    assert!(
        places_now(&session)
            .iter()
            .all(|place| *place == Some(target.clone()))
    );
    session.clear_console();
    session.clear_network();
    send_it(&session, &prints_a_line(), &next);
    assert!(
        places_now(&session)
            .iter()
            .all(|place| *place == Some(next.clone()))
    );
}

#[test]
fn a_row_still_follows_its_request_after_the_folder_becomes_a_repository() {
    let lab = Lab::new(with_the_collection("{{host}}"));
    lab.workspace.git.switch_to(Head {
        branch: BranchKey::NoGit,
        commit: None,
    });
    let session = opened(&lab);
    let new = new_request(&session);
    send_it(&session, &prints_a_line(), &new);
    let name = NewName::parse("Saved").unwrap();
    let (group, answers) = (collection(), Answers::default());
    let saved = session.save_new_request(&new, &group, &name, &answers, &Actor::User);
    let target = saved.unwrap().1.unwrap();
    session.init_git(&StopSwitch::default()).unwrap();
    assert_eq!(new_request(&session), new);
    let places = places_now(&session);
    assert!(!places.is_empty());
    assert!(
        places.iter().all(|place| *place == Some(target.clone())),
        "{places:?}"
    );
}

#[test]
fn a_row_of_a_request_that_is_gone_has_no_place_even_when_its_path_is_used_again() {
    let lab = Lab::new(with_the_collection("{{host}}"));
    let session = opened(&lab);
    send_it(&session, &prints_a_line(), &create());
    session.delete_in_tree(&create(), &Actor::User).unwrap();
    assert_eq!(places_now(&session), vec![None; 3]);

    session.clear_console();
    session.clear_network();
    let new = new_request(&session);
    send_it(&session, &prints_a_line(), &new);
    session.discard_draft(&new, &Actor::User).unwrap();
    assert_eq!(new_request(&session), new);
    let places = places_now(&session);
    assert!(!places.is_empty());
    assert!(places.iter().all(Option::is_none), "{places:?}");
}
