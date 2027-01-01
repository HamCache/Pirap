use std::sync::Arc;

use pirap_application::SendPorts;
use pirap_application::ports::{Credentials, SendOrder, StopSwitch};
use pirap_application::session::{NewName, Place, TreeItem, TreeKind, WorkspaceSession};
use pirap_application::testing::{FakeConsent, FakeSender, send_ports};
use pirap_domain::{Actor, Delivery, DocPath, Document};

use crate::lab::{Lab, dev, environment};

pub const SECRET: &str = "blue-horse-7";

pub fn path(text: &str) -> DocPath {
    text.parse().unwrap()
}

pub fn orders() -> DocPath {
    path("collections/orders/collection.yaml")
}

pub fn users() -> DocPath {
    path("collections/users/collection.yaml")
}

pub fn create() -> DocPath {
    path("collections/orders/create.yaml")
}

pub fn list() -> DocPath {
    path("collections/orders/list.yaml")
}

pub fn returns() -> DocPath {
    path("collections/orders/returns/folder.yaml")
}

pub fn refund() -> DocPath {
    path("collections/orders/returns/refund.yaml")
}

pub fn get() -> DocPath {
    path("collections/users/get.yaml")
}

pub fn request(json: &str) -> Document {
    Document::Request(Box::new(serde_json::from_str(json).unwrap()))
}

pub fn collection(json: &str) -> Document {
    Document::Collection(serde_json::from_str(json).unwrap())
}

pub fn folder(json: &str) -> Document {
    Document::Folder(serde_json::from_str(json).unwrap())
}

pub fn new_name(text: &str) -> NewName {
    NewName::parse(text).unwrap()
}

pub fn shop() -> Lab {
    let lab = Lab::new([
        (
            orders(),
            collection(
                r#"{"name":"Orders","order":["returns","list.yaml"],"variables":[
                    {"name":"x_api_key","value":"of-orders"},
                    {"name":"host","value":"http://{{domain}}"},
                    {"name":"domain","value":"orders.test"},
                    {"name":"login","secret":true}]}"#,
            ),
        ),
        (
            create(),
            request(
                r#"{"name":"Create","method":"POST","url":"{{host}}/new",
                    "headers":[{"name":"X-Api-Key","value":"{{x_api_key}}"}],
                    "auth":{"type":"bearer","token":"{{login}}"}}"#,
            ),
        ),
        (
            list(),
            request(r#"{"name":"List","url":"http://a.test/list"}"#),
        ),
        (returns(), folder(r#"{"name":"Returns"}"#)),
        (
            refund(),
            request(r#"{"method":"POST","url":"http://a.test/refund"}"#),
        ),
        (
            users(),
            collection(r#"{"name":"Users","variables":[{"name":"x_api_key","value":"of-users"}]}"#),
        ),
        (
            get(),
            request(r#"{"name":"Get","url":"http://a.test/get"}"#),
        ),
        (dev(), environment(&[("stage", "dev")])),
    ]);
    lab.put_secret(&orders(), "login", SECRET);
    lab
}

pub fn shown(session: &WorkspaceSession) -> Vec<String> {
    session.tree().iter().map(line).collect()
}

fn line(item: &TreeItem) -> String {
    let what = match &item.kind {
        TreeKind::Collection => "#".to_owned(),
        TreeKind::Folder => "/".to_owned(),
        TreeKind::Request { method } => method.clone(),
    };
    format!("{}{what} {}", "  ".repeat(item.depth), item.name)
}

pub fn move_to(session: &WorkspaceSession, item: &DocPath, place: &Place) -> DocPath {
    session
        .move_in_tree(item, place, &Actor::User)
        .unwrap()
        .path
}

pub fn received(session: &WorkspaceSession, request: &DocPath) -> String {
    let sender = Arc::new(FakeSender::default());
    send_with(session, &sender, request);
    let order = sender.orders().pop().unwrap();
    let credentials = match &order.credentials {
        Credentials::Text { value, .. } => value.expose().to_owned(),
        _ => "none".to_owned(),
    };
    let SendOrder {
        method,
        url,
        headers,
        ..
    } = &order;
    format!("{method} {url} {headers:?} {credentials}")
}

pub fn asked_about(session: &WorkspaceSession, request: &DocPath) -> Vec<Delivery> {
    send_with(session, &Arc::default(), request)
}

fn ports_with(sender: &Arc<FakeSender>) -> SendPorts {
    SendPorts {
        sender: sender.clone(),
        ..send_ports()
    }
}

pub fn log_in(
    session: &WorkspaceSession,
    sender: &Arc<FakeSender>,
    request: &DocPath,
) -> Vec<Delivery> {
    let ports = ports_with(sender);
    let (consent, stop) = (FakeConsent::yes(), StopSwitch::default());
    let token = session.get_token(&ports, request, &Actor::User, &consent, &stop);
    assert!(token.unwrap().is_there);
    consent.asked().concat()
}

pub fn send_with(
    session: &WorkspaceSession,
    sender: &Arc<FakeSender>,
    request: &DocPath,
) -> Vec<Delivery> {
    let ports = ports_with(sender);
    let (consent, stop) = (FakeConsent::yes(), StopSwitch::default());
    let sent = session.send(&ports, request, &Actor::User, &consent, &stop);
    sent.unwrap();
    consent.asked().concat()
}
