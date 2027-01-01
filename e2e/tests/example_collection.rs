mod support;

use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use pirap_application::ports::TestVerdict;
use pirap_application::session::{ExampleWords, TreeKind, WorkspaceSession};
use pirap_application::testing::FakeConsent;
use pirap_domain::request::Request;
use pirap_domain::{Actor, ContentHash, DocPath};
use serde_json::{Value, json};

use support::shop::{real_ports, send};
use support::{TestFolder, hashes_below, open, save_now, set, start, write};

const EXAMPLE: &str = "pirap/collections/JSONPlaceholder";

#[derive(Clone)]
struct Placeholder {
    address: SocketAddr,
    received: Arc<Mutex<Vec<String>>>,
}

impl Placeholder {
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
                thread::spawn(move || serve(stream, &received));
            }
        });
        server
    }

    fn url(&self) -> String {
        format!("http://{}", self.address)
    }

    fn received(&self) -> Vec<String> {
        self.received.lock().expect("no request panicked").clone()
    }
}

fn serve(stream: TcpStream, received: &Mutex<Vec<String>>) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(20)));
    let mut reader = BufReader::new(stream);
    loop {
        let mut start = String::new();
        if !reader.read_line(&mut start).is_ok_and(|read| read > 0) {
            return;
        }
        let mut words = start.split(' ');
        let (Some(method), Some(target)) = (words.next(), words.next()) else {
            return;
        };
        let mut length = 0;
        let mut header = String::new();
        while reader.read_line(&mut header).is_ok_and(|read| read > 2) {
            if let Some((name, value)) = header.split_once(':')
                && name.eq_ignore_ascii_case("content-length")
            {
                length = value.trim().parse().unwrap_or(0);
            }
            header.clear();
        }
        let mut body = vec![0; length];
        if reader.read_exact(&mut body).is_err() {
            return;
        }
        let body: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
        let line = format!("{method} {target}");
        received.lock().expect("no request panicked").push(line);
        let (status, answer) = answer(method, target, &body);
        let answer = answer.to_string();
        let response = format!(
            "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{answer}",
            answer.len()
        );
        if reader.get_mut().write_all(response.as_bytes()).is_err() {
            return;
        }
    }
}

fn answer(method: &str, target: &str, body: &Value) -> (&'static str, Value) {
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    let asked = |name: &str| {
        let mut pairs = query.split('&').filter_map(|pair| pair.split_once('='));
        pairs
            .find(|(key, _)| *key == name)
            .map(|(_, value)| value.to_owned())
    };
    let parts: Vec<&str> = path.split('/').skip(1).collect();
    let number = |text: &str| text.parse::<u64>().unwrap_or(0);
    let found = match (method, &parts[..]) {
        ("GET", ["posts"]) => {
            let user = asked("userId").map(|user| number(&user));
            let posts = (1..=30).map(post);
            posts
                .filter(|one| user.is_none_or(|user| one["userId"] == user))
                .collect()
        }
        ("GET", ["posts", id]) => post(number(id)),
        ("GET", ["posts", id, "comments"]) => {
            let post = number(id);
            json!([{ "postId": post, "id": post * 5, "body": "a comment" }])
        }
        ("POST", ["posts"]) => return ("201 Created", with(body.clone(), json!({ "id": 101 }))),
        ("PUT", ["posts", id]) => with(body.clone(), json!({ "id": number(id) })),
        ("PATCH", ["posts", id]) => with(post(number(id)), body.clone()),
        ("DELETE", ["posts", _]) => json!({}),
        ("GET", ["users"]) => (1..=10).map(user).collect(),
        ("GET", ["users", id]) => user(number(id)),
        ("GET", ["todos"]) => {
            let owner = asked("userId").map(|user| number(&user));
            let done = asked("completed").map(|done| done == "true");
            let todos = (1..=200).map(
                |id| json!({ "userId": (id - 1) / 20 + 1, "id": id, "completed": id % 2 == 0 }),
            );
            todos
                .filter(|one| owner.is_none_or(|owner| one["userId"] == owner))
                .filter(|one| done.is_none_or(|done| one["completed"] == done))
                .collect()
        }
        _ => return ("404 Not Found", json!({})),
    };
    ("200 OK", found)
}

fn post(id: u64) -> Value {
    json!({ "userId": (id - 1) / 10 + 1, "id": id, "title": "a title", "body": "a body" })
}

fn user(id: u64) -> Value {
    json!({ "id": id, "name": "Leanne", "email": format!("user{id}@example.test") })
}

fn with(mut whole: Value, changes: Value) -> Value {
    if let (Some(whole), Value::Object(changes)) = (whole.as_object_mut(), changes) {
        whole.extend(changes);
    }
    whole
}

fn words() -> ExampleWords {
    ExampleWords {
        about: "โพสต์ของผู้ใช้หนึ่งคน\n\nhttps://jsonplaceholder.typicode.com: try it".to_owned(),
        base_url: "where the service is".to_owned(),
        list_posts: "โพสต์: \"ของผู้ใช้\"".to_owned(),
        ..ExampleWords::default()
    }
}

