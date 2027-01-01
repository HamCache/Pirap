use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex};
use std::thread;

use pirap_application::ports::{
    AppStoreError, Certificate, Credentials, DocumentStore, LoadedPackages, PackageCall,
    PackagePorts, PackageQuestion, PackageRefusal, PackageRegistries, Payload, Proxy, ScriptError,
    ScriptEvent, ScriptHost, ScriptMoment, ScriptOutcome, ScriptValue, SendError, SendOrder,
    StopSwitch, StoreError, ValueChange, WatchEvent, WhyNoPackage,
};
use pirap_application::session::WorkspaceSession;
use pirap_application::testing::{
    FakeConsent, FakeScripts, FakeSender, MemoryPackages, RecordingWatcher, answer_to, outcome_of,
};
use pirap_application::{SendPorts, SendProblem, SentAnswer};
use pirap_domain::{
    Actor, Address, Cookies, Level, LockedPackage, MOST_PACKAGE_BYTES, PackageChecksum, PackageId,
    PackageLock, RegistryError, SecretSlot, SecretValue, Timestamp, WrongPackage,
};
use serde_json::{Value, json};

use crate::lab::{Lab, head};
use crate::sending::{collection, create, ports, request};

const NPM: &str = "https://registry.npmjs.org";
const JSR: &str = "https://npm.jsr.io";
const API: &str = "https://api.test/orders";
const KEPT: &str = "blue-horse-7";
const KEPT_BACKWARDS: &str = "7-esroh-eulb";
const SETS: &str = "sets a value for this run";

type Answers = BTreeMap<String, (u16, Vec<u8>)>;
type Loaded = Result<LoadedPackages, PackageRefusal>;

struct Offer {
    registry: &'static str,
    name: &'static str,
    content: String,
    size: Option<u64>,
    needs: Value,
    archive: String,
    promised: String,
}

fn offer(registry: &'static str, name: &'static str) -> Offer {
    let content = format!("the code of {name}");
    Offer {
        registry,
        name,
        size: Some(content.len() as u64),
        needs: json!({}),
        archive: format!("{registry}/{name}/-/1.0.0.tgz"),
        promised: content.clone(),
        content,
    }
}

fn answers_of(offers: impl IntoIterator<Item = Offer>) -> Answers {
    let mut answers = Answers::new();
    for offer in offers {
        let checksum = PackageChecksum::of(offer.promised.as_bytes()).to_string();
        let description = json!({
            "dist-tags": {"latest": "1.0.0"},
            "versions": {"1.0.0": {
                "dist": {
                    "tarball": offer.archive, "integrity": checksum, "unpackedSize": offer.size,
                },
                "dependencies": offer.needs,
            }},
        });
        let url = format!("{}/{}", offer.registry, offer.name);
        answers.insert(url, (200, description.to_string().into_bytes()));
        answers.insert(offer.archive, (200, offer.content.into_bytes()));
    }
    answers
}

fn two() -> Answers {
    let first = Offer {
        needs: json!({"b": "^1.0.0"}),
        ..offer(NPM, "a")
    };
    answers_of([first, offer(NPM, "b")])
}

fn id(text: &str) -> PackageId {
    text.parse().unwrap()
}

struct Bench {
    lab: Lab,
    session: Arc<WorkspaceSession>,
    sender: Arc<FakeSender>,
    watcher: Arc<RecordingWatcher>,
    store: Arc<MemoryPackages>,
    loaded: Arc<Mutex<Vec<Loaded>>>,
    ports: SendPorts,
    consent: FakeConsent,
    actor: Actor,
    stop: StopSwitch,
}

fn shop() -> Lab {
    lab_with(
        &json!({"name": "Orders"}),
        &json!({
            "name": "Create order", "url": API, "scripts": {"before_request": "own before"},
        }),
    )
}

fn lab_with(group: &Value, own: &Value) -> Lab {
    let group = serde_json::from_value(group.clone()).unwrap();
    Lab::new([
        (collection(), pirap_domain::Document::Collection(group)),
        (create(), request(&own.to_string())),
    ])
}

fn agrees() -> FakeConsent {
    FakeConsent::yes().on_packages(|_, _| true)
}

fn call(typed: &str) -> PackageCall {
    PackageCall {
        typed: typed.to_owned(),
        line: Some(3),
    }
}

impl Bench {
    fn new(lab: Lab, answers: Answers, consent: FakeConsent, typed: &str) -> Self {
        Self::answering(lab, consent, typed, move |order, _| {
            let (status, body) = answers.get(&order.url).cloned().unwrap_or((404, vec![]));
            Ok(answer_to(order, status, &[], body))
        })
    }

