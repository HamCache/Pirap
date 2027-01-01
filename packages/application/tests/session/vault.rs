use std::collections::BTreeSet;
use std::io::ErrorKind;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Barrier, Mutex};
use std::thread;
use std::time::Duration;

use pirap_application::ports::{
    Credentials, DocumentStore, LineKind, ScriptError, ScriptFault, ScriptHost, ScriptLine,
    ScriptMoment, ScriptOutcome, ScriptValue, StopSwitch, StoreError, TestResult, TestVerdict,
    ValueChange, VaultAction, VaultCall, VaultQuestion, VaultRefusal, VaultUse,
};
use pirap_application::session::{Notice, SchemaProblem, SessionError, WorkspaceSession};
use pirap_application::testing::{
    FakeConsent, FakeScripts, FakeSender, RecordingWatcher, answer_to, outcome_of,
};
use pirap_application::{SendPorts, SendProblem, SentAnswer};
use pirap_domain::{
    Actor, Carried, DocPath, Document, Group, Level, NameError, Scripts, SecretValue,
};
use serde_json::{Value, json};

use crate::lab::Lab;
use crate::sending::{collection, create, ports, request};

const KEPT: &str = "blue-horse-7";
const KEPT_BACKWARDS: &str = "7-esroh-eulb";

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

fn lab_with(more: &Value) -> Lab {
    let mut own = json!({
        "name": "Create order", "url": "https://api.test/orders",
        "scripts": {"before_request": "own before"},
    });
    let more = more.as_object().unwrap().clone();
    own.as_object_mut().unwrap().extend(more);
    let mut documents = shop();
    documents[1].1 = request(&own.to_string());
    let lab = Lab::new(documents);
    put_outside(&lab, "key", KEPT);
    lab
}

fn sets(level: Level, name: &str, value: &str) -> ValueChange {
    ValueChange {
        level,
        name: name.to_owned(),
        value: Some(ScriptValue::from(value)),
    }
}

fn after_a_script_kept_a_changed_secret(more: &Value) -> Bench {
    let is_done = AtomicBool::new(false);
    let work = move |host: &dyn ScriptHost, stop: &StopSwitch, outcome: &mut ScriptOutcome| {
        if is_done.swap(true, Ordering::Relaxed) {
            return;
        }
        let value = host.use_the_vault(&call("key", VaultUse::Read), stop);
        let value = value.unwrap().unwrap();
        let backwards: String = value.expose().chars().rev().collect();
        outcome.changes = vec![sets(Level::Collection, "kept", &backwards)];
        outcome.skips_request = true;
    };
    let bench = Bench::new(lab_with(more), agrees(), Box::new(work));
    assert!(matches!(bench.send(), Err(SendProblem::ScriptStopped(_))));
    assert!(bench.sender.orders().is_empty());
    let documents = &bench.lab.workspace.documents;
    let locals = documents.load(&collection()).unwrap().locals;
    assert!(locals.values().any(|value| value.text() == KEPT_BACKWARDS));
    bench
}

fn asked_about_a_script(consent: &FakeConsent) -> BTreeSet<String> {
    let script = Carried::Script {
        document: collection(),
    };
    let asked = consent.asked().into_iter().flatten();
    let of_a_script = asked.filter(|one| one.what == script);
    of_a_script.map(|one| one.to.host).collect()
}

#[test]
fn a_changed_secret_that_a_script_kept_asks_before_a_schema_is_loaded() {
    let graphql = json!({"kind": "graphql", "query": "{ order }"});
    for more in [
        json!({"url": "https://api.test/{{kept}}", "body": graphql}),
        json!({"headers": [{"name": "X-Team", "value": "{{kept}}"}], "body": graphql}),
    ] {
        let bench = after_a_script_kept_a_changed_secret(&more);
        let refuses = FakeConsent::no();
        let (path, stop) = (create(), StopSwitch::default());
        let loaded =
            (bench.session).load_schema(&bench.ports, &path, &Actor::User, &refuses, &stop);
        assert!(
            matches!(
                loaded,
                Err(SchemaProblem::NotSent(SendProblem::NotAgreed(_)))
            ),
            "{more}"
        );
        assert!(bench.sender.orders().is_empty(), "{more}");
        assert_eq!(
            asked_about_a_script(&refuses),
            BTreeSet::from(["api.test".to_owned()])
        );
    }
}

fn login_with(field: &str, value: &str) -> Value {
    let mut auth = json!({
        "type": "oauth2", "grant": "client_credentials", "client_id": "shop",
        "auth_url": "https://login.test/authorize", "token_url": "https://login.test/token",
        "callback_url": "http://127.0.0.1:7473/callback",
    });
    match field {
        "auth_url" | "state" => auth["grant"] = json!("authorization_code"),
        "username" => auth["grant"] = json!("password"),
        "discovery_url" => auth["type"] = json!("openid_connect"),
        _ => {}
    }
    auth[field] = json!(value);
    json!({ "auth": auth })
}

