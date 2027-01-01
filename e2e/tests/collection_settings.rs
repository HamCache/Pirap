#![expect(clippy::unwrap_used, reason = "a failed step of a test should stop it")]

#[path = "../../packages/net/tests/common/mod.rs"]
mod common;
mod support;

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use pirap_application::session::{CertificatePart, NewName, WorkspaceSession};
use pirap_application::testing::FakeConsent;
use pirap_application::{SendPorts, SendProblem, SentAnswer};
use pirap_domain::request::{ProxyChoice, Request};
use pirap_domain::{
    Actor, Carried, CertificateId, CertificateOfARow, DocPath, Document, SecretSlot, SecretValue,
};

use common::certificates::{Rules, acceptor, write_pem};
use common::{Server, answer, http, ok};
use support::shop::{real_ports, send};
use support::{
    TestFolder, assert_index_is_clean, commit_all, files_that_hold, git, open, save_now, start,
    write,
};

const PASSPHRASE: &str = "made-up-passphrase-4c1e";
const PASSWORD: &str = "made-up-password-9d27";
const UNANSWERED: &str = "http://orders.test/x";

fn path(text: &str) -> DocPath {
    text.parse().unwrap()
}

fn orders() -> DocPath {
    path("collections/orders/collection.yaml")
}

fn outer() -> DocPath {
    path("collections/orders/refunds/folder.yaml")
}

fn inner() -> DocPath {
    path("collections/orders/refunds/late/folder.yaml")
}

fn ports() -> SendPorts {
    SendPorts {
        sender: Arc::new(http()),
        ..real_ports()
    }
}

fn sent(session: &WorkspaceSession, document: &DocPath) -> Result<SentAnswer, SendProblem> {
    send(session, &ports(), document, &FakeConsent::yes())
}

fn level(name: &str, proxy: &Server) -> String {
    format!(
        "pirap: 1\nheaders:\n- name: X-Level\n  value: {name}\nauth:\n  type: bearer\n  \
         token: from-{name}\nproxy:\n  custom:\n    url: {}\n    bypass:\n    - 127.0.0.1\n",
        proxy.url("")
    )
}

fn request(url: &str, more: &str) -> String {
    format!("pirap: 1\nmethod: GET\nurl: '{url}'\n{more}")
}

fn level_seen(server: &Server) -> (String, String, bool) {
    let seen = server.seen().pop().unwrap();
    let header = |name: &str| seen.header(name).unwrap_or_default().to_owned();
    let has_the_header_of_the_collection = seen.header("X-Tenant").is_some();
    (
        header("X-Level"),
        header("Authorization"),
        has_the_header_of_the_collection,
    )
}

fn from(level: &str) -> (String, String, bool) {
    (level.to_owned(), format!("Bearer from-{level}"), true)
}

#[test]
fn header_auth_and_proxy_come_from_the_nearest_level_that_has_them() {
    let (app_folder, folder) = (TestFolder::new("app"), TestFolder::new("levels"));
    let [of_the_collection, of_the_outer, of_the_inner, direct] =
        [(); 4].map(|()| Server::start(|_| ok("{}")));
    let collection = level("collection", &of_the_collection).replace(
        "headers:\n",
        "headers:\n- name: X-Tenant\n  value: shop\n- name: X-Off\n  value: '1'\n  \
         enabled: false\n",
    );
    let own = "headers:\n- name: X-Level\n  value: request\n- name: X-Tenant\n  value: ''\n  \
               enabled: false\nauth:\n  type: bearer\n  token: from-request\nsettings:\n  \
               proxy: 'off'\n";
    for (file, text) in [
        ("collection.yaml", collection),
        ("list.yaml", request(UNANSWERED, "")),
        ("skips.yaml", request(&direct.url("/skips"), "")),
        ("refunds/folder.yaml", level("outer", &of_the_outer)),
        ("refunds/late/folder.yaml", level("inner", &of_the_inner)),
        ("refunds/late/get.yaml", request(UNANSWERED, "")),
        ("refunds/late/own.yaml", request(&direct.url("/own"), own)),
    ] {
        write(
            folder.path(),
            &format!("pirap/collections/orders/{file}"),
            &text,
        );
    }
    let session = open(&start(app_folder.path()), folder.path());
    let get = path("collections/orders/refunds/late/get.yaml");

    sent(&session, &path("collections/orders/refunds/late/own.yaml")).unwrap();
    let of_the_request = (
        "request".to_owned(),
        "Bearer from-request".to_owned(),
        false,
    );
    assert_eq!(level_seen(&direct), of_the_request);

    for (name, server, group) in [
        ("inner", &of_the_inner, Some(inner())),
        ("outer", &of_the_outer, Some(outer())),
        ("collection", &of_the_collection, None),
    ] {
        sent(&session, &get).unwrap();
        assert_eq!(server.seen().len(), 1, "{name}");
        assert_eq!(level_seen(server), from(name));
        assert!(server.only().line.contains(UNANSWERED), "{name}");
        assert_eq!(server.only().header("X-Off"), None);
        if let Some(group) = group {
            session
                .edit_group(&group, |group| {
                    group.headers.clear();
                    group.auth = None;
                    group.proxy = ProxyChoice::Inherit;
                })
                .unwrap();
        }
    }

    sent(&session, &path("collections/orders/skips.yaml")).unwrap();
    assert_eq!(level_seen(&direct), from("collection"));
    assert_eq!(of_the_collection.seen().len(), 1);
}

