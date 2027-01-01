use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use pirap_application::SendPorts;
use pirap_application::ports::{
    LineKind, ScriptError, ScriptFault, ScriptHost, ScriptLine, ScriptMoment, ScriptOrder,
    ScriptOutcome, StopSwitch,
};
use pirap_application::session::{MOST_CONSOLE_ROWS, WorkspaceSession};
use pirap_application::testing::{FakeConsent, FakeScripts, FakeSender, outcome_of};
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
