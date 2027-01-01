#![expect(clippy::unwrap_used, reason = "a failed step of a test should stop it")]

use std::collections::BTreeSet;
use std::path::Path;
use std::sync::Arc;

use pirap_application::ports::{AppStoreError, SendError, StopSwitch};
use pirap_application::session::{CertificatePart, WorkspaceSession};
use pirap_application::testing::{
    CountingBytes, CountingIds, FakeCallbacks, FakeConsent, FakeScripts, FakeSender, LineCodec,
    ManualClock, MemoryApp, MemoryDocuments, MemoryFiles, MemoryGit, MemoryWorkspace,
    MemoryWorkspaces, RecordingBrowser, RecordingEditor, RecordingWatcher, packages_in_memory,
};
use pirap_application::{App, AppPorts, FileUse, SendPorts, SendProblem, VariableEdit};
use pirap_domain::request::{Body, ClientCertificate, ProxyChoice, ProxyServer, Request};
use pirap_domain::{
    Actor, BranchKey, Carried, CertificateId, ClientName, Delivery, DocPath, Document, Environment,
    Group, Head, SecretSlot, SecretValue, Through, Timestamp, VarName, Variable, WorkspaceRoot,
};

const SHOP: &str = "/work/shop";
const PAY: &str = "/work/pay";

fn path(text: &str) -> DocPath {
    text.parse().unwrap()
}

fn create() -> DocPath {
    path("collections/orders/new/create.yaml")
}

fn folder() -> DocPath {
    path("collections/orders/new/folder.yaml")
}

fn collection() -> DocPath {
    path("collections/orders/collection.yaml")
}

fn group(variable: &Variable) -> Group {
    Group {
        variables: vec![variable.clone()],
        ..Group::default()
    }
}

fn environments() -> [DocPath; 2] {
    ["environments/dev.yaml", "environments/staging.yaml"].map(path)
}

fn name(text: &str) -> VarName {
    VarName::parse(text).unwrap()
}

struct Desk {
    app: App,
    files: Arc<MemoryFiles>,
    store: Arc<MemoryApp>,
}