fn requests(session: &WorkspaceSession) -> Vec<(DocPath, Request)> {
    let items = session.tree().into_iter();
    items
        .filter(|item| matches!(item.kind, TreeKind::Request { .. }))
        .filter(|item| item.path.to_string().contains("JSONPlaceholder"))
        .map(|item| {
            let request = session.request(&item.path).expect("the request reads");
            (item.path, request)
        })
        .collect()
}

fn changed_outside_the_example(
    folder: &Path,
    before: &BTreeMap<PathBuf, ContentHash>,
) -> Vec<PathBuf> {
    let after = hashes_below(folder);
    let may_change = [EXAMPLE, "pirap/history", "pirap/.state"].map(|below| folder.join(below));
    let every_path = before.keys().chain(after.keys());
    let mut changed: Vec<PathBuf> = every_path
        .filter(|path| before.get(*path) != after.get(*path))
        .filter(|path| !may_change.iter().any(|allowed| path.starts_with(allowed)))
        .cloned()
        .collect();
    changed.dedup();
    changed
}

fn yaml_of_the_example(folder: &Path) -> BTreeMap<PathBuf, ContentHash> {
    let mut hashes = hashes_below(&folder.join(EXAMPLE));
    hashes.retain(|path, _| path.extension().is_some_and(|ending| ending == "yaml"));
    hashes
}

fn make_the_example_and_send_every_request(user_id: &str) -> Vec<String> {
    let (app_folder, folder) = (TestFolder::new("app"), TestFolder::new("example"));
    let server = Placeholder::open();
    let dev = "pirap: 1\nvariables:\n- name: token\n  value: made-up-plain\n";
    write(folder.path(), "pirap/environments/dev.yaml", dev);
    write(
        folder.path(),
        "pirap/collections/shop/collection.yaml",
        "pirap: 1\nname: Shop\n",
    );
    let session = open(&start(app_folder.path()), folder.path());
    let before = hashes_below(folder.path());

    let collection = session
        .create_example_collection(&words(), &Actor::User)
        .expect("the example is made");
    set(&session, &collection, "base_url", &server.url());
    set(&session, &collection, "user_id", user_id);
    save_now(&session, &collection);
    let made = requests(&session);
    assert_eq!(made.len(), 10);
    let yaml = yaml_of_the_example(folder.path());
    let of_the_collection = folder.join(EXAMPLE).join("collection.yaml");
    let of_the_collection = std::fs::read_to_string(of_the_collection).expect("it was written");
    assert!(
        of_the_collection.contains(&server.url()),
        "{of_the_collection}"
    );
    assert_eq!(server.received(), Vec::<String>::new());

    let (ports, consent) = (real_ports(), FakeConsent::yes());
    for (path, request) in &made {
        let sent = send(&session, &ports, path, &consent);
        let sent = sent.unwrap_or_else(|problem| panic!("{}: {problem}", request.name));
        let expected = if request.name == "Create a post" {
            201
        } else {
            200
        };
        assert_eq!(sent.answer.status, expected, "{}", request.name);
        let tests = &sent.scripts.tests;
        assert!(!tests.is_empty(), "{} tests nothing", request.name);
        for test in tests {
            assert_eq!(
                test.result.verdict,
                TestVerdict::Passed,
                "{}: {}",
                request.name,
                test.result.name
            );
        }
    }

    assert_eq!(yaml_of_the_example(folder.path()), yaml);
    assert_eq!(
        changed_outside_the_example(folder.path(), &before),
        Vec::<PathBuf>::new()
    );
    let another_app = TestFolder::new("another-app");
    let read_back = open(&start(another_app.path()), folder.path());
    assert_eq!(requests(&read_back), made);
    assert_eq!(
        read_back.document(&collection),
        session.document(&collection)
    );
    server.received()
}

#[test]
fn every_request_of_the_example_is_sent_and_every_one_of_its_tests_passes() {
    let received = make_the_example_and_send_every_request("1");

    assert_eq!(
        received,
        [
            "GET /posts?userId=1",
            "GET /posts/1",
            "GET /posts/1/comments",
            "POST /posts",
            "PUT /posts/1",
            "PATCH /posts/1",
            "DELETE /posts/1",
            "GET /users",
            "GET /users/1",
            "GET /todos?userId=1&completed=true",
        ]
    );
}

#[test]
fn the_requests_after_the_list_use_the_post_that_the_list_found() {
    let received = make_the_example_and_send_every_request("2");

    assert_eq!(
        received[..3],
        [
            "GET /posts?userId=2",
            "GET /posts/11",
            "GET /posts/11/comments",
        ]
    );
    assert_eq!(received[6], "DELETE /posts/11");
    assert_eq!(received[8], "GET /users/2");
}
