use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use pirap_application::SendPorts;
use pirap_application::ports::{
    AddedHeader, Answer, Leg, LineKind, ScriptError, ScriptFault, ScriptHost, ScriptLine,
    ScriptMoment, ScriptOrder, ScriptOutcome, SendError, SendOrder, Sender, Sent, StopSwitch,
    Timings, TripWatch,
};
use pirap_application::session::{
    MOST_CONSOLE_ROWS, MOST_NETWORK_ROWS, NetworkRow, RequestOrigin, RequestState, WorkspaceSession,
};
use pirap_application::testing::{FakeConsent, FakeScripts, FakeSender, answer_to, outcome_of};
use pirap_domain::{Actor, DocPath, Document, Timestamp};
use serde_json::json;

use crate::lab::{Lab, dev, environment};
use crate::sending::{create, ports, request};

type Work = dyn Fn(&ScriptOrder, &dyn ScriptHost, &mut ScriptOutcome) + Send + Sync;

fn scripted(url: &str) -> Vec<(DocPath, Document)> {
    let request = json!({
        "name": "Create order", "url": url,
        "scripts": {"before_request": "before", "after_response": "after"},
    });
    vec![
        (dev(), environment(&[("host", "api.test")])),
        (create(), self::request(&request.to_string())),
    ]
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

fn watched(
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
