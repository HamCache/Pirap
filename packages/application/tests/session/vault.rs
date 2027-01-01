use std::collections::BTreeSet;
use std::io::ErrorKind;
use std::sync::{Arc, Barrier};
use std::thread;
use std::time::Duration;

use pirap_application::ports::{
    DocumentStore, LineKind, ScriptError, ScriptFault, ScriptHost, ScriptLine, ScriptMoment,
    ScriptOutcome, StopSwitch, StoreError, TestResult, TestVerdict, VaultAction, VaultCall,
    VaultQuestion, VaultRefusal, VaultUse,
};
use pirap_application::session::{Notice, SessionError, WorkspaceSession};
use pirap_application::testing::{
    FakeConsent, FakeScripts, FakeSender, RecordingWatcher, outcome_of,
};
use pirap_application::{SendPorts, SendProblem, SentAnswer};
use pirap_domain::{Actor, Carried, DocPath, Document, Group, NameError, Scripts, SecretValue};
use serde_json::json;

use crate::lab::Lab;
use crate::sending::{collection, create, ports, request};

const KEPT: &str = "blue-horse-7";

type Work = dyn Fn(&dyn ScriptHost, &StopSwitch, &mut ScriptOutcome) + Send + Sync;

struct Bench {
    lab: Lab,
    session: Arc<WorkspaceSession>,
    sender: Arc<FakeSender>,
    watcher: Arc<RecordingWatcher>,
    ports: SendPorts,
    consent: FakeConsent,
    actor: Actor,
    stop: StopSwitch,
}

fn shop() -> Vec<(DocPath, Document)> {
    let request = json!({
        "name": "Create order", "url": "https://api.test/orders",
        "scripts": {"before_request": "own before"},
    });
    vec![
        (
            collection(),
            Document::Collection(Group {
                name: "Orders".to_owned(),
                scripts: Scripts::default(),
                ..Group::default()
            }),
        ),
        (create(), self::request(&request.to_string())),
    ]
}

fn lab() -> Lab {
    let lab = Lab::new(shop());
    put_outside(&lab, "key", KEPT);
    lab
}

fn put_outside(lab: &Lab, name: &str, value: &str) {
    let documents = &lab.workspace.documents;
    documents
        .change_vault(&|values| {
            values.insert(name.to_owned(), SecretValue::new(value));
        })
        .unwrap();
}

impl Bench {
    fn new(lab: Lab, consent: FakeConsent, work: Box<Work>) -> Self {
        let session = lab.open();
        let sender: Arc<FakeSender> = Arc::default();
        let watcher: Arc<RecordingWatcher> = Arc::default();
        let scripts = FakeScripts::new(move |order, host, stop| {
            let mut outcome = outcome_of(order);
            work(host, stop, &mut outcome);
            outcome
        });
        let ports = SendPorts {
            scripts: Arc::new(scripts),
            watcher: watcher.clone(),
            ..ports(&sender)
        };
        Self {
            lab,
            session,
            sender,
            watcher,
            ports,
            consent,
            actor: Actor::User,
            stop: StopSwitch::default(),
        }
    }

    fn send(&self) -> Result<SentAnswer, SendProblem> {
        self.session.send(
            &self.ports,
            &create(),
            &self.actor,
            &self.consent,
            &self.stop,
        )
    }

    fn questions(&self) -> Vec<VaultQuestion> {
        self.consent.asked_for_the_vault()
    }

    fn in_the_vault(&self, name: &str) -> Option<String> {
        let value = self.session.reveal_from_the_vault(name).unwrap();
        value.map(|value| value.expose().to_owned())
    }
}

fn agrees() -> FakeConsent {
    FakeConsent::yes().on_the_vault(|_, _| true)
}

fn call(name: &str, wanted: VaultUse) -> VaultCall {
    VaultCall {
        name: name.to_owned(),
        wanted,
        line: Some(3),
    }
}

fn fault_of(refusal: VaultRefusal) -> ScriptFault {
    match refusal {
        VaultRefusal::NotAllowed => ScriptFault::VaultNotAllowed,
        VaultRefusal::Stopped => ScriptFault::Stopped,
        VaultRefusal::Failed(why) => ScriptFault::Thrown(why),
    }
}

fn uses(name: &'static str, wanted: VaultUse) -> Box<Work> {
    Box::new(move |host, stop, outcome| {
        let used = host.use_the_vault(&call(name, wanted.clone()), stop);
        outcome.error = used.err().map(|refusal| ScriptError {
            fault: fault_of(refusal),
            line: Some(3),
            column: None,
        });
    })
}

fn reads() -> Box<Work> {
    uses("key", VaultUse::Read)
}