#[test]
fn what_a_group_gives_to_new_requests_leaves_the_others_alone() {
    let (app_folder, folder) = (TestFolder::new("app"), TestFolder::new("presets"));
    let presets = "pirap: 1\npresets:\n  method: PUT\n  url: '{{base}}/new'\n";
    let in_the_folder = "pirap: 1\npresets:\n  url: '{{base}}/late'\n";
    let old = request("http://orders.test/old", "");
    let old_file = "pirap/collections/orders/refunds/late/old.yaml";
    for (file, text) in [
        ("pirap/collections/orders/collection.yaml", presets),
        ("pirap/collections/orders/refunds/folder.yaml", "pirap: 1\n"),
        (
            "pirap/collections/orders/refunds/late/folder.yaml",
            in_the_folder,
        ),
        (old_file, &old),
    ] {
        write(folder.path(), file, text);
    }
    let session = open(&start(app_folder.path()), folder.path());
    let made = |into: &DocPath| {
        let name = NewName::parse("Made").unwrap();
        let path = session.create_request(into, &name, &Actor::User).unwrap();
        let Request { method, url, .. } = session.request(&path).unwrap();
        (method, url)
    };
    let both = |url: &str| ("PUT".to_owned(), format!("{{{{base}}}}{url}"));
    assert_eq!(made(&inner()), both("/late"));
    assert_eq!(made(&outer()), both("/new"));
    assert_eq!(made(&orders()), both("/new"));
    assert_eq!(fs::read_to_string(folder.join(old_file)).unwrap(), old);
}

struct Paid {
    folder: TestFolder,
    keys: TestFolder,
    _app: TestFolder,
    session: Arc<WorkspaceSession>,
    pay: Server,
    other: Arc<Server>,
}

const PAY: &str = "collections/orders/pay.yaml";

fn asking() -> Rules {
    Rules {
        asks_for_a_certificate: true,
        ..Rules::default()
    }
}

fn pay_row() -> CertificateId {
    CertificateId::parse("pay").unwrap()
}