    fn answering(
        lab: Lab,
        consent: FakeConsent,
        typed: &str,
        answer: impl Fn(&SendOrder, &StopSwitch) -> Result<pirap_application::ports::Answer, SendError>
        + Send
        + Sync
        + 'static,
    ) -> Self {
        let sender = Arc::new(FakeSender::new(move |order, stop| {
            if order.url == API {
                Ok(answer_to(order, 200, &[], ""))
            } else {
                answer(order, stop)
            }
        }));
        let loaded: Arc<Mutex<Vec<Loaded>>> = Arc::default();
        let (seen, typed) = (loaded.clone(), typed.to_owned());
        let scripts = FakeScripts::new(move |order, host, stop| {
            let mut outcome = outcome_of(order);
            if order.source == SETS {
                outcome.changes = vec![ValueChange {
                    level: Level::Run,
                    name: "who".to_owned(),
                    value: Some(ScriptValue::from(KEPT_BACKWARDS)),
                }];
                return outcome;
            }
            let one = host.package(&call(&typed), stop);
            seen.lock().unwrap().push(one.clone());
            fail_with(&mut outcome, one);
            outcome
        });
        let (watcher, store): (Arc<RecordingWatcher>, Arc<MemoryPackages>) = Default::default();
        let ports = SendPorts {
            scripts: Arc::new(scripts),
            watcher: watcher.clone(),
            packages: PackagePorts {
                store: store.clone(),
                registries: PackageRegistries::default(),
            },
            ..ports(&sender)
        };
        Self {
            session: lab.open(),
            lab,
            sender,
            watcher,
            store,
            loaded,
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

    fn load(&self) -> LoadedPackages {
        self.send().unwrap();
        self.loaded.lock().unwrap().pop().unwrap().unwrap()
    }

    fn refusal(&self) -> PackageRefusal {
        let sent = self.send();
        assert!(sent.is_err(), "the request is not sent: {sent:?}");
        assert!(!self.urls().contains(&API.to_owned()));
        self.loaded.lock().unwrap().pop().unwrap().unwrap_err()
    }

    fn urls(&self) -> Vec<String> {
        let orders = self.sender.orders().into_iter();
        orders.map(|order| order.url).collect()
    }

    fn questions(&self) -> Vec<PackageQuestion> {
        self.consent.asked_for_packages()
    }

    fn lock(&self) -> PackageLock {
        let documents = &self.lab.workspace.documents;
        documents.load_package_lock().unwrap()
    }

    fn put_in_the_lock(&self, package: &str, content: &str, size: u64) {
        lock_package(&*self.lab.workspace.documents, package, content, size);
    }

    fn kept_nothing(&self) -> bool {
        self.lock().is_empty() && self.store.kept() == 0
    }
}

fn lock_package(documents: &dyn DocumentStore, package: &str, content: &str, size: u64) {
    let locked = LockedPackage {
        checksum: PackageChecksum::of(content.as_bytes()),
        size,
        dependencies: BTreeMap::new(),
    };
    documents
        .change_package_lock(&|lock| lock.add(id(package), locked.clone()))
        .unwrap();
}

fn fail_with(outcome: &mut ScriptOutcome, loaded: Loaded) {
    outcome.error = loaded.err().map(|refusal| ScriptError {
        fault: refusal.into(),
        line: Some(3),
        column: None,
    });
}

#[test]
fn no_means_that_nothing_is_downloaded_and_the_next_send_asks_again() {
    let consent = FakeConsent::yes();
    let bench = Bench::new(shop(), two(), consent, "npm:a@1.0.0");
    assert_eq!(bench.refusal(), PackageRefusal::Declined(id("npm:a@1.0.0")));
    let descriptions = [format!("{NPM}/a"), format!("{NPM}/b")];
    assert_eq!(bench.urls(), descriptions);
    assert!(bench.kept_nothing());
    let questions = bench.questions();
    assert_eq!(questions.len(), 1);
    let question = &questions[0];
    assert_eq!(question.script.document, create());
    assert_eq!(question.script.title, "Create order");
    assert_eq!(question.script.moment, ScriptMoment::BeforeRequest);
    assert_eq!(question.line, Some(3));
    assert_eq!(question.wanted, id("npm:a@1.0.0"));
    let listed = question.packages.iter();
    let listed: Vec<_> = listed.map(|one| (one.id.clone(), one.size)).collect();
    let both = [(id("npm:a@1.0.0"), Some(13)), (id("npm:b@1.0.0"), Some(13))];
    assert_eq!(listed, both);
    assert_eq!(
        question.hosts,
        BTreeSet::from(["registry.npmjs.org".to_owned()])
    );
    assert_eq!(
        (question.size, question.used, question.most),
        (26, 0, MOST_PACKAGE_BYTES)
    );
    bench.refusal();
    assert_eq!(bench.questions().len(), 2);
}

#[test]
fn a_yes_downloads_once_and_the_lock_answers_every_later_time() {
    let bench = Bench::new(shop(), two(), agrees(), "npm:a@1.0.0");
    let loaded = bench.load();
    assert_eq!(loaded.wanted, id("npm:a@1.0.0"));
    let code = |loaded: &LoadedPackages, package: &str| {
        let files = &loaded.packages[&id(package)].files;
        String::from_utf8(files.0["index.js"].clone()).unwrap()
    };
    assert_eq!(code(&loaded, "npm:a@1.0.0"), "the code of a");
    assert_eq!(code(&loaded, "npm:b@1.0.0"), "the code of b");
    let needs = &loaded.packages[&id("npm:a@1.0.0")].dependencies;
    assert_eq!(needs["b"], id("npm:b@1.0.0"));
    let locked = bench.lock();
    let b = locked.get(&id("npm:b@1.0.0")).unwrap();
    assert_eq!(b.checksum, PackageChecksum::of(b"the code of b"));
    assert_eq!((b.size, locked.iter().count()), (13, 2));
    let asked_first = bench.urls().len();
    let again = bench.load();
    assert_eq!(again, loaded);
    assert_eq!(bench.questions().len(), 1);
    assert_eq!(bench.urls().len(), asked_first + 1, "only the request");
    let robot = Bench {
        actor: Actor::Mcp {
            client: "robot".parse().unwrap(),
        },
        ..bench
    };
    assert_eq!(robot.load(), loaded);
}

#[test]
fn another_computer_with_the_same_lock_asks_and_downloads_again() {
    let bench = Bench::new(shop(), two(), agrees(), "npm:a@1.0.0");
    bench.load();
    let lock = bench.lock();
    bench.store.forget_all();
    bench.load();
    let questions = bench.questions();
    assert_eq!(questions.len(), 2);
    assert_eq!((questions[1].size, questions[1].used), (26, 0));
    assert_eq!(bench.lock(), lock);
    assert_eq!(bench.store.kept(), 2);
}

#[test]
fn a_download_tells_which_package_arrives_and_its_bytes() {
    let bench = Bench::new(shop(), two(), agrees(), "npm:a@1.0.0");
    bench.send().unwrap();
    let events = bench.watcher.events().into_iter();
    let told = events.filter_map(|event| match event {
        ScriptEvent::Downloading(one) => Some((
            one.package.to_string(),
            (one.number, one.of),
            (one.bytes, one.size),
        )),
        ScriptEvent::Printed(_) | ScriptEvent::Tested(_) | ScriptEvent::Wrote(_) => None,
    });
    let of = |package: &str, number, bytes| {
        let package = format!("npm:{package}@1.0.0");
        (package, (number, 2), (bytes, Some(13)))
    };
    let wanted = [of("a", 1, 0), of("a", 1, 13), of("b", 2, 0), of("b", 2, 13)];
    assert_eq!(told.collect::<Vec<_>>(), wanted);
}

#[test]
fn a_package_that_differs_from_the_registry_keeps_none_of_them() {
    let first = Offer {
        needs: json!({"b": "1.0.0"}),
        ..offer(NPM, "a")
    };
    let changed = Offer {
        content: "something else".to_owned(),
        ..offer(NPM, "b")
    };
    let answers = answers_of([first, changed]);
    let bench = Bench::new(shop(), answers, agrees(), "npm:a@1.0.0");
    let differs = PackageRefusal::ChecksumDiffers {
        package: id("npm:b@1.0.0"),
        saved: PackageChecksum::of(b"the code of b"),
        received: PackageChecksum::of(b"something else"),
    };
    assert_eq!(bench.refusal(), differs);
    assert!(bench.kept_nothing());
}

#[test]
fn a_package_that_differs_from_the_lock_is_refused_and_the_lock_stays() {
    let answers = answers_of([offer(NPM, "a")]);
    let bench = Bench::new(shop(), answers, agrees(), "npm:a@1.0.0");
    bench.put_in_the_lock("npm:a@1.0.0", "the code of last year", 21);
    let before = bench.lock();
    let differs = PackageRefusal::ChecksumDiffers {
        package: id("npm:a@1.0.0"),
        saved: PackageChecksum::of(b"the code of last year"),
        received: PackageChecksum::of(b"the code of a"),
    };
    assert_eq!(bench.refusal(), differs);
    assert_eq!(bench.lock(), before);
    assert_eq!(bench.store.kept(), 0);
}

#[test]
fn packages_over_the_limit_are_refused_before_the_question() {
    let bench = Bench::new(shop(), two(), agrees(), "npm:a@1.0.0");
    bench.put_in_the_lock("npm:big@1.0.0", "big", MOST_PACKAGE_BYTES - 25);
    let too_large = PackageRefusal::TooLarge {
        package: id("npm:a@1.0.0"),
        size: Some(26),
        present: MOST_PACKAGE_BYTES - 25,
        most: MOST_PACKAGE_BYTES,
    };
    assert_eq!(bench.refusal(), too_large);
    assert!(bench.questions().is_empty());
    assert!(!bench.urls().iter().any(|url| url.ends_with(".tgz")));
    bench.put_in_the_lock("npm:big@1.0.0", "big", MOST_PACKAGE_BYTES - 26);
    bench.load();
    assert_eq!(bench.questions()[0].used, MOST_PACKAGE_BYTES - 26);
}

#[test]
fn a_package_that_is_larger_than_it_said_keeps_nothing() {
    for size in [Some(1), None] {
        let liar = Offer {
            size,
            ..offer(NPM, "a")
        };
        let bench = Bench::new(shop(), answers_of([liar]), agrees(), "npm:a@1.0.0");
        bench.put_in_the_lock("npm:big@1.0.0", "big", MOST_PACKAGE_BYTES - 12);
        let too_large = PackageRefusal::TooLarge {
            package: id("npm:a@1.0.0"),
            size: None,
            present: MOST_PACKAGE_BYTES - 12,
            most: MOST_PACKAGE_BYTES,
        };
        assert_eq!(bench.refusal(), too_large);
        assert_eq!(bench.questions()[0].packages[0].size, size);
        assert_eq!(bench.lock().iter().count(), 1);
        assert_eq!(bench.store.kept(), 0);
    }
}

#[test]
fn what_the_registry_does_not_have_is_named() {
    let lacks = |typed: &str| Bench::new(shop(), two(), agrees(), typed).refusal();
    let name = |text: &str| id(text).name;
    assert_eq!(
        lacks("npm:c@1.0.0"),
        PackageRefusal::NotFound(name("npm:c@1.0.0"))
    );
    let no_version = RegistryError::NoSuchVersion {
        name: name("npm:a@1.0.0"),
        wanted: "9.9.9".to_owned(),
    };
    assert_eq!(lacks("npm:a@9.9.9"), PackageRefusal::NotPlanned(no_version));
}

#[test]
fn a_registry_that_does_not_answer_keeps_nothing() {
    let why = |answer: fn(&SendOrder) -> Result<_, SendError>, url: &'static str| {
        let answers = two();
        let bench = Bench::answering(shop(), agrees(), "npm:a@1.0.0", move |order, _| {
            if order.url.ends_with(url) {
                return answer(order);
            }
            let (status, body) = answers[&order.url].clone();
            Ok(answer_to(order, status, &[], body))
        });
        let refusal = bench.refusal();
        assert!(bench.kept_nothing());
        let PackageRefusal::NoAnswer { package, why } = refusal else {
            panic!("{refusal:?}");
        };
        assert_eq!(package, id("npm:b@1.0.0").name);
        why
    };
    let busy = |order: &SendOrder| Ok(answer_to(order, 503, &[], "the code of b"));
    assert_eq!(why(busy, "/b"), WhyNoPackage::Status(503));
    assert_eq!(why(busy, "b/-/1.0.0.tgz"), WhyNoPackage::Status(503));
    assert_eq!(
        why(|_| Err(SendError::ConnectionLost), "b/-/1.0.0.tgz"),
        WhyNoPackage::NotSent(SendError::ConnectionLost)
    );
}

#[test]
fn stop_during_a_download_keeps_nothing_and_sends_nothing() {
    for fails in [true, false] {
        let answers = two();
        let bench = Bench::answering(shop(), agrees(), "npm:a@1.0.0", move |order, stop| {
            if order.url.ends_with("b/-/1.0.0.tgz") {
                stop.stop();
                if fails {
                    return Err(SendError::Stopped);
                }
            }
            let (status, body) = answers[&order.url].clone();
            Ok(answer_to(order, status, &[], body))
        });
        assert_eq!(bench.refusal(), PackageRefusal::Stopped);
        assert_eq!(bench.urls().len(), 4);
        assert!(bench.kept_nothing());
    }
}

#[test]
fn stop_while_the_question_is_open_downloads_nothing() {
    let consent = FakeConsent::yes().on_packages(|_, stop| {
        stop.stop();
        true
    });
    let bench = Bench::new(shop(), two(), consent, "npm:a@1.0.0");
    assert_eq!(bench.refusal(), PackageRefusal::Stopped);
    assert_eq!(bench.urls().len(), 2);
    assert!(bench.kept_nothing());
}

#[test]
fn an_actor_that_is_not_the_user_is_refused_and_nobody_is_asked() {
    let bench = Bench::new(shop(), two(), agrees(), "npm:a@1.0.0");
    let bench = Bench {
        actor: Actor::Mcp {
            client: "robot".parse().unwrap(),
        },
        ..bench
    };
    let only_the_user = PackageRefusal::OnlyTheUser(id("npm:a@1.0.0"));
    assert_eq!(bench.refusal(), only_the_user);
    assert!(bench.questions().is_empty());
    assert!(bench.urls().is_empty());
    assert!(bench.kept_nothing());
}

#[test]
fn text_that_holds_a_secret_never_leaves() {
    for typed in [
        format!("npm:{KEPT}@1.0.0"),
        format!("npm:a@{KEPT}"),
        format!("@team/{KEPT}"),
    ] {
        let lab = shop();
        let documents = &lab.workspace.documents;
        documents
            .change_vault(&|values| {
                values.insert("key".to_owned(), SecretValue::new(KEPT));
            })
            .unwrap();
        let bench = Bench::new(lab, two(), agrees(), &typed);
        let problem = bench.send().unwrap_err();
        let refusal = bench.loaded.lock().unwrap().pop().unwrap().unwrap_err();
        assert_eq!(refusal, PackageRefusal::HoldsASecret);
        assert!(bench.urls().is_empty());
        assert!(bench.questions().is_empty());
        let shown = format!("{problem} {problem:?} {:?}", bench.watcher.events());
        assert!(!shown.contains(KEPT));
        assert!(!bench.lab.history_text().contains(KEPT));
        assert!(!format!("{:?}", call(&typed)).contains(KEPT));
    }
}

#[test]
fn a_registry_gets_no_cookie_auth_header_certificate_or_private_value() {
    let group = json!({
        "name": "Orders", "auth": {"type": "bearer", "token": KEPT},
        "headers": [{"name": "X-Key", "value": KEPT}],
        "client_certificates": [{"id": "all", "host": "*.npmjs.org", "kind": "pem"}],
        "variables": [{"name": "a", "value": KEPT}],
    });
    let own = json!({
        "url": API, "headers": [{"name": "X-Own", "value": KEPT}],
        "scripts": {"before_request": "own before"},
        "settings": {"verify_tls": false},
    });
    let filled_in = Offer {
        archive: format!("{NPM}/a/-/{{{{a}}}}.tgz"),
        ..offer(NPM, "a")
    };
    let answers = answers_of([filled_in]);
    let bench = Bench::new(lab_with(&group, &own), answers, agrees(), "npm:a@1.0.0");
    let cookie = |cookies: &mut Cookies| {
        let from = Address::of(NPM).unwrap();
        let now = Timestamp::from_millis(0);
        cookies.take("cart=7", &from, now).unwrap();
    };
    bench.session.change_cookies(cookie).unwrap();
    bench.load();
    let orders = bench.sender.orders();
    assert_eq!(orders.len(), 3);
    for order in &orders[..2] {
        assert!(order.url.starts_with(NPM));
        assert_eq!(order.method, "GET");
        assert_eq!(order.headers, []);
        assert_eq!(order.credentials, Credentials::None);
        assert_eq!(order.payload, Payload::Empty);
        assert!(order.cookies.is_none());
        assert_eq!(order.settings.client_certificate, None::<Certificate>);
        assert!(!order.settings.follow_redirects);
        assert!(order.settings.verify_tls, "a registry is always checked");
        assert!(!format!("{order:?}").contains(KEPT));
        assert!(!order.url.contains(KEPT));
    }
    assert_eq!(bench.sender.cookie_headers()[..2], [None, None]);
}

#[test]
fn a_registry_is_reached_through_the_proxy_after_its_password_was_agreed() {
    let own = json!({
        "url": API, "scripts": {"before_request": "own before"},
        "settings": {"proxy": {"custom": {"url": "http://proxy.test:8080", "username": "me"}}},
    });
    let with_a_proxy = |consent| {
        let lab = lab_with(&json!({"name": "Orders"}), &own);
        let bench = Bench::new(lab, two(), consent, "npm:a@1.0.0");
        let slot = SecretSlot::proxy_password();
        let password = SecretValue::new(KEPT);
        bench
            .session
            .set_secret_field(&create(), &slot, password)
            .unwrap();
        bench
    };
    let bench = with_a_proxy(FakeConsent::no().on_packages(|_, _| true));
    assert_eq!(bench.refusal(), PackageRefusal::Declined(id("npm:a@1.0.0")));
    assert!(bench.urls().is_empty(), "the proxy got no password");
    let bench = with_a_proxy(agrees());
    bench.load();
    let first = &bench.sender.orders()[0];
    assert!(
        matches!(&first.settings.proxy, Proxy::Custom { password, .. }
        if password.expose() == KEPT)
    );
    let asked = &bench.consent.asked()[0];
    assert!(format!("{asked:?}").contains("proxy.test"));
}

fn shop_with_a_proxy_named_by_a_script(has_a_secret: bool) -> Lab {
    let secret = json!([{"name": "token", "secret": true}]);
    let variables = if has_a_secret { secret } else { json!([]) };
    let lab = lab_with(
        &json!({"name": "Orders", "variables": variables, "scripts": {"before_request": SETS}}),
        &json!({
            "url": API, "scripts": {"before_request": "own before"},
            "settings": {"proxy": {"custom": {
                "url": "http://proxy.test:8080", "username": "{{who}}",
            }}},
        }),
    );
    if has_a_secret {
        lab.put_secret(&collection(), "token", KEPT);
    }
    lab
}

fn hosts_asked(consent: &FakeConsent) -> BTreeSet<String> {
    let asked = consent.asked().into_iter().flatten();
    asked.map(|one| one.to.host).collect()
}

#[test]
fn what_a_script_made_of_a_secret_asks_before_the_proxy_of_a_registry_takes_it() {
    let with = |has_a_secret, consent: FakeConsent| {
        let lab = shop_with_a_proxy_named_by_a_script(has_a_secret);
        Bench::new(lab, two(), consent, "npm:a@1.0.0")
    };
    let bench = with(true, FakeConsent::no().on_packages(|_, _| true));
    assert_eq!(bench.refusal(), PackageRefusal::Declined(id("npm:a@1.0.0")));
    assert!(bench.urls().is_empty(), "the proxy got no connection");
    assert!(hosts_asked(&bench.consent).contains("proxy.test"));
    let bench = with(true, agrees());
    bench.load();
    let first = &bench.sender.orders()[0];
    assert_eq!(first.url, format!("{NPM}/a"));
    assert!(
        matches!(&first.settings.proxy, Proxy::Custom { username, .. }
        if username == KEPT_BACKWARDS)
    );
    let bench = with(false, agrees());
    bench.load();
    assert_eq!(hosts_asked(&bench.consent), BTreeSet::new());
}

#[test]
fn a_name_that_may_hide_a_secret_asks_before_a_registry_hears_it() {
    let npm = "registry.npmjs.org".to_owned();
    let jsr = "npm.jsr.io".to_owned();
    for (typed, hosts) in [
        (format!("npm:{KEPT_BACKWARDS}@1.0.0"), vec![npm.clone()]),
        (format!("jsr:@shop/{KEPT_BACKWARDS}@1.0.0"), vec![jsr, npm]),
    ] {
        let lab = lab_with(
            &json!({"name": "Orders", "variables": [{"name": "token", "secret": true}]}),
            &json!({"url": API, "scripts": {"before_request": "own before"}}),
        );
        lab.put_secret(&collection(), "token", KEPT);
        let refuses = FakeConsent::no().on_packages(|_, _| true);
        let bench = Bench::new(lab, two(), refuses, &typed);
        assert_eq!(bench.refusal(), PackageRefusal::Declined(id(&typed)));
        assert!(bench.urls().is_empty(), "{typed}");
        assert_eq!(hosts_asked(&bench.consent), hosts.into_iter().collect());
    }
}

fn whose_answers_take(
    answers: Answers,
    bytes_of: impl Fn(&str) -> u64 + Send + Sync + 'static,
) -> Bench {
    Bench::answering(shop(), agrees(), "npm:a@1.0.0", move |order, _| {
        let (status, body) = answers.get(&order.url).cloned().unwrap();
        let mut answer = answer_to(order, status, &[], body);
        answer.body_size = bytes_of(&order.url);
        Ok(answer)
    })
}

fn too_long(package: &str, most: u64) -> PackageRefusal {
    PackageRefusal::NoAnswer {
        package: id(package).name,
        why: WhyNoPackage::LongerThan(most),
    }
}

#[test]
fn all_archives_of_one_download_share_the_limit() {
    let with = |bytes| {
        whose_answers_take(
            two(),
            move |url| {
                if url.ends_with(".tgz") { bytes } else { 1 }
            },
        )
    };
    let bench = with(MOST_PACKAGE_BYTES / 2 + 1);
    let refusal = bench.refusal();
    assert_eq!(refusal, too_long("npm:b@1.0.0", MOST_PACKAGE_BYTES));
    assert!(bench.kept_nothing());
    with(MOST_PACKAGE_BYTES / 2).load();
}

#[test]
fn all_descriptions_of_one_package_share_a_limit() {
    const MIB: u64 = 1024 * 1024;
    let names = ["a", "b", "c", "d", "e"];
    let chain = || {
        answers_of(names.iter().enumerate().map(|(place, name)| {
            let next = names.get(place + 1);
            Offer {
                needs: next.map_or(json!({}), |next| json!({ *next: "1.0.0" })),
                ..offer(NPM, name)
            }
        }))
    };
    let with = |bytes| {
        whose_answers_take(
            chain(),
            move |url| {
                if url.ends_with(".tgz") { 1 } else { bytes }
            },
        )
    };
    let bench = with(52 * MIB);
    assert_eq!(bench.refusal(), too_long("npm:e@1.0.0", 256 * MIB));
    assert!(bench.questions().is_empty());
    let bench = with(65 * MIB);
    assert_eq!(bench.refusal(), too_long("npm:a@1.0.0", 64 * MIB));
    with(51 * MIB).load();
}

#[test]
fn an_archive_outside_its_registry_is_refused_before_the_question() {
    for archive in [
        "https://elsewhere.test/a.tgz",
        "https://registry.npmjs.org@elsewhere.test/a.tgz",
        "https://registry.npmjs.org.elsewhere.test/a.tgz",
        "http://registry.npmjs.org/a.tgz",
    ] {
        let elsewhere = Offer {
            archive: archive.to_owned(),
            ..offer(NPM, "a")
        };
        let bench = Bench::new(shop(), answers_of([elsewhere]), agrees(), "npm:a@1.0.0");
        let outside = PackageRefusal::OutsideItsRegistry(id("npm:a@1.0.0"));
        assert_eq!(bench.refusal(), outside);
        assert!(bench.questions().is_empty());
        assert_eq!(bench.urls(), [format!("{NPM}/a")]);
    }
}

#[test]
fn a_package_of_jsr_and_the_npm_package_it_needs_come_from_their_own_registries() {
    let of_jsr = Offer {
        needs: json!({"b": "1.0.0"}),
        ..offer(JSR, "@jsr/std__path")
    };
    let answers = answers_of([of_jsr, offer(NPM, "b")]);
    let bench = Bench::new(shop(), answers, agrees(), "jsr:@std/path@1.0.0");
    assert_eq!(bench.load().packages.len(), 2);
    let hosts = ["npm.jsr.io", "registry.npmjs.org"].map(str::to_owned);
    assert_eq!(bench.questions()[0].hosts, BTreeSet::from(hosts));
}

#[test]
fn a_text_that_is_no_exact_package_says_how_to_write_it() {
    let wrong = |typed: &str| {
        let bench = Bench::new(shop(), two(), agrees(), typed);
        let refusal = bench.refusal();
        assert!(bench.urls().is_empty());
        refusal
    };
    let no_version = WrongPackage::NoExactVersion {
        typed: "npm:a@^1.0.0".to_owned(),
        example: "npm:a@1.0.0".to_owned(),
    };
    assert_eq!(wrong("npm:a@^1.0.0"), PackageRefusal::Wrong(no_version));
    let of_a_team = WrongPackage::OfATeam("@team/tools".to_owned());
    assert_eq!(wrong("@team/tools"), PackageRefusal::Wrong(of_a_team));
}

#[test]
fn usual_names_are_not_taken_for_secrets() {
    for typed in [
        "npm:lodash@4.17.21",
        "npm:crypto-js@4.2.0",
        "npm:@faker-js/faker@9.0.0-alpha.1",
        "npm:jsonwebtoken@9.0.2",
        "jsr:@std/encoding@1.0.5",
    ] {
        let bench = Bench::new(shop(), Answers::new(), agrees(), typed);
        let not_found = PackageRefusal::NotFound(id(typed).name);
        assert_eq!(bench.refusal(), not_found);
    }
}

#[test]
fn a_store_that_refuses_leaves_the_lock_as_it_was() {
    let bench = Bench::new(shop(), two(), agrees(), "npm:a@1.0.0");
    let full = AppStoreError::Io {
        path: "packages".into(),
        kind: std::io::ErrorKind::StorageFull,
    };
    bench.store.refuse(Some(full.clone()));
    assert_eq!(bench.refusal(), PackageRefusal::Failed(full.to_string()));
    assert!(bench.kept_nothing());
    bench.store.refuse(None);
    let documents = &bench.lab.workspace.documents;
    let error = StoreError::Permission("packages.lock.yaml".into());
    documents.refuse_package_lock(Some(error.clone()));
    assert_eq!(bench.refusal(), PackageRefusal::Failed(error.to_string()));
    documents.refuse_package_lock(None);
    assert!(bench.kept_nothing());
}

#[test]
fn a_branch_that_changed_during_the_download_gets_no_package() {
    let (lab, answers) = (shop(), two());
    let workspace = lab.workspace.clone();
    let bench = Bench::answering(lab, agrees(), "npm:a@1.0.0", move |order, _| {
        if order.url.ends_with("b/-/1.0.0.tgz") {
            workspace.git.switch_to(head("feature"));
            workspace
                .watcher
                .send(&WatchEvent::HeadMoved(head("feature")));
        }
        let (status, body) = answers[&order.url].clone();
        Ok(answer_to(order, status, &[], body))
    });
    assert!(matches!(bench.refusal(), PackageRefusal::Failed(_)));
    assert!(bench.kept_nothing());
}

#[test]
fn a_lock_that_changed_during_the_download_is_checked_again() {
    let during_the_download = |package: &'static str, content: &'static str, size: u64| {
        let (lab, answers) = (shop(), two());
        let workspace = lab.workspace.clone();
        let bench = Bench::answering(lab, agrees(), "npm:a@1.0.0", move |order, _| {
            if order.url.ends_with("b/-/1.0.0.tgz") {
                lock_package(&*workspace.documents, package, content, size);
            }
            let (status, body) = answers[&order.url].clone();
            Ok(answer_to(order, status, &[], body))
        });
        let refusal = bench.refusal();
        assert_eq!(bench.lock().iter().count(), 1);
        assert_eq!(bench.store.kept(), 0);
        refusal
    };
    let differs = PackageRefusal::ChecksumDiffers {
        package: id("npm:a@1.0.0"),
        saved: PackageChecksum::of(b"pulled"),
        received: PackageChecksum::of(b"the code of a"),
    };
    assert_eq!(during_the_download("npm:a@1.0.0", "pulled", 6), differs);
    let present = MOST_PACKAGE_BYTES - 25;
    let too_large = PackageRefusal::TooLarge {
        package: id("npm:a@1.0.0"),
        size: Some(26),
        present,
        most: MOST_PACKAGE_BYTES,
    };
    assert_eq!(
        during_the_download("npm:c@1.0.0", "pulled", present),
        too_large
    );
}

#[test]
fn two_calls_at_once_ask_one_question_and_download_once() {
    let bench = Bench::new(shop(), two(), agrees(), "npm:a@1.0.0");
    let scripts = FakeScripts::new(|order, host: &dyn ScriptHost, stop| {
        let get = || host.package(&call("npm:a@1.0.0"), stop).unwrap();
        thread::scope(|scope| {
            let other = scope.spawn(get);
            assert_eq!(get(), other.join().unwrap());
        });
        outcome_of(order)
    });
    let bench = Bench {
        ports: SendPorts {
            scripts: Arc::new(scripts),
            ..bench.ports.clone()
        },
        ..bench
    };
    bench.send().unwrap();
    assert_eq!(bench.questions().len(), 1);
    assert_eq!(bench.urls().len(), 5);
}

#[test]
fn history_and_events_hold_no_text_of_a_package() {
    let bench = Bench::new(shop(), two(), agrees(), "npm:a@1.0.0");
    let loaded = bench.load();
    let shown = format!("{loaded:?} {:?}", bench.watcher.events());
    assert!(!shown.contains("the code of"));
    assert!(!bench.lab.history_text().contains("the code of"));
}

fn npm_that_needs_jsr() -> Answers {
    let of_npm = Offer {
        needs: json!({"@jsr/std__path": "1.0.0"}),
        ..offer(NPM, "a")
    };
    answers_of([of_npm, offer(JSR, "@jsr/std__path")])
}

#[test]
fn a_registry_that_the_question_did_not_name_is_asked_about_before_it_hears_a_name() {
    let with_a_secret = || {
        let lab = lab_with(
            &json!({"name": "Orders", "variables": [{"name": "token", "secret": true}]}),
            &json!({"url": API, "scripts": {"before_request": "own before"}}),
        );
        lab.put_secret(&collection(), "token", KEPT);
        lab
    };
    let only_npm = FakeConsent::new(|new, _| new.iter().all(|one| one.to.host != "npm.jsr.io"));
    let only_npm = only_npm.on_packages(|_, _| true);
    let bench = Bench::new(
        with_a_secret(),
        npm_that_needs_jsr(),
        only_npm,
        "npm:a@1.0.0",
    );
    assert_eq!(bench.refusal(), PackageRefusal::Declined(id("npm:a@1.0.0")));
    assert_eq!(bench.urls(), [format!("{NPM}/a")], "JSR heard nothing");
    let both = ["npm.jsr.io", "registry.npmjs.org"].map(str::to_owned);
    assert_eq!(hosts_asked(&bench.consent), BTreeSet::from(both));
    assert!(bench.kept_nothing());

    let bench = Bench::new(
        with_a_secret(),
        npm_that_needs_jsr(),
        agrees(),
        "npm:a@1.0.0",
    );
    assert_eq!(bench.load().packages.len(), 2);
    let bench = Bench::new(shop(), npm_that_needs_jsr(), agrees(), "npm:a@1.0.0");
    assert_eq!(bench.load().packages.len(), 2);
    assert_eq!(hosts_asked(&bench.consent), BTreeSet::new());
}
