use std::sync::Arc;

use pirap_application::ports::{Appended, HistoryQuery, HistoryStore};
use pirap_application::session::{KeptOfTheBody, Reopened, WorkspaceSession};
use pirap_application::testing::{FakeSender, answer_to};
use pirap_domain::history::HeaderLine;
use pirap_domain::request::{Body, FormValue, RawLanguage, Request};
use pirap_domain::{
    Document, Event, Group, HeaderEntry, HistoryMenu, LoggedEntry, LoggedEvent, RedactedText,
    Redactor, Timestamp,
};

use crate::lab::{DAY, Lab, dev, environment, query};
use crate::sending::{collection, create, request, send_with};

type Entry = LoggedEntry<RedactedText>;

fn last_send(session: &WorkspaceSession) -> Entry {
    let requests = HistoryQuery {
        menu: HistoryMenu::Request,
        ..query()
    };
    let page = session.history(&requests, "").unwrap();
    let is_a_send =
        |entry: &&Entry| matches!(&entry.event, LoggedEvent::Known(Event::RequestSent { .. }));
    page.newest_first.iter().find(is_a_send).unwrap().clone()
}

fn in_the_tab(session: &WorkspaceSession, reopened: &Reopened) -> Request {
    session.request(&reopened.path).unwrap()
}

struct Sent {
    lab: Lab,
    session: Arc<WorkspaceSession>,
    sender: Arc<FakeSender>,
}

impl Sent {
    fn of(json: &str) -> Self {
        let lab = Lab::new([
            (dev(), environment(&[])),
            (collection(), Document::Collection(Group::default())),
            (create(), request(json)),
        ]);
        let session = lab.open();
        let sender = Arc::new(FakeSender::new(|order, _| {
            let mut answer = answer_to(order, 200, &[], b"ok");
            let added = [
                ("User-Agent", "Pirap"),
                ("Authorization", "Bearer brown-river"),
            ];
            let added = added.map(|(name, value)| (name.to_owned(), value.to_owned()));
            answer.sent.headers.extend(added);
            Ok(answer)
        }));
        send_with(&session, &sender).unwrap();
        Self {
            lab,
            session,
            sender,
        }
    }

    fn reopen(&self) -> (Reopened, Request) {
        let reopened = self.session.reopen(&last_send(&self.session)).unwrap();
        let reopened = reopened.expect("the entry is a send");
        let request = in_the_tab(&self.session, &reopened);
        (reopened, request)
    }
}

fn lines(rows: &[HeaderEntry]) -> Vec<(&str, &str, bool)> {
    rows.iter()
        .map(|row| (row.name.as_str(), row.value.as_str(), row.enabled))
        .collect()
}

#[test]
fn a_reopened_entry_is_an_unsaved_request_in_front_that_sends_nothing() {
    let sent = Sent::of(
        r#"{"name":"Create order","method":"POST","url":"a.test/orders?page=2",
        "headers":[{"name":"X-Trace","value":"checkout"}],
        "body":{"kind":"raw","language":"json","text":"{\"qty\":2}"}}"#,
    );
    let sends = sent.sender.orders().len();
    let (reopened, request) = sent.reopen();
    assert!(reopened.path.is_unsaved());
    assert_eq!(reopened.body, KeptOfTheBody::Whole);
    assert_eq!(request.name, "");
    assert_eq!(request.method, "POST");
    assert_eq!(request.url, "http://a.test/orders?page=2");
    assert_eq!(
        lines(&request.headers),
        [("X-Trace", "checkout", true), ("Authorization", "", false)]
    );
    let Body::Raw { language, text, .. } = &request.body else {
        panic!("{:?}", request.body);
    };
    assert_eq!(
        (*language, text.as_str()),
        (RawLanguage::Json, r#"{"qty":2}"#)
    );
    assert_eq!(sent.session.request_menu().active, Some(reopened.path));
    assert_eq!(sent.sender.orders().len(), sends);
}

#[test]
fn a_hidden_value_comes_back_as_an_empty_row_that_is_off() {
    let sent = Sent::of(
        r#"{"method":"GET","url":"a.test/?access_token=blue-horse&page=2",
        "headers":[{"name":"X-Api-Key","value":"green-field"},{"name":"Cookie","value":"sid=red-door"},
            {"name":"X-Trace","value":"checkout"}],
        "auth":{"type":"bearer","token":"brown-river"}}"#,
    );
    let (reopened, request) = sent.reopen();
    assert_eq!(request.url, "http://a.test/?access_token=&page=2");
    assert_eq!(
        lines(&request.headers),
        [
            ("X-Api-Key", "", false),
            ("X-Trace", "checkout", true),
            ("Authorization", "", false),
        ]
    );
    sent.session.flush().unwrap();
    let (stored, _) = sent.lab.draft_on_disk("main", &reopened.path).unwrap();
    for secret in [
        "blue-horse",
        "green-field",
        "red-door",
        "brown-river",
        "***",
    ] {
        assert!(!stored.contains(secret), "{secret}");
    }
}