impl Paid {
    fn new() -> Self {
        let other = Arc::new(Server::tls(acceptor(asking()), |_| ok("{}")));
        let elsewhere = format!("https://127.0.0.1:{}/to", other.address.port());
        let pay = Server::tls(acceptor(asking()), move |seen| {
            if seen.line.contains("/away") {
                answer("302 Found", &[("Location", &elsewhere)], "")
            } else {
                ok("{}")
            }
        });
        let plain = Server::start(|_| ok("{}"));
        let [_app, folder, keys] = ["app", "paid", "keys"].map(TestFolder::new);
        let collection = "pirap: 1\nname: Orders\nproxy:\n  custom:\n    url: http://127.0.0.1:9\n    \
                          username: ann\n    bypass:\n    - localhost\n    - 127.0.0.1\n\
                          client_certificates:\n- id: pay\n  host: localhost\n  kind: pem\n\
                          variables:\n- name: api_key\n  secret: true\n";
        let script = "scripts:\n  before_request: |\n    \
                      pm.collectionVariables.set('seen', 'yes');\n    \
                      pm.collectionVariables.clear();\n";
        let port = plain.address.port();
        for (file, text) in [
            ("collection.yaml", collection.to_owned()),
            ("pay.yaml", request(&pay.tls_url("/pay"), "")),
            ("away.yaml", request(&pay.tls_url("/away"), "")),
            (
                "plain.yaml",
                request(&format!("http://localhost:{port}/"), ""),
            ),
            ("script.yaml", request(&plain.url("/"), script)),
            ("named.yaml", request(&plain.url("/{{localhost}}"), "")),
            (
                "refunds/folder.yaml",
                "pirap: 1\nname: Refunds\nvariables:\n- name: refund_key\n  secret: true\n"
                    .to_owned(),
            ),
        ] {
            write(
                folder.path(),
                &format!("pirap/collections/orders/{file}"),
                &text,
            );
        }
        git(folder.path(), &["init", "-q"]);
        let session = open(&start(_app.path()), folder.path());
        Self {
            folder,
            keys,
            _app,
            session,
            pay,
            other,
        }
    }

    fn choose_the_files(&self) -> (PathBuf, PathBuf) {
        let (certificate, key) = write_pem(self.keys.path(), Some(PASSPHRASE));
        for (part, file) in [
            (CertificatePart::Certificate, &certificate),
            (CertificatePart::Key, &key),
        ] {
            self.session
                .choose_certificate_file(&orders(), &pay_row(), part, file)
                .unwrap();
        }
        for (slot, value) in [
            (SecretSlot::certificate_of_a_row(&pay_row()), PASSPHRASE),
            (SecretSlot::proxy_password(), PASSWORD),
        ] {
            self.session
                .set_secret_field(&orders(), &slot, SecretValue::new(value))
                .unwrap();
        }
        save_now(&self.session, &orders());
        (certificate, key)
    }

    fn has_the_files(&self) -> bool {
        are_the_files_here(&self.session)
    }

    fn pays_without_a_question(&self) {
        let before = self.pay.seen().len();
        send(&self.session, &ports(), &path(PAY), &FakeConsent::no()).unwrap();
        assert_eq!(self.pay.seen().len(), before + 1);
    }

    fn sends_nothing_without_the_files(&self) {
        let before = self.pay.seen().len();
        let missing = SendProblem::NoCertificateFiles {
            collection: orders(),
            host: "localhost".to_owned(),
        };
        assert_eq!(sent(&self.session, &path(PAY)).unwrap_err(), missing);
        assert_eq!(self.pay.seen().len(), before);
    }
}

fn are_the_files_here(session: &WorkspaceSession) -> bool {
    let rows = session.certificate_files(&orders()).unwrap();
    rows.iter().all(|row| row.are_here)
}

fn secrets_listed(session: &WorkspaceSession) -> Vec<(String, bool)> {
    let secrets = session.secrets_of_a_collection(&orders()).into_iter();
    secrets
        .map(|secret| (format!("{} {}", secret.title, secret.slot), secret.is_here))
        .collect()
}

#[test]
fn a_certificate_goes_to_its_host_over_https_only_and_is_remembered_for_its_row() {
    let paid = Paid::new();
    paid.sends_nothing_without_the_files();
    let (certificate, _) = paid.choose_the_files();

    let consent = FakeConsent::yes();
    send(&paid.session, &ports(), &path(PAY), &consent).unwrap();
    let asked = consent.asked().concat();
    let of_the_row = asked.iter().find_map(|delivery| match &delivery.what {
        Carried::Certificate { row, file, .. } => Some((row.clone(), file.clone(), &delivery.to)),
        _ => None,
    });
    let (row, file, to) = of_the_row.unwrap();
    let expected = CertificateOfARow {
        id: pay_row(),
        host: "localhost".to_owned(),
    };
    assert_eq!(row, Some(expected));
    assert_eq!(Path::new(&file), certificate);
    assert_eq!((&*to.host, to.port), ("localhost", paid.pay.address.port()));
    paid.pays_without_a_question();

    let nobody = FakeConsent::no();
    let plain = path("collections/orders/plain.yaml");
    send(&paid.session, &ports(), &plain, &nobody).unwrap();

    let before = paid.pay.seen().len();
    let away = sent(&paid.session, &path("collections/orders/away.yaml"));
    assert!(matches!(away, Err(SendProblem::NotAnswered { .. })));
    assert_eq!(paid.pay.seen().len(), before + 1);
    assert!(paid.other.seen().is_empty());
}