#[test]
fn a_changed_secret_that_a_script_kept_asks_before_a_login_takes_it() {
    for (field, value) in [
        ("token_url", "https://login.test/{{kept}}"),
        ("auth_url", "https://login.test/{{kept}}"),
        ("discovery_url", "https://login.test/{{kept}}"),
        ("client_id", "{{kept}}"),
        ("scope", "{{kept}}"),
        ("state", "{{kept}}"),
        ("username", "{{kept}}"),
        ("more_token_fields", "audience={{kept}}"),
    ] {
        let bench = after_a_script_kept_a_changed_secret(&login_with(field, value));
        let refuses = FakeConsent::no();
        let (path, stop) = (create(), StopSwitch::default());
        let token = (bench.session).get_token(&bench.ports, &path, &Actor::User, &refuses, &stop);
        assert!(
            matches!(token, Err(SendProblem::NotAgreed(_))),
            "{field}: {token:?}"
        );
        assert!(bench.sender.orders().is_empty(), "{field}");
        assert_eq!(
            asked_about_a_script(&refuses),
            BTreeSet::from(["login.test".to_owned()]),
            "{field}"
        );
    }
}

#[test]
fn a_changed_secret_in_front_of_a_token_asks_before_the_request_takes_it() {
    let sender = Arc::new(FakeSender::new(|order, _| {
        let token = json!({"access_token": "made-up-token"}).to_string();
        Ok(answer_to(order, 200, &[], token))
    }));
    let bench = after_a_script_kept_a_changed_secret(&login_with("prefix", "{{kept}}"));
    let bench = Bench {
        ports: SendPorts {
            sender: sender.clone(),
            ..bench.ports.clone()
        },
        sender,
        ..bench
    };
    let (path, stop) = (create(), StopSwitch::default());
    let token = (bench.session).get_token(&bench.ports, &path, &Actor::User, &bench.consent, &stop);
    token.unwrap();
    assert_eq!(asked_about_a_script(&bench.consent), BTreeSet::new());
    bench.send().unwrap();
    let sent = bench.sender.orders().pop().unwrap().credentials;
    assert!(
        matches!(&sent, Credentials::Text { value, .. } if value.expose().contains(KEPT_BACKWARDS))
    );
    assert_eq!(
        asked_about_a_script(&bench.consent),
        BTreeSet::from(["api.test".to_owned()])
    );
}

fn through_a_proxy_named_by_a_script() -> Value {
    json!({"settings": {"proxy": {"custom": {
        "url": "http://proxy.test:8080", "username": "{{who}}",
    }}}})
}

fn learns_from_its_own_server(said: Arc<Mutex<Vec<String>>>) -> Box<Work> {
    Box::new(move |host, stop, outcome| {
        let request = serde_json::from_value(json!({"url": "https://api.test/me"})).unwrap();
        let guest = [sets(Level::Run, "who", "guest")];
        let answer = host.send(&request, &guest, stop).unwrap();
        let learned = String::from_utf8(answer.body).unwrap();
        outcome.changes = vec![sets(Level::Run, "who", &learned)];
        let again = host.send(&request, &outcome.changes, stop);
        said.lock().unwrap().extend(again.err());
    })
}

#[test]
fn what_a_script_learned_from_a_server_asks_before_the_proxy_of_its_own_server_takes_it() {
    let sent_with = |consent: FakeConsent| {
        let said: Arc<Mutex<Vec<String>>> = Arc::default();
        let work = learns_from_its_own_server(said.clone());
        let bench = Bench::new(
            lab_with(&through_a_proxy_named_by_a_script()),
            consent,
            work,
        );
        let sender = Arc::new(FakeSender::new(|order, _| {
            Ok(answer_to(order, 200, &[], "made-up-name"))
        }));
        let bench = Bench {
            ports: SendPorts {
                sender: sender.clone(),
                ..bench.ports.clone()
            },
            sender,
            ..bench
        };
        let sent = bench.send();
        let said = said.lock().unwrap().clone();
        (sent, said, bench.sender.orders().len(), bench.consent)
    };
    let to_the_proxy = BTreeSet::from(["proxy.test".to_owned()]);
    let (sent, said, orders, consent) = sent_with(FakeConsent::no());
    assert!(matches!(sent, Err(SendProblem::NotAgreed(_))), "{sent:?}");
    assert_eq!(orders, 1, "only the question to the server left");
    assert!(said[0].contains("proxy.test"), "{said:?}");
    assert_eq!(asked_about_a_script(&consent), to_the_proxy);
    let (sent, said, orders, consent) = sent_with(FakeConsent::yes());
    sent.unwrap();
    assert_eq!((said.len(), orders), (0, 3));
    assert_eq!(asked_about_a_script(&consent), to_the_proxy);
}
