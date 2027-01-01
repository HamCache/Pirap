mod support;

use std::fs;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use pirap_application::SendPorts;
use pirap_application::ports::StopSwitch;
use pirap_application::save_guard::Answer;
use pirap_application::session::{SaveOutcome, WorkspaceSession};
use pirap_application::testing::FakeConsent;
use pirap_domain::{Actor, DocKind, DocPath, Document};
use serde_json::{Value, json};

use support::shop::{real_ports, request, send};
use support::{
    TestFolder, answer, assert_only_in_secret_files, environment, git, open, save, save_now, start,
    write,
};

const LONGEST_READ: Duration = Duration::from_secs(20);

#[derive(Clone)]
struct ByteServer {
    address: SocketAddr,
    received: Arc<Mutex<Vec<String>>>,
}

impl ByteServer {
    fn open() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("a port is free");
        let address = listener.local_addr().expect("the port is known");
        let server = Self {
            address,
            received: Arc::default(),
        };
        let received = server.received.clone();
        thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let received = received.clone();
                thread::spawn(move || keep_the_bytes(stream, &received));
            }
        });
        server
    }

    fn url(&self) -> String {
        format!("http://{}", self.address)
    }

    fn take(&self) -> Vec<String> {
        std::mem::take(&mut *self.received.lock().expect("no request panicked"))
    }
}

fn keep_the_bytes(mut stream: TcpStream, received: &Mutex<Vec<String>>) {
    let _ = stream.set_read_timeout(Some(LONGEST_READ));
    let mut bytes = Vec::new();
    let mut block = [0; 4096];
    loop {
        if let Some(length) = length_of_a_request(&bytes) {
            let request: Vec<u8> = bytes.drain(..length).collect();
            let text = String::from_utf8(request).expect("the test sends text");
            received.lock().expect("no request panicked").push(text);
            let body =
                r#"{"access_token":"made-up-login-9","token_type":"Bearer","expires_in":3600}"#;
            let head = "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length";
            let answer = format!("{head}: {}\r\n\r\n{body}", body.len());
            if stream.write_all(answer.as_bytes()).is_err() {
                return;
            }
            continue;
        }
        match stream.read(&mut block) {
            Ok(0) | Err(_) => return,
            Ok(count) => bytes.extend_from_slice(&block[..count]),
        }
    }
}

fn length_of_a_request(bytes: &[u8]) -> Option<usize> {
    let head = bytes.windows(4).position(|four| four == b"\r\n\r\n")? + 4;
    let text = String::from_utf8_lossy(&bytes[..head]).to_ascii_lowercase();
    let body = text
        .lines()
        .find_map(|line| line.strip_prefix("content-length: ")?.parse().ok())
        .unwrap_or(0);
    (bytes.len() >= head + body).then_some(head + body)
}

struct Case {
    name: &'static str,
    request: Value,
    credentials: &'static [&'static str],
}