#[test]
fn the_files_of_a_certificate_stay_through_scripts_names_and_changes_of_the_tree() {
    let paid = Paid::new();
    let (certificate, key) = paid.choose_the_files();
    sent(&paid.session, &path(PAY)).unwrap();

    sent(&paid.session, &path("collections/orders/script.yaml")).unwrap();
    assert!(paid.has_the_files());

    let name = NewName::parse("certificates").unwrap();
    let made = paid
        .session
        .create_request(&orders(), &name, &Actor::User)
        .unwrap();
    assert_ne!(made.file_stem(), "certificates");
    paid.session.delete_in_tree(&made, &Actor::User).unwrap();
    assert!(paid.has_the_files());

    let name = NewName::parse("Renamed").unwrap();
    paid.session
        .rename_in_tree(&orders(), &name, &Actor::User)
        .unwrap();
    assert!(paid.has_the_files());
    paid.pays_without_a_question();

    let named = path("collections/orders/named.yaml");
    let refused = sent(&paid.session, &named).unwrap_err();
    assert!(matches!(refused, SendProblem::Missing(_)), "{refused}");
    let keys = paid.keys.path().to_str().unwrap();
    assert!(!format!("{refused:?} {refused}").contains(keys));

    fs::remove_file(&key).unwrap();
    assert!(!paid.has_the_files());
    paid.sends_nothing_without_the_files();
    assert!(certificate.exists());
}

#[test]
fn a_fresh_clone_lists_every_secret_it_misses_and_git_holds_none() {
    let paid = Paid::new();
    let (certificate, key) = paid.choose_the_files();
    sent(&paid.session, &path(PAY)).unwrap();
    let here = [
        ("Orders variables/api_key", false),
        ("Orders proxy/password", true),
        ("Orders certificate/pay", true),
        ("Refunds variables/refund_key", false),
    ];
    let listed = |rows: [(&str, bool); 4]| rows.map(|(text, is_here)| (text.to_owned(), is_here));
    assert_eq!(secrets_listed(&paid.session), listed(here));

    let root = paid.folder.path();
    commit_all(root, "with a Collection");
    let files = [&certificate, &key].map(|file| file.to_str().unwrap());
    assert_index_is_clean(root, &[PASSPHRASE, PASSWORD, files[0], files[1]]);
    for file in files {
        for holder in files_that_hold(&root.join("pirap/collections"), file) {
            assert!(holder.ends_with("certificates.local"), "{holder:?}");
        }
    }

    let [app_folder, clone] = ["app", "clone"].map(TestFolder::new);
    let from = root.to_str().unwrap();
    git(clone.path(), &["clone", "-q", from, "."]);
    let session = open(&start(app_folder.path()), clone.path());
    assert_eq!(
        secrets_listed(&session),
        listed(here.map(|(text, _)| (text, false)))
    );
    assert!(!are_the_files_here(&session));
    let group = session.group(&orders()).unwrap();
    assert_eq!(Document::Collection(group).secret_fields().len(), 2);
}

#[test]
fn a_certificate_row_that_is_removed_leaves_nothing_behind() {
    let paid = Paid::new();
    let (certificate, _) = paid.choose_the_files();
    sent(&paid.session, &path(PAY)).unwrap();
    let before = paid.pay.seen().len();

    paid.session
        .remove_certificate_row(&orders(), &pay_row())
        .unwrap();
    save_now(&paid.session, &orders());

    let without = sent(&paid.session, &path(PAY));
    assert!(matches!(without, Err(SendProblem::NotAnswered { .. })));
    assert_eq!(paid.pay.seen().len(), before);
    let collections = paid.folder.join("pirap/collections");
    for gone in [PASSPHRASE, certificate.to_str().unwrap()] {
        assert_eq!(files_that_hold(&collections, gone), Vec::<PathBuf>::new());
    }
    let listed = secrets_listed(&paid.session);
    assert!(listed.contains(&("Orders proxy/password".to_owned(), true)));
}
