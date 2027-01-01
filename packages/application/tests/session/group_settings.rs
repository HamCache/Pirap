use std::path::Path;
use std::sync::Arc;

use pirap_application::ports::{Certificate, Proxy, SendOrder};
use pirap_application::session::{CertificatePart, NewName, WorkspaceSession};
use pirap_application::testing::FakeSender;
use pirap_application::{FileUse, SendProblem};
use pirap_domain::request::Request;
use pirap_domain::{Actor, CertificateId, DocPath, Document, Group, SecretSlot, SecretValue};

use crate::lab::Lab;
use crate::sending::{collection, create, path, request, send_with};

fn outer() -> DocPath {
    path("collections/orders/new/folder.yaml")
}

fn group(json: &str) -> Group {
    serde_json::from_str(json).unwrap()
}

fn lab(of_the_request: &str, of_the_folder: &str, of_the_collection: &str) -> Lab {
    Lab::new([
        (create(), request(of_the_request)),
        (outer(), Document::Folder(group(of_the_folder))),
        (collection(), Document::Collection(group(of_the_collection))),
    ])
}

fn order_of(session: &WorkspaceSession) -> SendOrder {
    let sender = Arc::new(FakeSender::default());
    send_with(session, &sender).unwrap();
    sender.orders().remove(0)
}

fn headers_of(lab: &Lab) -> Vec<String> {
    let order = order_of(&lab.open());
    let headers = order.headers.iter();
    headers
        .map(|(name, value)| format!("{name}={value}"))
        .collect()
}

#[test]
fn a_header_comes_from_the_request_then_the_folder_then_the_collection() {
    let lab = lab(
        r#"{"url":"http://a.test","headers":[{"name":"x-request","value":"request"}]}"#,
        r#"{"headers":[{"name":"X-Request","value":"folder"},{"name":"x-folder","value":"old"},
                       {"name":"X-FOLDER","value":"folder"}]}"#,
        r#"{"headers":[{"name":"X-Request","value":"c"},{"name":"X-Folder","value":"c"},
                       {"name":"X-Tenant","value":"{{tenant}}"}],
            "variables":[{"name":"tenant","value":"shop"}]}"#,
    );
    assert_eq!(
        headers_of(&lab),
        ["x-request=request", "X-FOLDER=folder", "X-Tenant=shop"]
    );
}

#[test]
fn a_header_that_is_switched_off_nearer_is_not_sent() {
    let of_the_collection = r#"{"headers":[{"name":"X-Row","value":"1"},
        {"name":"X-Name","value":"{{missing}}"},{"name":"X-Folder","value":"1"},
        {"name":"X-Off","value":"1","enabled":false},{"name":"X-Left","value":"1"}]}"#;
    let lab = lab(
        r#"{"url":"http://a.test","added_headers_off":["x-name"],
            "headers":[{"name":"x-row","value":"","enabled":false}]}"#,
        r#"{"headers":[{"name":"x-folder","value":"","enabled":false}]}"#,
        of_the_collection,
    );
    assert_eq!(headers_of(&lab), ["X-Left=1"]);
}

#[test]
fn a_private_header_of_a_collection_is_as_private_as_one_of_the_request() {
    let lab = lab(
        r#"{"url":"http://a.test"}"#,
        "{}",
        r#"{"headers":[{"name":"X-Tenant","value":"{{pass}}"}],
            "variables":[{"name":"pass","secret":true}]}"#,
    );
    lab.put_secret(&collection(), "pass", "made-up-pass");
    let order = order_of(&lab.open());
    assert_eq!(order.private_headers, ["X-Tenant"]);
    assert!(!lab.history_text().contains("made-up-pass"));
}

fn proxy_of(session: &WorkspaceSession) -> String {
    match order_of(session).settings.proxy {
        Proxy::System => "system".to_owned(),
        Proxy::Off => "off".to_owned(),
        Proxy::Custom { url, password, .. } => format!("{url} {}", password.expose()),
    }
}