fn case(name: &'static str, request: Value, credentials: &'static [&'static str]) -> Case {
    Case {
        name,
        request,
        credentials,
    }
}

fn body(kind: &str, fields: Value) -> Value {
    let mut body = fields;
    body["kind"] = json!(kind);
    json!({ "method": "POST", "url": "{{base_url}}/orders", "body": body })
}

fn header(name: &str, value: &str) -> Value {
    json!({ "url": "{{base_url}}/orders", "headers": [{ "name": name, "value": value }] })
}

fn cases(server: &ByteServer) -> Vec<Case> {
    let mut multipart = body(
        "form_data",
        json!({ "rows": [
            { "name": "client_secret", "value": "made-up-multi-1" },
            { "name": "region", "value": "{{region}}" },
        ] }),
    );
    let fixed = "multipart/form-data; boundary=the-same-each-time";
    multipart["headers"] = json!([{ "name": "Content-Type", "value": fixed }]);
    vec![
        case(
            "header",
            header("X-Api-Key", "made-up-header-1"),
            &["made-up-header-1"],
        ),
        case(
            "header-with-a-variable",
            header("X-Api-Key", "made-up-first-{{region}}-made-up-last"),
            &["made-up-first-", "-made-up-last"],
        ),
        case(
            "bearer",
            header("Authorization", "Bearer made-up-bearer-1"),
            &["made-up-bearer-1"],
        ),
        case(
            "basic",
            header("Authorization", "Basic YW5uOm1hZGUtdXAtd29yZA=="),
            &["YW5uOm1hZGUtdXAtd29yZA=="],
        ),
        case(
            "cookie",
            header("Cookie", "theme=dark; session=made-up-cookie-1"),
            &["made-up-cookie-1"],
        ),
        case(
            "query",
            json!({
                "url": "{{base_url}}/orders",
                "params": [{ "name": "api_key", "value": "made-up query+1&%=" }],
            }),
            &["made-up query+1&%="],
        ),
        case(
            "query-in-the-url",
            json!({ "url": "{{base_url}}/orders?page=2&api_key=made-up-query-2" }),
            &["made-up-query-2"],
        ),
        case(
            "password-in-the-url",
            json!({ "url": format!("http://ann:made-up-url-1@{}/orders", server.address) }),
            &["made-up-url-1"],
        ),
        case(
            "json",
            body(
                "raw",
                json!({
                    "language": "json",
                    "text": "{\"region\": \"{{region}}\", \"partner_key\": \"made-up-\\\"json\\\"-\\n\\u0e01-1\"}",
                }),
            ),
            &[r#"made-up-\"json\"-\n\u0e01-1"#],
        ),
        case(
            "form",
            body(
                "urlencoded",
                json!({ "rows": [
                    { "name": "password", "value": "made-up form&=+%1" },
                    { "name": "user", "value": "ann" },
                ] }),
            ),
            &["made-up form&=+%1"],
        ),
        case("multipart", multipart, &["made-up-multi-1"]),
        case(
            "graphql",
            body(
                "graphql",
                json!({
                    "query": "query ($password: String!) { login(password: $password) { id } }",
                    "variables": "{\"password\": \"made-up-\\\"graph\\\"-1\"}",
                }),
            ),
            &[r#"made-up-\"graph\"-1"#],
        ),
        case(
            "text",
            body(
                "raw",
                json!({ "language": "text", "text": "user=ann\npassword=made-up-text-1\n" }),
            ),
            &["made-up-text-1"],
        ),
        case(
            "xml",
            body(
                "raw",
                json!({
                    "language": "xml",
                    "text": "<login><user>ann</user><password>made-up-xml-1</password></login>",
                }),
            ),
            &["made-up-xml-1"],
        ),
        case(
            "proxy",
            json!({
                "url": "http://orders.test/list",
                "settings": { "proxy": { "custom": {
                    "url": format!("http://ann:made-up-proxy-1@{}", server.address),
                } } },
            }),
            &["made-up-proxy-1"],
        ),
        case(
            "more-fields-of-oauth",
            json!({
                "url": "{{base_url}}/orders",
                "auth": {
                    "type": "oauth2",
                    "grant": "client_credentials",
                    "token_url": "{{base_url}}/token",
                    "client_id": "orders-app",
                    "more_token_fields": "audience=orders\nassertion_password=made-up-oauth-1",
                },
            }),
            &["made-up-oauth-1"],
        ),
    ]
}

fn read_request(fields: &Value) -> Document {
    let text = fields.to_string();
    let mut reader = serde_json::Deserializer::from_str(&text);
    Document::read_file(DocKind::Request, &mut reader).expect("the fields are a request")
}

fn type_into(session: &WorkspaceSession, path: &DocPath, document: &Document) {
    session
        .edit_document(path, |open| *open = document.clone())
        .expect("the edit fits");
}

fn sent_in_every_environment(
    session: &WorkspaceSession,
    ports: &SendPorts,
    server: &ByteServer,
    path: &DocPath,
) -> Vec<Vec<String>> {
    let (dev, staging) = (environment("dev"), environment("staging"));
    [None, Some(&dev), Some(&staging)]
        .map(|environment| {
            session
                .switch_environment(environment, &Actor::User)
                .expect("the Environment is there");
            server.take();
            let consent = FakeConsent::yes();
            if session.token(path).is_ok() {
                let stop = StopSwitch::default();
                session
                    .get_token(ports, path, &Actor::User, &consent, &stop)
                    .expect("the server gives a token");
            }
            let sent = send(session, ports, path, &consent);
            assert!(sent.is_ok(), "{path}: {:?}", sent.err());
            server.take()
        })
        .into()
}

fn write_the_workspace(root: &Path, server: &ByteServer) {
    write(
        root,
        "pirap/collections/shop/collection.yaml",
        &format!(
            "pirap: 1\nname: Shop\nvariables:\n- name: base_url\n  value: {}\n- name: region\n  value: bkk\n",
            server.url()
        ),
    );
    write(
        root,
        "pirap/environments/dev.yaml",
        "pirap: 1\nvariables:\n- name: region\n  value: sgp\n",
    );
    write(
        root,
        "pirap/environments/staging.yaml",
        "pirap: 1\nvariables:\n- name: region\n  value: fra\n- name: x_api_key\n  value: of-staging\n- name: password\n  value: of-staging\n",
    );
}

fn yaml(root: &Path, path: &DocPath) -> String {
    fs::read_to_string(root.join("pirap").join(path.as_str())).expect("the file is there")
}

#[test]
fn every_place_of_a_request_asks_first_and_sends_the_same_bytes_after_the_move() {
    let (app_folder, folder) = (TestFolder::new("app"), TestFolder::new("guard-request"));
    let root = folder.path();
    git(root, &["init", "-q"]);
    let server = ByteServer::open();
    write_the_workspace(root, &server);
    let cases = cases(&server);
    for case in &cases {
        write(
            root,
            &format!("pirap/{}", request(case.name)),
            &format!("pirap: 1\nname: {}\n", case.name),
        );
    }
    let session = open(&start(app_folder.path()), root);
    let ports = real_ports();
    let mut sent_before = Vec::new();
    for case in &cases {
        let path = request(case.name);
        type_into(&session, &path, &read_request(&case.request));
        let before = sent_in_every_environment(&session, &ports, &server, &path);
        assert!(before.iter().all(|sent| !sent.is_empty()), "{}", case.name);

        let file = yaml(root, &path);
        let outcome = save(&session, &path);
        assert!(
            matches!(outcome, SaveOutcome::NeedsAnswer(_)),
            "{}: {outcome:?}",
            case.name
        );
        assert_eq!(yaml(root, &path), file, "{}", case.name);
        answer(&session, &path, Answer::KeepSecret);
        for credential in case.credentials {
            assert_only_in_secret_files(root, credential);
        }
        let after = sent_in_every_environment(&session, &ports, &server, &path);
        assert_eq!(after, before, "{}", case.name);
        sent_before.push(before);
    }
    let staging = yaml(root, &environment("staging"));
    assert_eq!(staging.matches("of-staging").count(), 2, "{staging}");
    session.close().expect("everything is written");
    drop(session);

    let session = open(&start(app_folder.path()), root);
    for (case, before) in cases.iter().zip(sent_before) {
        let path = request(case.name);
        let after = sent_in_every_environment(&session, &ports, &server, &path);
        assert_eq!(after, before, "{} after a restart", case.name);
    }
}

#[test]
fn the_password_of_a_proxy_goes_to_the_secret_file_without_a_question() {
    let (app_folder, folder) = (TestFolder::new("app"), TestFolder::new("guard-proxy"));
    let root = folder.path();
    let server = ByteServer::open();
    write_the_workspace(root, &server);
    write(
        root,
        "pirap/collections/shop/orders.yaml",
        "pirap: 1\nname: Orders\n",
    );
    let session = open(&start(app_folder.path()), root);
    let (ports, path) = (real_ports(), request("orders"));
    let fields = json!({
        "url": "http://orders.test/list",
        "settings": { "proxy": { "custom": {
            "url": server.url(), "username": "ann", "password": "made-up-proxy-2",
        } } },
    });
    type_into(&session, &path, &read_request(&fields));
    let before = sent_in_every_environment(&session, &ports, &server, &path);
    assert!(
        before[0][0].contains("proxy-authorization")
            || before[0][0].contains("Proxy-Authorization")
    );
    save_now(&session, &path);
    assert_only_in_secret_files(root, "made-up-proxy-2");
    let after = sent_in_every_environment(&session, &ports, &server, &path);
    assert_eq!(after, before);
}