impl Desk {
    fn new() -> Self {
        let workspaces = MemoryWorkspaces::default();
        let variables = ["token", "other"].map(|text| Variable::secret(name(text)));
        for root in [SHOP, PAY] {
            let environment = || {
                let variables = variables.to_vec();
                Document::Environment(Environment {
                    variables,
                    ..Environment::default()
                })
            };
            let request = Request {
                url: "http://a.test/orders".to_owned(),
                auth: serde_json::from_str(r#"{"type":"bearer","token":"{{token}}"}"#).unwrap(),
                ..Request::default()
            };
            let [dev, staging] = environments();
            let documents = MemoryDocuments::with([
                (create(), Document::Request(Box::new(request))),
                (folder(), Document::Folder(group(&variables[0]))),
                (collection(), Document::Collection(group(&variables[1]))),
                (dev, environment()),
                (staging, environment()),
            ]);
            let head = Head {
                branch: "branch:main".parse::<BranchKey>().unwrap(),
                commit: None,
            };
            let workspace = MemoryWorkspace::new(documents, MemoryGit::at(head));
            workspaces.add(WorkspaceRoot::new(root).unwrap(), workspace);
        }
        let files = Arc::new(MemoryFiles::default());
        files.put("/keys/me.pfx", "x");
        let store = Arc::new(MemoryApp::default());
        Self {
            store: store.clone(),
            files: files.clone(),
            app: App::start(AppPorts {
                workspaces: Arc::new(workspaces),
                store,
                clock: Arc::new(ManualClock::at(Timestamp::from_millis(1))),
                ids: Arc::new(CountingIds::default()),
                editor: Arc::new(RecordingEditor::default()),
                codec: Arc::new(LineCodec),
                files,
            }),
        }
    }

    fn open(&self, folder: &str) -> Arc<WorkspaceSession> {
        let root = WorkspaceRoot::new(folder).unwrap();
        let session = self.app.open(&root, Arc::new(|_| {})).unwrap();
        for environment in environments() {
            for variable in ["token", "other"] {
                let value = SecretValue::new(format!("{variable}-of-{environment}"));
                let name = name(variable);
                let edit = VariableEdit::SetValue { name, value };
                session.edit_variable(&environment, edit).unwrap();
            }
        }
        use_environment(&session, 0);
        session
    }
}

fn use_environment(session: &WorkspaceSession, index: usize) {
    let environment = &environments()[index];
    session
        .switch_environment(Some(environment), &Actor::User)
        .unwrap();
}

fn change(session: &WorkspaceSession, change: impl FnOnce(&mut Request)) {
    let edit = |document: &mut Document| {
        let Document::Request(request) = document else {
            panic!("a request is open");
        };
        change(request);
    };
    session.edit_document(&create(), edit).unwrap();
}

fn ports(sender: FakeSender) -> SendPorts {
    SendPorts {
        sender: Arc::new(sender),
        browser: Arc::new(RecordingBrowser::default()),
        callbacks: Arc::new(FakeCallbacks::new(|_| Ok(Vec::new()))),
        random: Arc::new(CountingBytes::default()),
        scripts: Arc::new(FakeScripts::default()),
        watcher: Arc::new(RecordingWatcher::default()),
        packages: packages_in_memory(),
    }
}

fn send(session: &WorkspaceSession) {
    let ports = ports(FakeSender::default());
    session
        .send(
            &ports,
            &create(),
            &Actor::User,
            &FakeConsent::yes(),
            &StopSwitch::default(),
        )
        .unwrap();
}

fn new(session: &WorkspaceSession) -> BTreeSet<String> {
    let consent = FakeConsent::no();
    let ports = ports(FakeSender::default());
    let stop = StopSwitch::default();
    let sent = session.send(&ports, &create(), &Actor::User, &consent, &stop);
    let asked = consent.asked().concat();
    match sent {
        Ok(_) => assert!(asked.is_empty()),
        Err(problem) => assert_eq!(problem, SendProblem::NotAgreed(asked.clone())),
    }
    asked
        .into_iter()
        .map(|delivery| {
            let what = match delivery.what {
                Carried::Secret { document, slot } => format!("{document} {slot}"),
                Carried::Certificate { file, .. } | Carried::Attached { file, .. } => file,
                Carried::Script { document } => format!("{document} script"),
                Carried::Cookies => "cookies".to_owned(),
            };
            format!("{what} > {}:{}", delivery.to.host, delivery.to.port)
        })
        .collect()
}

fn dev_token_to(place: &str) -> BTreeSet<String> {
    [format!("environments/dev.yaml variables/token > {place}")].into()
}

#[test]
fn a_host_is_known_after_the_user_sent_there_and_only_for_that_secret() {
    let desk = Desk::new();
    let session = desk.open(SHOP);
    assert_eq!(new(&session), dev_token_to("a.test:80"));
    send(&session);
    assert_eq!(new(&session), [].into());
    change(&session, |request| {
        request.url = "http://A.test:80/another/path?q=1".to_owned();
    });
    assert_eq!(new(&session), [].into());

    change(&session, |request| {
        request.url = "http://a.test/orders?key={{other}}".to_owned();
    });
    let other = "environments/dev.yaml variables/other > a.test:80".to_owned();
    assert_eq!(new(&session), [other].into());
}

#[test]
fn another_host_port_or_scheme_is_new() {
    let session = Desk::new().open(SHOP);
    send(&session);
    for (url, place) in [
        ("http://b.test/orders", "b.test:80"),
        ("http://a.test:8080/orders", "a.test:8080"),
        ("https://a.test/orders", "a.test:443"),
        ("https://a.test:80/orders", "a.test:80"),
        ("http://a.test@b.test/orders", "b.test:80"),
    ] {
        change(&session, |request| request.url = url.to_owned());
        assert_eq!(new(&session), dev_token_to(place), "{url}");
    }
}

#[test]
fn another_environment_or_workspace_starts_anew() {
    let desk = Desk::new();
    let session = desk.open(SHOP);
    send(&session);
    use_environment(&session, 1);
    let staging = "environments/staging.yaml variables/token > a.test:80".to_owned();
    assert_eq!(new(&session), [staging].into());
    use_environment(&session, 0);
    assert_eq!(new(&session), [].into());
    assert_eq!(new(&desk.open(PAY)), dev_token_to("a.test:80"));
    assert_eq!(new(&desk.open(SHOP)), [].into());
}

#[test]
fn a_reader_in_the_middle_makes_a_known_host_new() {
    let session = Desk::new().open(SHOP);
    change(&session, |request| {
        request.url = "https://a.test/".to_owned()
    });
    send(&session);
    assert_eq!(new(&session), [].into());
    change(&session, |request| request.settings.verify_tls = false);
    assert_eq!(new(&session), dev_token_to("a.test:443"));
    change(&session, |request| {
        request.settings.verify_tls = true;
        request.settings.proxy = ProxyChoice::Custom(ProxyServer {
            url: "p.test:3128".to_owned(),
            password: "{{other}}".to_owned(),
            ..ProxyServer::default()
        });
    });
    let mut both = dev_token_to("a.test:443");
    both.insert("environments/dev.yaml variables/other > p.test:3128".to_owned());
    assert_eq!(new(&session), both);
    send(&session);
    assert_eq!(new(&session), [].into());
}

#[test]
fn a_secret_is_named_by_the_document_it_comes_from() {
    let session = Desk::new().open(SHOP);
    session.switch_environment(None, &Actor::User).unwrap();
    change(&session, |request| {
        request.url = "http://a.test/{{other}}".to_owned();
    });
    let homes = [(folder(), "token"), (collection(), "other")];
    for (document, variable) in &homes {
        let (name, value) = (name(variable), SecretValue::new("x"));
        let edit = VariableEdit::SetValue { name, value };
        session.edit_variable(document, edit).unwrap();
    }
    let expected =
        homes.map(|(document, variable)| format!("{document} variables/{variable} > a.test:80"));
    assert_eq!(new(&session), expected.into());
}

#[test]
fn a_secret_of_the_auth_form_and_a_certificate_have_their_own_hosts() {
    let session = Desk::new().open(SHOP);
    let certificate = Path::new("/keys/me.pfx");
    let file = session
        .choose_file(FileUse::Certificate, certificate)
        .unwrap();
    let slot = SecretSlot::parse("auth/token").unwrap();
    session
        .set_secret_field(&create(), &slot, SecretValue::new("typed"))
        .unwrap();
    change(&session, |request| {
        request.settings.client_certificate = Some(ClientCertificate::Pfx {
            file,
            passphrase: String::new(),
            extra: Default::default(),
        });
    });
    let both = [
        "collections/orders/new/create.yaml auth/token > a.test:80".to_owned(),
        "/keys/me.pfx > a.test:80".to_owned(),
    ];
    assert_eq!(new(&session), both.into());
    send(&session);
    assert_eq!(new(&session), [].into());
}

fn sent_by(
    session: &WorkspaceSession,
    sender: FakeSender,
    actor: &Actor,
    consent: &FakeConsent,
) -> Result<(), SendProblem> {
    let stop = StopSwitch::default();
    let sent = session.send(&ports(sender), &create(), actor, consent, &stop);
    sent.map(drop)
}

fn untouched() -> FakeSender {
    FakeSender::new(|order, _| panic!("{order:?} is not sent"))
}

#[test]
fn nothing_is_sent_before_the_user_agrees_and_a_yes_is_kept_when_it_is_given() {
    let session = Desk::new().open(SHOP);
    let refused = sent_by(&session, untouched(), &Actor::User, &FakeConsent::no());
    assert!(matches!(refused, Err(SendProblem::NotAgreed(_))));
    assert_eq!(new(&session), dev_token_to("a.test:80"));

    let failing = FakeSender::new(|_, _| Err(SendError::ConnectionLost));
    sent_by(&session, failing, &Actor::User, &FakeConsent::yes()).unwrap_err();
    assert_eq!(new(&session), [].into(), "the token may have arrived");
}

#[test]
fn an_actor_who_is_not_the_user_is_never_asked() {
    let session = Desk::new().open(SHOP);
    let client = ClientName::parse("Codex").unwrap();
    let codex = Actor::Mcp { client };
    let consent = FakeConsent::yes();
    let refused = sent_by(&session, untouched(), &codex, &consent).unwrap_err();
    assert!(matches!(refused, SendProblem::NotAgreed(_)), "{refused:?}");
    assert!(consent.asked().is_empty());
    send(&session);
    sent_by(&session, FakeSender::default(), &codex, &consent).unwrap();
    assert!(consent.asked().is_empty());
}

#[test]
fn a_stop_while_the_user_is_asked_ends_the_send_as_a_stop() {
    let session = Desk::new().open(SHOP);
    let consent = FakeConsent::new(|_, stop| {
        stop.stop();
        false
    });
    let stopped = sent_by(&session, untouched(), &Actor::User, &consent);
    assert!(matches!(
        stopped,
        Err(SendProblem::NotAnswered {
            error: SendError::Stopped,
            ..
        })
    ));
    assert_eq!(new(&session), dev_token_to("a.test:80"));
}

#[test]
fn auth_that_may_go_on_to_other_hosts_is_asked_about_again() {
    let session = Desk::new().open(SHOP);
    send(&session);
    change(&session, |request| {
        request.settings.send_auth_to_other_hosts = true;
    });
    let consent = FakeConsent::no();
    sent_by(&session, untouched(), &Actor::User, &consent).unwrap_err();
    assert!(consent.asked()[0][0].to.sends_auth_to_other_hosts);
    change(&session, |request| {
        request.settings.follow_redirects = false
    });
    assert_eq!(new(&session), [].into());
}

#[test]
fn a_file_that_is_the_body_has_its_own_hosts() {
    let desk = Desk::new();
    let session = desk.open(SHOP);
    let file = Path::new("/keys/me.pfx");
    let file = session.choose_file(FileUse::Body, file).unwrap();
    change(&session, |request| {
        request.auth = None;
        request.body = Body::Binary {
            file,
            extra: Default::default(),
        };
    });
    assert_eq!(
        new(&session),
        ["/keys/me.pfx > a.test:80".to_owned()].into()
    );
    send(&session);
    assert_eq!(new(&session), [].into());
}

#[test]
fn the_password_in_the_address_of_a_proxy_is_never_part_of_the_question() {
    let session = Desk::new().open(SHOP);
    change(&session, |request| {
        request.settings.proxy = ProxyChoice::Custom(ProxyServer {
            url: "http://ann:blue-horse-7@p.test:3128/x".to_owned(),
            ..ProxyServer::default()
        });
    });
    let consent = FakeConsent::no();
    sent_by(&session, untouched(), &Actor::User, &consent).unwrap_err();
    let printed = format!("{:?}", consent.asked());
    assert!(printed.contains("http://p.test:3128"), "{printed}");
    assert!(!printed.contains("blue-horse"), "{printed}");
}

fn asked_with_the_proxy(url: &str) -> Vec<Delivery> {
    let session = Desk::new().open(SHOP);
    change(&session, |request| {
        request.settings.proxy = ProxyChoice::Custom(ProxyServer {
            url: url.to_owned(),
            password: "{{other}}".to_owned(),
            ..ProxyServer::default()
        });
    });
    let consent = FakeConsent::no();
    sent_by(&session, untouched(), &Actor::User, &consent).unwrap_err();
    consent.asked().concat()
}

fn proxy_named_for(url: &str) -> String {
    let asked = asked_with_the_proxy(url);
    let named = asked.iter().find_map(|one| match &one.to.through {
        Through::Proxy { server, .. } => Some(server.clone()),
        Through::NoProxy | Through::TheProxyOfThisComputer => None,
    });
    named.unwrap()
}

fn to_the_proxy(url: &str) -> Delivery {
    let asked = asked_with_the_proxy(url);
    let is_to_it = |one: &Delivery| one.to.through == Through::NoProxy;
    asked.into_iter().find(is_to_it).unwrap()
}

#[test]
fn a_proxy_is_named_by_its_ascii_host_and_its_real_port() {
    for (typed, named) in [
        (
            "http://proxy.c\u{43e}mpany.test",
            "http://proxy.xn--cmpany-wqf.test:80",
        ),
        ("HTTPS://Proxy.test/x", "https://proxy.test:443"),
        ("proxy.test", "http://proxy.test:80"),
        ("http://proxy.test:3128", "http://proxy.test:3128"),
        ("socks5://ann:x@proxy.test", "socks5://proxy.test:1080"),
        ("socks5h://[::1]", "socks5h://[::1]:1080"),
        ("socks5://[::1]:81", "socks5://[::1]:81"),
    ] {
        assert_eq!(proxy_named_for(typed), named, "{typed}");
    }
}

#[test]
fn a_secret_for_a_proxy_is_asked_about_with_the_port_and_the_kind_it_goes_to() {
    for (typed, port) in [
        ("socks5://p.test", 1080),
        ("socks://p.test/x", 1080),
        ("SOCKS5H://ann@p.test", 1080),
        ("socks5://[::1]", 1080),
        ("socks5://p.test:", 80),
        ("socks5://p.test:9050", 9050),
        ("http://p.test", 80),
        ("https://p.test", 443),
    ] {
        assert_eq!(to_the_proxy(typed).to.port, port, "{typed}");
    }
    let [socks, other_socks, http] = [
        "socks5://p.test:1080",
        "socks5h://p.test",
        "http://p.test:1080",
    ]
    .map(|url| to_the_proxy(url).key());
    assert_eq!(socks, other_socks);
    assert_ne!(socks, http);
}

#[test]
fn a_list_that_cannot_be_written_does_not_lose_the_answer() {
    let desk = Desk::new();
    let session = desk.open(SHOP);
    desk.store.refuse_answers(Some(AppStoreError::DiskFull));
    send(&session);
    assert_eq!(new(&session), dev_token_to("a.test:80"));
}

#[test]
fn a_file_says_when_it_is_not_where_the_workspace_seems_to_have_it() {
    let private = "/Users/ann/private/report.pdf";
    let inside = "/work/shop/report.pdf";
    let is_elsewhere = |written: &str, real: &str, purpose: FileUse| {
        let desk = Desk::new();
        desk.files.put(real, "x");
        desk.files
            .link(Path::new(SHOP).join(written), Path::new(real));
        let session = desk.open(SHOP);
        session.choose_file(purpose, Path::new(real)).unwrap();
        change(&session, |request| {
            request.auth = None;
            let file = written.to_owned();
            let extra = Default::default();
            match purpose {
                FileUse::Body => request.body = Body::Binary { file, extra },
                FileUse::Certificate => {
                    request.settings.client_certificate = Some(ClientCertificate::Pfx {
                        file,
                        passphrase: String::new(),
                        extra,
                    });
                }
            }
        });
        let consent = FakeConsent::no();
        sent_by(&session, untouched(), &Actor::User, &consent).unwrap_err();
        let asked = consent.asked().concat();
        let [one] = &asked[..] else {
            panic!("{asked:?}");
        };
        match &one.what {
            Carried::Attached {
                file, is_elsewhere, ..
            }
            | Carried::Certificate {
                file, is_elsewhere, ..
            } => {
                assert_eq!(file, real);
                *is_elsewhere
            }
            other => panic!("{other:?}"),
        }
    };
    for purpose in [FileUse::Body, FileUse::Certificate] {
        for (written, real, expected) in [
            ("report.pdf", inside, false),
            ("report.pdf", private, true),
            ("latest.pdf", inside, true),
            (private, private, true),
            (inside, inside, true),
        ] {
            let said = is_elsewhere(written, real, purpose);
            assert_eq!(said, expected, "{written} {real} {purpose:?}");
        }
    }
}

fn change_group(session: &WorkspaceSession, path: &DocPath, change: impl FnOnce(&mut Group)) {
    let edit = |document: &mut Document| {
        let (Document::Collection(group) | Document::Folder(group)) = document else {
            panic!("a group is open");
        };
        change(group);
    };
    session.edit_document(path, edit).unwrap();
}

fn ask_url(session: &WorkspaceSession, url: &str) -> BTreeSet<String> {
    change(session, |request| {
        url.clone_into(&mut request.url);
        request.auth = None;
    });
    new(session)
}

#[test]
fn a_certificate_of_a_collection_asks_again_for_another_destination_host_or_file() {
    let desk = Desk::new();
    desk.files.put("/keys/new.pfx", "x");
    let session = desk.open(SHOP);
    let rows = r#"[{"id":"pay","host":"*.test","kind":"pfx"}]"#;
    change_group(&session, &collection(), |group| {
        group.client_certificates = serde_json::from_str(rows).unwrap();
    });
    let id = CertificateId::parse("pay").unwrap();
    let choose = |file: &str| {
        let chosen = Path::new(file);
        session
            .choose_certificate_file(&collection(), &id, CertificatePart::Pfx, chosen)
            .unwrap();
    };
    let asks =
        |file: &str, place: &str| -> BTreeSet<String> { [format!("{file} > {place}")].into() };
    choose("/keys/me.pfx");
    let (first, second) = ("https://a.test/orders", "https://b.test/orders");
    let asked = ask_url(&session, first);
    assert_eq!(asked, asks("/keys/me.pfx", "a.test:443"));
    send(&session);
    assert_eq!(new(&session), [].into());

    let asked = ask_url(&session, second);
    assert_eq!(asked, asks("/keys/me.pfx", "b.test:443"));
    assert_eq!(ask_url(&session, first), [].into());

    change_group(&session, &collection(), |group| {
        "a.test".clone_into(&mut group.client_certificates[0].host);
    });
    assert_eq!(new(&session), asks("/keys/me.pfx", "a.test:443"));
    send(&session);

    choose("/keys/new.pfx");
    assert_eq!(new(&session), asks("/keys/new.pfx", "a.test:443"));
}

#[test]
fn a_header_and_a_proxy_password_of_a_group_ask_before_a_new_host() {
    let desk = Desk::new();
    let session = desk.open(SHOP);
    change_group(&session, &collection(), |group| {
        let headers = r#"[{"name":"X-Key","value":"{{other}}"}]"#;
        group.headers = serde_json::from_str(headers).unwrap();
        group.proxy = ProxyChoice::Custom(ProxyServer {
            url: "http://p.test:81".to_owned(),
            username: "ann".to_owned(),
            ..ProxyServer::default()
        });
    });
    let password = SecretValue::new("made-up-password");
    session
        .set_secret_field(&collection(), &SecretSlot::proxy_password(), password)
        .unwrap();
    let header = "environments/dev.yaml variables/other > a.test:80".to_owned();
    let proxy = "collections/orders/collection.yaml proxy/password > p.test:81".to_owned();
    let url = "http://a.test/orders";
    assert_eq!(ask_url(&session, url), [header, proxy].into());
    send(&session);
    assert_eq!(new(&session), [].into());

    let header = "environments/dev.yaml variables/other > b.test:80".to_owned();
    assert_eq!(ask_url(&session, "http://b.test/orders"), [header].into());
}