#[test]
fn the_proxy_of_the_nearest_level_that_has_one_is_used_with_its_own_password() {
    let own = |host: &str| format!(r#"{{"proxy":{{"custom":{{"url":"http://{host}"}}}}}}"#);
    let of_the_request =
        |proxy: &str| format!(r#"{{"url":"http://a.test","settings":{{"timeout_ms":1{proxy}}}}}"#);
    let from = |request: &str, folder: &str| {
        let session = lab(&of_the_request(request), folder, &own("c.test:1")).open();
        for (holder, password) in [
            (collection(), "of-c"),
            (outer(), "of-f"),
            (create(), "of-r"),
        ] {
            let fields = session.secret_fields(&holder);
            if !fields.is_empty() {
                let value = SecretValue::new(password);
                let slot = SecretSlot::proxy_password();
                session.set_secret_field(&holder, &slot, value).unwrap();
            }
        }
        proxy_of(&session)
    };
    assert_eq!(from("", "{}"), "http://c.test:1 of-c");
    assert_eq!(from("", &own("f.test:1")), "http://f.test:1 of-f");
    assert_eq!(from("", r#"{"proxy":"off"}"#), "off");
    assert_eq!(from(r#","proxy":"system""#, &own("f.test:1")), "system");
    let mine = r#","proxy":{"custom":{"url":"http://r.test:1"}}"#;
    assert_eq!(from(mine, &own("f.test:1")), "http://r.test:1 of-r");
}

#[test]
fn the_presets_of_the_nearest_group_fill_a_new_request_only() {
    let old = r#"{"url":"http://a.test"}"#;
    let lab = lab(
        old,
        r#"{"presets":{"url":"{{base}}/new"}}"#,
        r#"{"presets":{"kind":"http","method":"POST","url":"{{base}}/"}}"#,
    );
    let session = lab.open();
    let made = |into: &DocPath, title: &str| {
        let name = NewName::parse(title).unwrap();
        let path = session.create_request(into, &name, &Actor::User).unwrap();
        let (Document::Request(request), _) = lab.on_disk(&path).unwrap() else {
            panic!("a request is made");
        };
        (request.method, request.url)
    };
    let both = |method: &str, url: &str| (method.to_owned(), url.to_owned());
    assert_eq!(made(&outer(), "a"), both("POST", "{{base}}/new"));
    assert_eq!(made(&collection(), "b"), both("POST", "{{base}}/"));
    let (Document::Request(kept), _) = lab.on_disk(&create()).unwrap() else {
        panic!("the old request is a request");
    };
    assert_eq!(*kept, serde_json::from_str::<Request>(old).unwrap());
}

const ROWS: &str = r#"{"client_certificates":[
    {"id":"off","host":"pay.test","kind":"pfx","enabled":false},
    {"id":"pay","host":"pay.test","kind":"pem"},
    {"id":"again","host":"*.test","kind":"pfx"},
    {"id":"gone","host":"gone.example","kind":"pfx"}],
    "variables":[{"name":"host","value":"pay.test"}]}"#;

fn choose(lab: &Lab, session: &WorkspaceSession, row: &str, part: CertificatePart, file: &str) {
    lab.files.put(file, "x");
    let row = CertificateId::parse(row).unwrap();
    session
        .choose_certificate_file(&collection(), &row, part, Path::new(file))
        .unwrap();
}

fn certificate_for(url: &str, settings: &str) -> Result<String, SendProblem> {
    let of_the_request = format!(r#"{{"url":"{url}","settings":{{{settings}}}}}"#);
    let lab = lab(&of_the_request, "{}", ROWS);
    let session = lab.open();
    let pem = [
        (CertificatePart::Certificate, "/keys/pay.pem"),
        (CertificatePart::Key, "/keys/pay.key"),
    ];
    for (part, file) in pem {
        choose(&lab, &session, "pay", part, file);
    }
    choose(
        &lab,
        &session,
        "again",
        CertificatePart::Pfx,
        "/keys/any.p12",
    );
    lab.files.put("/keys/own.p12", "x");
    session
        .choose_file(FileUse::Certificate, Path::new("/keys/own.p12"))
        .unwrap();
    let slot = SecretSlot::certificate_of_a_row(&CertificateId::parse("pay").unwrap());
    let words = SecretValue::new("made-up-words");
    session
        .set_secret_field(&collection(), &slot, words)
        .unwrap();
    let sender = Arc::new(FakeSender::default());
    if let Err(problem) = send_with(&session, &sender) {
        assert!(sender.orders().is_empty());
        return Err(problem);
    }
    assert!(!lab.history_text().contains("made-up-words"));
    Ok(
        match sender.orders().remove(0).settings.client_certificate {
            None => "none".to_owned(),
            Some(Certificate::Pem {
                certificate,
                key,
                passphrase,
            }) => format!(
                "{} {} {}",
                certificate.display(),
                key.display(),
                passphrase.expose()
            ),
            Some(Certificate::Pfx { file, .. }) => file.display().to_string(),
        },
    )
}

#[test]
fn the_topmost_certificate_row_of_the_host_is_used_over_https() {
    let pay = "/keys/pay.pem /keys/pay.key made-up-words";
    for (url, used) in [
        ("https://pay.test/x", pay),
        ("https://{{host}}/x", pay),
        ("http://pay.test/x", "none"),
        ("https://a.pay.test/x", "/keys/any.p12"),
        ("https://other.example/x", "none"),
    ] {
        assert_eq!(certificate_for(url, "").unwrap(), used, "{url}");
    }
}

#[test]
fn the_certificate_of_the_request_goes_before_a_row() {
    let own = r#""client_certificate":{"pfx":{"file":"/keys/own.p12"}}"#;
    let used = certificate_for("https://pay.test/x", own).unwrap();
    assert_eq!(used, "/keys/own.p12");
}

#[test]
fn a_row_without_its_files_stops_only_requests_to_its_host() {
    let missing = SendProblem::NoCertificateFiles {
        collection: collection(),
        host: "gone.example".to_owned(),
    };
    let refused = certificate_for("https://gone.example/x", "").unwrap_err();
    assert_eq!(refused, missing);
}