#[test]
fn an_entry_of_before_bodies_were_kept_leaves_out_what_pirap_adds() {
    let sent = Sent::of(r#"{"method":"POST","url":"a.test"}"#);
    let history = &sent.lab.workspace.history;
    let mut old = history.written().pop().unwrap();
    let Event::RequestSent {
        headers,
        body_bytes,
        ..
    } = &mut old.event
    else {
        panic!("{old:?}");
    };
    let names = [
        "Host",
        "User-Agent",
        "Accept",
        "accept-encoding",
        "Connection",
        "Content-Type",
        "Content-Length",
        "Transfer-Encoding",
        "Cookie",
        "X-Trace",
    ];
    let hiding = Redactor::new([]);
    let line = |name: &str| HeaderLine {
        name: hiding.redact(name),
        value: hiding.redact("plain"),
    };
    *headers = names.map(line).to_vec();
    *body_bytes = 20;
    old.bodies = None;
    old.stamp.at = Timestamp::from_millis(200 * DAY);
    assert_eq!(history.append(old).unwrap(), Appended::Written);
    let entry = last_send(&sent.session);
    let reopened = sent.session.reopen(&entry).unwrap().unwrap();
    let request = in_the_tab(&sent.session, &reopened);
    assert_eq!(lines(&request.headers), [("X-Trace", "plain", true)]);
    assert_eq!(reopened.body, KeptOfTheBody::Nothing);
    assert_eq!(request.body, Body::default());
}

#[test]
fn a_graphql_body_comes_back_as_its_query_variables_and_operation() {
    let sent = Sent::of(
        r#"{"method":"POST","url":"a.test","body":{"kind":"graphql","query":"query A { a }",
        "variables":"{\"id\": 7, \"password\": \"blue-horse\"}","operation":"A"}}"#,
    );
    let (_, request) = sent.reopen();
    let Body::GraphQl(graphql) = &request.body else {
        panic!("{:?}", request.body);
    };
    assert_eq!(graphql.query, "query A { a }");
    assert_eq!(graphql.operation, "A");
    let variables: serde_json::Value = serde_json::from_str(&graphql.variables).unwrap();
    assert_eq!(variables, serde_json::json!({"id": 7, "password": ""}));
}

#[test]
fn the_rows_of_a_form_come_back_without_their_secrets() {
    let sent = Sent::of(
        r#"{"method":"POST","url":"a.test","body":{"kind":"urlencoded",
        "rows":[{"name":"user","value":"ann"},{"name":"password","value":"blue-horse"}]}}"#,
    );
    let Body::Urlencoded { rows, .. } = sent.reopen().1.body else {
        panic!("the body is another kind");
    };
    assert_eq!(
        lines(&rows),
        [("user", "ann", true), ("password", "", true)]
    );
    let sent = Sent::of(
        r#"{"method":"POST","url":"a.test","body":{"kind":"form_data",
        "rows":[{"name":"note","value":"hello","content_type":"text/markdown"}]}}"#,
    );
    let Body::FormData { rows, .. } = sent.reopen().1.body else {
        panic!("the body is another kind");
    };
    assert_eq!(rows[0].value, FormValue::Value("hello".to_owned()));
    assert_eq!(rows[0].content_type, "text/markdown");
}

#[test]
fn a_body_that_was_cut_says_so_in_its_new_tab() {
    let long = "a".repeat(2 << 20);
    let sent = Sent::of(&format!(
        r#"{{"method":"POST","url":"a.test","body":{{"kind":"raw","language":"text","text":"{long}"}}}}"#
    ));
    let (reopened, request) = sent.reopen();
    assert_eq!(reopened.body, KeptOfTheBody::FirstPart);
    let Body::Raw { language, text, .. } = &request.body else {
        panic!("the body is another kind");
    };
    assert_eq!(*language, RawLanguage::Text);
    assert!(!text.is_empty() && text.len() <= 1 << 20);
}

#[test]
fn the_save_dialog_starts_in_the_group_of_the_entry_while_its_request_exists() {
    let sent = Sent::of(r#"{"method":"GET","url":"a.test"}"#);
    assert_eq!(sent.reopen().0.home, create().enclosing_group());
    let mut entry = last_send(&sent.session);
    if let LoggedEvent::Known(Event::RequestSent { document, .. }) = &mut entry.event {
        *document = "collections/orders/gone.yaml".parse().unwrap();
    }
    assert_eq!(sent.session.reopen(&entry).unwrap().unwrap().home, None);
}

#[test]
fn an_entry_that_is_not_a_send_opens_nothing() {
    let sent = Sent::of(r#"{"method":"GET","url":"a.test"}"#);
    let mut entry = last_send(&sent.session);
    entry.event = LoggedEvent::Known(Event::EnvironmentSwitched {
        from: None,
        to: Some(dev()),
        differences: Vec::new(),
    });
    assert_eq!(sent.session.reopen(&entry).unwrap(), None);
    assert_eq!(sent.session.request_menu().active, None);
}