fn reads_and(
    then: impl Fn(&dyn ScriptHost, &mut ScriptOutcome, &str) + Send + Sync + 'static,
) -> Box<Work> {
    Box::new(move |host, stop, outcome| {
        let value = host.use_the_vault(&call("key", VaultUse::Read), stop);
        let value = value.unwrap().unwrap();
        then(host, outcome, value.expose());
    })
}

fn not_allowed(sent: &Result<SentAnswer, SendProblem>) -> bool {
    let fault = ScriptFault::VaultNotAllowed.to_string();
    matches!(sent, Err(problem) if problem.to_string().contains(&fault))
}

#[test]
fn a_collection_asks_once_and_the_answer_covers_every_value_and_action() {
    let work = |host: &dyn ScriptHost, stop: &StopSwitch, _: &mut ScriptOutcome| {
        let used = |name, wanted| host.use_the_vault(&call(name, wanted), stop).unwrap();
        assert_eq!(used("key", VaultUse::Read), Some(SecretValue::new(KEPT)));
        assert_eq!(used("missing", VaultUse::Read), None);
        used("new", VaultUse::Write(SecretValue::new("green-owl-9")));
        used("key", VaultUse::Delete);
    };
    let bench = Bench::new(lab(), agrees(), Box::new(work));
    bench.send().unwrap();
    let questions = bench.questions();
    assert_eq!(questions.len(), 1);
    let question = &questions[0];
    assert_eq!(question.collection, collection());
    assert_eq!(question.collection_title, "Orders");
    assert_eq!(question.script.document, create());
    assert_eq!(question.script.title, "Create order");
    assert_eq!(question.script.moment, ScriptMoment::BeforeRequest);
    assert_eq!(
        (question.line, question.action),
        (Some(3), VaultAction::Read)
    );
    assert_eq!(question.name.as_str(), "key");
    assert!(question.is_in_the_vault);
    assert_eq!(bench.in_the_vault("new").as_deref(), Some("green-owl-9"));
    assert_eq!(bench.in_the_vault("key"), None);
    let allowed = bench.session.collections_with_the_vault().unwrap();
    assert_eq!(allowed, BTreeSet::from([collection()]));
}

#[test]
fn no_sends_nothing_and_the_next_send_asks_again() {
    for wanted in [
        VaultUse::Read,
        VaultUse::Write(SecretValue::new("green-owl-9")),
        VaultUse::Delete,
    ] {
        let bench = Bench::new(lab(), FakeConsent::yes(), uses("key", wanted));
        assert!(not_allowed(&bench.send()));
        assert!(bench.sender.orders().is_empty());
        assert_eq!(bench.in_the_vault("key").as_deref(), Some(KEPT));
        assert!(
            bench
                .session
                .collections_with_the_vault()
                .unwrap()
                .is_empty()
        );
        assert!(not_allowed(&bench.send()));
        assert_eq!(bench.questions().len(), 2);
    }
}

#[test]
fn a_permission_that_was_taken_back_or_whose_collection_was_deleted_is_asked_for_again() {
    let bench = Bench::new(lab(), agrees(), reads());
    bench.send().unwrap();
    bench.send().unwrap();
    assert_eq!(bench.questions().len(), 1);
    bench.session.forbid_the_vault(&collection()).unwrap();
    bench.send().unwrap();
    assert_eq!(bench.questions().len(), 2);
    bench
        .session
        .delete_in_tree(&collection(), &Actor::User)
        .unwrap();
    assert!(
        bench
            .session
            .collections_with_the_vault()
            .unwrap()
            .is_empty()
    );
}

#[test]
fn an_actor_that_is_not_the_user_is_refused_and_nobody_is_asked() {
    let bench = Bench::new(lab(), agrees(), reads());
    bench.send().unwrap();
    let bench = Bench {
        actor: Actor::Mcp {
            client: "robot".parse().unwrap(),
        },
        ..bench
    };
    assert!(not_allowed(&bench.send()));
    assert_eq!(bench.questions().len(), 1, "only the user was asked");
    assert_eq!(bench.sender.orders().len(), 1);
}

#[test]
fn a_request_without_a_collection_is_refused_and_nobody_is_asked() {
    let mut documents = shop();
    documents.remove(0);
    let lab = Lab::new(documents);
    put_outside(&lab, "key", KEPT);
    let bench = Bench::new(lab, agrees(), reads());
    assert!(not_allowed(&bench.send()));
    assert!(bench.questions().is_empty());
}

#[test]
fn stop_during_the_question_ends_the_send_and_remembers_nothing() {
    let consent = FakeConsent::yes().on_the_vault(|_, stop| {
        stop.stop();
        true
    });
    let bench = Bench::new(lab(), consent, reads());
    assert!(bench.send().is_err());
    assert!(bench.sender.orders().is_empty());
    assert!(
        bench
            .session
            .collections_with_the_vault()
            .unwrap()
            .is_empty()
    );
}

