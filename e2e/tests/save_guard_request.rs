mod support;

use std::collections::BTreeSet;
use std::fs;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use pirap_application::SendPorts;
use pirap_application::ports::StopSwitch;
use pirap_application::save_guard::{Answer, Answers};
use pirap_application::session::{SaveOutcome, WorkspaceSession};
use pirap_application::testing::FakeConsent;
use pirap_domain::{Actor, DocKind, DocPath, Document};
use serde_json::{Value, json};

use support::shop::{real_ports, request, send};
use support::stall::{StallingDisk, kill_at_write};
use support::{
    TestFolder, add, answer, assert_only_in_secret_files, child_folder, commit_all, environment,
    files_that_hold, git, open, save, save_now, start, write,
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

fn with_a_key(value: &str) -> Value {
    header("X-Api-Key", value)
}

fn a_shop_with_orders(root: &Path, server: &ByteServer) -> DocPath {
    write_the_workspace(root, server);
    write(
        root,
        "pirap/collections/shop/orders.yaml",
        "pirap: 1\nname: Orders\n",
    );
    request("orders")
}

fn move_until_the_disk_stalls(folder: &Path) {
    let (app, disk) = StallingDisk::start(folder);
    let session = open(&app, &folder.join("work"));
    let fields: Value =
        serde_json::from_slice(&fs::read(folder.join("typed.json")).expect("the parent wrote it"))
            .expect("the parent wrote JSON");
    let path = request("orders");
    type_into(&session, &path, &read_request(&fields));
    session.flush().expect("the draft is written");
    disk.stall_in(|| answer(&session, &path, Answer::KeepSecret));
}

#[test]
fn a_kill_after_any_file_of_a_move_loses_nothing_and_the_request_still_sends() {
    if let Some(folder) = child_folder() {
        move_until_the_disk_stalls(&folder);
        return;
    }
    let server = ByteServer::open();
    let ports = real_ports();
    let mut files_changed_at_a_kill = BTreeSet::new();
    for write_number in 0.. {
        let folder = TestFolder::new("kill-request");
        let root = folder.join("work");
        let path = a_shop_with_orders(&root, &server);
        let fields = with_a_key("made-up-kill-1");
        fs::write(folder.join("typed.json"), fields.to_string()).expect("the folder is writable");
        let collection: DocPath = "collections/shop/collection.yaml"
            .parse()
            .expect("a valid path");
        let (request_before, collection_before) = (yaml(&root, &path), yaml(&root, &collection));

        let test = "a_kill_after_any_file_of_a_move_loses_nothing_and_the_request_still_sends";
        let was_killed = kill_at_write(write_number, test, folder.path());
        assert_only_in_secret_files(&root, "made-up-kill-1");
        files_changed_at_a_kill.insert((
            !files_that_hold(&root.join("pirap/collections"), "made-up-kill-1").is_empty(),
            yaml(&root, &collection) != collection_before,
            yaml(&root, &path) != request_before,
        ));

        let session = open(&start(&folder.join("app")), &root);
        let sent = |when: &str| {
            for request in sent_in_every_environment(&session, &ports, &server, &path) {
                let has_the_key = request[0]
                    .to_lowercase()
                    .contains("x-api-key: made-up-kill-1");
                assert!(has_the_key, "{when}, write {write_number}: {request:?}");
            }
        };
        sent("after the kill");
        if let SaveOutcome::NeedsAnswer(_) = save(&session, &path) {
            answer(&session, &path, Answer::KeepSecret);
        }
        sent("after the save");
        assert!(
            yaml(&root, &path).contains("{{x_api_key_2}}"),
            "{}",
            yaml(&root, &path)
        );
        if !was_killed {
            break;
        }
    }
    let one_by_one = [
        (false, false, false),
        (true, false, false),
        (true, true, false),
        (true, true, true),
    ];
    assert_eq!(files_changed_at_a_kill, BTreeSet::from(one_by_one));
}

#[test]
fn a_name_in_a_secret_file_of_another_branch_keeps_its_value() {
    let (app_folder, folder) = (TestFolder::new("app"), TestFolder::new("guard-branch"));
    let root = folder.path();
    let server = ByteServer::open();
    git(root, &["init", "-q", "-b", "main"]);
    let path = a_shop_with_orders(root, &server);
    fs::remove_file(root.join("pirap/environments/staging.yaml")).expect("it was written");
    let app = start(app_folder.path());
    let session = open(&app, root);
    session.close().expect("everything is written");
    drop(session);
    commit_all(root, "start");
    git(root, &["switch", "-q", "-c", "feature"]);
    let move_a_key = |value: &str| {
        let session = open(&app, root);
        type_into(&session, &path, &read_request(&with_a_key(value)));
        answer(&session, &path, Answer::KeepSecret);
        session.close().expect("everything is written");
        yaml(root, &path)
    };
    assert!(move_a_key("made-up-feature-1").contains("{{x_api_key}}"));
    commit_all(root, "a key");
    git(root, &["switch", "-q", "main"]);
    assert!(move_a_key("made-up-main-1").contains("{{x_api_key_2}}"));
    for value in ["made-up-feature-1", "made-up-main-1"] {
        assert_only_in_secret_files(root, value);
        let kept = files_that_hold(&root.join("pirap/collections"), value);
        assert_eq!(kept.len(), 1, "{value}: {kept:?}");
    }
}

#[test]
fn an_open_draft_of_the_collection_is_still_there_after_a_move() {
    let (app_folder, folder) = (TestFolder::new("app"), TestFolder::new("guard-draft"));
    let root = folder.path();
    let server = ByteServer::open();
    let path = a_shop_with_orders(root, &server);
    let collection: DocPath = "collections/shop/collection.yaml"
        .parse()
        .expect("a valid path");
    let app = start(app_folder.path());
    let session = open(&app, root);
    add(&session, &collection, "half_done", "not saved yet");
    type_into(
        &session,
        &path,
        &read_request(&with_a_key("made-up-draft-1")),
    );
    answer(&session, &path, Answer::KeepSecret);
    let ports = real_ports();
    let before = sent_in_every_environment(&session, &ports, &server, &path);
    let file = yaml(root, &collection);
    assert!(
        file.contains("x_api_key_2") && !file.contains("half_done"),
        "{file}"
    );
    session.close().expect("everything is written");
    drop(session);

    let session = open(&app, root);
    let view = session.document(&collection).expect("it is open");
    assert!(view.summary.draft.is_some());
    save_now(&session, &collection);
    let file = yaml(root, &collection);
    assert!(
        file.contains("x_api_key_2") && file.contains("half_done"),
        "{file}"
    );
    let after = sent_in_every_environment(&session, &ports, &server, &path);
    assert_eq!(after, before);
}

#[test]
fn a_cancel_leaves_the_file_and_the_draft_and_an_answer_is_for_one_value() {
    let (app_folder, folder) = (TestFolder::new("app"), TestFolder::new("guard-answers"));
    let root = folder.path();
    let server = ByteServer::open();
    let path = a_shop_with_orders(root, &server);
    let app = start(app_folder.path());
    let session = open(&app, root);
    let fields = json!({
        "url": "{{base_url}}/orders",
        "headers": [
            { "name": "X-Api-Key", "value": "made-up-moved-1" },
            { "name": "X-Token", "value": "not-so-secret-1" },
            { "name": "Authorization", "value": "Bearer {{token}}" },
            { "name": "X-Secret", "value": "{{secret}}" },
        ],
    });
    type_into(&session, &path, &read_request(&fields));
    let file = yaml(root, &path);
    let SaveOutcome::NeedsAnswer(findings) = save(&session, &path) else {
        panic!("the guard asks first");
    };
    assert_eq!(findings.len(), 2, "{findings:?}");
    session.close().expect("everything is written");
    drop(session);
    assert_eq!(yaml(root, &path), file);

    let session = open(&app, root);
    assert!(matches!(save(&session, &path), SaveOutcome::NeedsAnswer(_)));
    let answers = Answers::default()
        .with(&findings[0], Answer::KeepSecret)
        .with(&findings[1], Answer::NotASecret);
    let saved = session.save(&path, &answers, &Actor::User);
    assert!(matches!(saved, Ok(SaveOutcome::Saved { .. })), "{saved:?}");
    let file = yaml(root, &path);
    assert!(
        file.contains("{{x_api_key_2}}") && file.contains("not-so-secret-1"),
        "{file}"
    );
    assert_only_in_secret_files(root, "made-up-moved-1");
    assert!(files_that_hold(app_folder.path(), "not-so-secret-1").is_empty());
}

#[test]
fn a_header_set_moves_its_credential_to_the_globals_and_sends_the_same() {
    let (app_folder, folder) = (TestFolder::new("app"), TestFolder::new("guard-set"));
    let root = folder.path();
    let server = ByteServer::open();
    let path = a_shop_with_orders(root, &server);
    let session = open(&start(app_folder.path()), root);
    let ports = real_ports();
    let row = |document: &Document| match document {
        Document::Request(request) => request.headers.clone(),
        other => panic!("{other:?} is not a request"),
    };
    let typed = read_request(&with_a_key("made-up-set-1"));
    type_into(&session, &path, &typed);
    let before = sent_in_every_environment(&session, &ports, &server, &path);

    let save_the_set = |answers: &Answers| {
        session
            .save_header_set("Partner", row(&typed), answers, &Actor::User)
            .expect("the save runs")
    };
    let SaveOutcome::NeedsAnswer(findings) = save_the_set(&Answers::default()) else {
        panic!("the guard asks first");
    };
    assert!(!root.join("pirap/workspace.yaml").exists());
    let moved = save_the_set(&Answers::the_same_for(&findings, Answer::KeepSecret));
    assert!(matches!(moved, SaveOutcome::Saved { .. }), "{moved:?}");
    assert_only_in_secret_files(root, "made-up-set-1");

    let mut rows = Value::Null;
    session
        .edit_document(&DocPath::workspace(), |document| {
            let Document::Workspace(workspace) = document else {
                panic!("this is the workspace file");
            };
            let headers = &workspace.header_sets[0].headers;
            rows = serde_json::to_value(headers).expect("rows are JSON");
        })
        .expect("the file is open");
    let from_the_set = json!({ "url": "{{base_url}}/orders", "headers": rows });
    type_into(&session, &path, &read_request(&from_the_set));
    let after = sent_in_every_environment(&session, &ports, &server, &path);
    assert_eq!(after, before);
    save_now(&session, &path);
}

#[test]
fn a_global_variable_with_a_credential_asks_and_sends_the_same() {
    let (app_folder, folder) = (TestFolder::new("app"), TestFolder::new("guard-global"));
    let root = folder.path();
    let server = ByteServer::open();
    let path = a_shop_with_orders(root, &server);
    write(root, "pirap/globals.yaml", "pirap: 1\nvariables: []\n");
    let session = open(&start(app_folder.path()), root);
    let (ports, globals) = (real_ports(), DocPath::globals());
    type_into(
        &session,
        &path,
        &read_request(&with_a_key("{{partner_key}}")),
    );
    save_now(&session, &path);
    add(&session, &globals, "partner_key", "made-up-global-1");
    let before = sent_in_every_environment(&session, &ports, &server, &path);
    answer(&session, &globals, Answer::KeepSecret);
    assert_only_in_secret_files(root, "made-up-global-1");
    let after = sent_in_every_environment(&session, &ports, &server, &path);
    assert_eq!(after, before);
}

#[test]
fn a_script_and_the_docs_name_the_line_and_are_never_changed() {
    let (app_folder, folder) = (TestFolder::new("app"), TestFolder::new("guard-hand"));
    let root = folder.path();
    let server = ByteServer::open();
    let path = a_shop_with_orders(root, &server);
    let session = open(&start(app_folder.path()), root);
    let script = "pm.test('ok', () => {});\npm.variables.set('ops_key', 'made-up');\nconst api_key = 'made-up-script-1';";
    let docs = "# Orders\n\nUse api_key=made-up-docs-1 here";
    let fields = json!({
        "url": "{{base_url}}/orders",
        "docs": docs,
        "scripts": { "after_response": script },
        "headers": [{ "name": "X", "value": "1", "description": "api_key=made-up-row-1" }],
    });
    type_into(&session, &path, &read_request(&fields));
    let SaveOutcome::NeedsAnswer(findings) = save(&session, &path) else {
        panic!("the guard asks first");
    };
    let mut lines: Vec<usize> = findings.iter().map(|finding| finding.line).collect();
    lines.sort_unstable();
    assert_eq!(lines, [1, 2, 3], "{findings:?}");
    let move_all = Answers::the_same_for(&findings, Answer::KeepSecret);
    let refused = session.save(&path, &move_all, &Actor::User);
    assert!(
        matches!(refused, Ok(SaveOutcome::EditByHand(_))),
        "{refused:?}"
    );
    answer(&session, &path, Answer::SaveAsItIs);
    let kept = session.request(&path).expect("the request is open");
    assert_eq!(Document::Request(Box::new(kept)), read_request(&fields));
}
