use std::sync::Arc;

use pirap_application::ports::{Proxy, SendOrder};
use pirap_application::session::{NewName, WorkspaceSession};
use pirap_application::testing::FakeSender;
use pirap_domain::request::Request;
use pirap_domain::{Actor, DocPath, Document, Group, SecretSlot, SecretValue};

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