#[test]
fn a_value_that_was_read_or_written_is_hidden_everywhere() {
    for wanted in [VaultUse::Read, VaultUse::Write(SecretValue::new(KEPT))] {
        let work = move |host: &dyn ScriptHost, stop: &StopSwitch, outcome: &mut ScriptOutcome| {
            host.use_the_vault(&call("key", wanted.clone()), stop)
                .unwrap();
            let text = format!("it is {KEPT}");
            assert!(!host.secrets().hide(text.clone()).contains(KEPT));
            host.print(ScriptLine {
                kind: LineKind::Log,
                text: text.clone(),
                line: Some(1),
            });
            outcome.tests = vec![TestResult {
                name: text.clone(),
                verdict: TestVerdict::Failed {
                    reason: text.clone(),
                    line: None,
                },
            }];
            outcome.error = Some(ScriptError {
                fault: ScriptFault::Thrown(text),
                line: None,
                column: None,
            });
        };
        let lab = Lab::new(shop());
        let bench = Bench::new(lab, agrees(), Box::new(work));
        put_outside(&bench.lab, "key", KEPT);
        let problem = bench.send().unwrap_err();
        let shown = format!("{problem} {problem:?} {:?}", bench.watcher.events());
        assert!(shown.contains("it is ***"), "{shown}");
        assert!(!shown.contains(KEPT), "{shown}");
        assert!(!bench.lab.history_text().contains(KEPT));
    }
}

#[test]
fn a_value_of_the_vault_asks_before_it_leaves_for_a_host() {
    let sends = reads_and(|_, outcome, value| {
        outcome.request.url = format!("https://api.test/orders?key={value}");
    });
    let consent = FakeConsent::no().on_the_vault(|_, _| true);
    let bench = Bench::new(lab(), consent, sends);
    assert!(matches!(bench.send(), Err(SendProblem::NotAgreed(_))));
    assert!(bench.sender.orders().is_empty());
    let asked = bench.consent.asked().into_iter().flatten();
    let asked: Vec<_> = asked.map(|one| (one.to.host, one.what)).collect();
    let script = Carried::Script {
        document: collection(),
    };
    assert!(
        asked.contains(&("api.test".to_owned(), script)),
        "{asked:?}"
    );
}

#[test]
fn calls_of_one_send_at_the_same_time_ask_one_question() {
    let work = |host: &dyn ScriptHost, stop: &StopSwitch, _: &mut ScriptOutcome| {
        let together = Barrier::new(4);
        thread::scope(|scope| {
            for _ in 0..4 {
                scope.spawn(|| {
                    together.wait();
                    host.use_the_vault(&call("key", VaultUse::Read), stop)
                        .unwrap();
                });
            }
        });
    };
    let consent = FakeConsent::yes().on_the_vault(|_, _| {
        thread::sleep(Duration::from_millis(50));
        true
    });
    let bench = Bench::new(lab(), consent, Box::new(work));
    bench.send().unwrap();
    assert_eq!(bench.questions().len(), 1);
}

#[test]
fn a_vault_that_cannot_be_read_is_told_and_nobody_is_asked() {
    let bench = Bench::new(lab(), agrees(), reads());
    let documents = &bench.lab.workspace.documents;
    documents.refuse_vault(Some(StoreError::Io {
        path: "vault.secret".into(),
        kind: ErrorKind::StorageFull,
    }));
    bench.lab.take_notices();
    let problem = bench.send().unwrap_err().to_string();
    assert!(problem.contains("stopped at line 3"), "{problem}");
    assert!(bench.questions().is_empty());
    let told = bench.lab.take_notices();
    let names_the_file = |one: &Notice| match one {
        Notice::Trouble(error) => error.to_string().contains("vault.secret"),
        _ => false,
    };
    assert!(told.iter().any(names_the_file), "{told:?}");
    assert!(bench.session.names_in_the_vault().is_err());
    documents.refuse_vault(None);
    assert_eq!(bench.in_the_vault("key").as_deref(), Some(KEPT));
}

#[test]
fn the_user_lists_adds_changes_reveals_and_deletes_values() {
    let bench = Bench::new(lab(), agrees(), reads());
    let session = &bench.session;
    session
        .put_in_the_vault("a", &SecretValue::new("one"))
        .unwrap();
    session
        .put_in_the_vault("a", &SecretValue::new("two"))
        .unwrap();
    assert_eq!(session.names_in_the_vault().unwrap(), ["a", "key"]);
    assert_eq!(bench.in_the_vault("a").as_deref(), Some("two"));
    session.remove_from_the_vault("key").unwrap();
    assert_eq!(session.names_in_the_vault().unwrap(), ["a"]);
    let unnamed = session.put_in_the_vault("", &SecretValue::new("x"));
    assert!(matches!(unnamed, Err(SessionError::Name(NameError::Empty))));
}
