mod support;

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use pirap_application::ports::{LineKind, StopSwitch};
use pirap_application::session::{
    ConsoleFilter, MOST_CONSOLE_ROWS, NetworkFilter, NetworkRow, RequestOrigin, RequestState,
    WorkspaceSession,
};
use pirap_application::testing::FakeConsent;
use pirap_domain::Actor;

use support::shop::{real_ports, request, send};
use support::{TestFolder, environment, files_that_hold, open, start, write};

const KEY: &str = "made-up/key+4Rt8 nQ2";
const KEY_AS_BASE64: &str = "bWFkZS11cC9rZXkrNFJ0OCBuUTI=";
const KEY_AS_URL: &str = "made-up%2Fkey%2B4Rt8%20nQ2";
const TOKEN: &str = "made-up-access-token-Hd7Wq3";
const BASKET: &str = "made-up-basket-cookie-Lm5Xc9";

type Seen = Arc<Mutex<Vec<(String, u16)>>>;

fn server() -> (String, Seen) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("a port is free");
    let address = listener.local_addr().expect("the port is known");
    let seen = Seen::default();
    let its_seen = seen.clone();
    thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let seen = its_seen.clone();
            thread::spawn(move || serve(stream, &seen));
        }
    });
    (format!("http://{address}"), seen)
}

fn serve(mut stream: TcpStream, seen: &Mutex<Vec<(String, u16)>>) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(20)));
    let (mut bytes, mut block) = (Vec::new(), [0; 4096]);
    let head = loop {
        let text = String::from_utf8_lossy(&bytes).into_owned();
        if let Some((head, body)) = text.split_once("\r\n\r\n") {
            let length = head.lines().find_map(|line| {
                let (name, value) = line.split_once(": ")?;
                name.eq_ignore_ascii_case("content-length")
                    .then(|| value.parse::<usize>().ok())?
            });
            if body.len() >= length.unwrap_or(0) {
                break head.to_owned();
            }
        }
        match stream.read(&mut block) {
            Ok(0) | Err(_) => return,
            Ok(count) => bytes.extend_from_slice(&block[..count]),
        }
    };
    let target = head.split(' ').nth(1).unwrap_or_default().to_owned();
    let (path, query) = target.split_once('?').unwrap_or((&target, ""));
    let (status, reason, more, body) = match path {
        "/token" => {
            let token = format!(r#"{{"access_token":"{TOKEN}","expires_in":1}}"#);
            (200, "OK", String::new(), token)
        }
        "/old" => {
            let location = format!("Location: /orders?{query}\r\n");
            (302, "Found", location, String::new())
        }
        "/orders" => {
            let cookie = format!("Set-Cookie: basket={BASKET}; Path=/\r\n");
            (201, "Created", cookie, "made".to_owned())
        }
        _ => (200, "OK", String::new(), "{}".to_owned()),
    };
    seen.lock()
        .expect("no request panicked")
        .push((path.to_owned(), status));
    let answer = format!(
        "HTTP/1.1 {status} {reason}\r\n{more}Connection: close\r\nContent-Length: {}\r\n\r\n{body}",
        body.len()
    );
    let _ = stream.write_all(answer.as_bytes());
}

const ORDER: &str = "\
pirap: 1
name: Create order
method: POST
url: '{{base_url}}/old?key={{key}}'
headers:
- name: X-Key
  value: '{{key}}'
- name: Cookie
  value: 'basket={{key}}'
auth:
  type: oauth2
  grant: client_credentials
  token_url: '{{base_url}}/token'
  client_id: shop
  client_secret: '{{key}}'
scripts:
  before_request: |
    const key = pm.environment.get('key');
    console.log('log', key);
    console.info('info', btoa(key));
    console.warn('warn', encodeURIComponent(key));
    console.error('error', 'basket=' + key);
    await pm.sendRequest({ url: '{{base_url}}/rate?key=' + encodeURIComponent(key),
      header: { 'X-Key': btoa(key) } });
    await pm.sendRequest('{{closed_url}}/gone?key=' + encodeURIComponent(key)).catch(() => {});
  after_response: |
    console.log('answered', pm.response.code);
    throw new Error('failed with ' + pm.environment.get('key'));
";

const NOISY: &str = "\
pirap: 1
name: Noisy
url: '{{base_url}}/rate'
auth:
  type: none
scripts:
  before_request: |
    for (let number = 0; number < 100000; number += 1) console.log('line ' + number);
";

const LONG: &str = "\
pirap: 1
name: Long
url: '{{base_url}}/rate'
auth:
  type: none
scripts:
  before_request: |
    console.log('x'.repeat(1024 * 1024));
";

const QUIET: &str = "\
pirap: 1
name: Quiet
url: '{{base_url}}/rate'
auth:
  type: none
";

fn write_the_workspace(root: &std::path::Path, server: &str) {
    let closed = TcpListener::bind("127.0.0.1:0").expect("a port is free");
    let closed = closed.local_addr().expect("the port is known");
    let dev = format!(
        "pirap: 1\nvariables:\n- name: base_url\n  value: {server}\n- name: closed_url\n  value: http://{closed}\n- name: key\n  secret: true\n"
    );
    let files = [
        ("environments/dev.yaml", dev),
        (
            "environments/dev.secret",
            format!("pirap: 1\nsecrets:\n  variables/key: '{KEY}'\n"),
        ),
        (
            "collections/shop/collection.yaml",
            "pirap: 1\nname: Shop\n".to_owned(),
        ),
        ("collections/shop/create-order.yaml", ORDER.to_owned()),
        ("collections/shop/noisy.yaml", NOISY.to_owned()),
        ("collections/shop/quiet.yaml", QUIET.to_owned()),
        ("collections/shop/long.yaml", LONG.to_owned()),
    ];
    for (file, text) in files {
        write(root, &format!("pirap/{file}"), &text);
    }
}

fn workspace(server: &str) -> (TestFolder, TestFolder, Arc<WorkspaceSession>) {
    let (app_folder, folder) = (TestFolder::new("app"), TestFolder::new("devlog"));
    write_the_workspace(folder.path(), server);
    let session = open(&start(app_folder.path()), folder.path());
    session
        .switch_environment(Some(&environment("dev")), &Actor::User)
        .expect("a known Environment");
    (app_folder, folder, session)
}

fn path_of(row: &NetworkRow) -> &str {
    let url = row.url.as_str();
    let after_the_host = url.splitn(4, '/').nth(3).unwrap_or_default();
    after_the_host.split('?').next().unwrap_or_default()
}

fn assert_no_secret(shown: &str) {
    for value in [KEY, KEY_AS_BASE64, KEY_AS_URL, TOKEN, BASKET] {
        assert!(!shown.contains(value), "{value} is shown");
    }
}

#[test]
fn every_line_and_request_of_a_send_is_listed_and_no_secret_is_shown_or_written() {
    let (server, seen) = server();
    let (app_folder, folder, session) = workspace(&server);
    let (ports, consent) = (real_ports(), FakeConsent::yes());
    let stop = StopSwitch::default();
    let order = request("create-order");
    session
        .get_token(&ports, &order, &Actor::User, &consent, &stop)
        .expect("a token");
    let sent = send(&session, &ports, &order, &consent).unwrap_or_else(|why| panic!("{why}"));
    assert_eq!(sent.answer.status, 201);

    let console = session.console();
    let lines: Vec<(LineKind, Option<u32>, &str, &str)> = console
        .iter()
        .map(|row| {
            let printed = &row.printed;
            let first_word = printed.text.as_str().split(' ').next().unwrap_or_default();
            (
                printed.kind,
                printed.line,
                printed.place.title.as_str(),
                first_word,
            )
        })
        .collect();
    let of_the_order = |kind, line, word| (kind, Some(line), "Create order", word);
    assert_eq!(
        lines,
        [
            of_the_order(LineKind::Log, 2, "log"),
            of_the_order(LineKind::Info, 3, "info"),
            of_the_order(LineKind::Warn, 4, "warn"),
            of_the_order(LineKind::Error, 5, "error"),
            of_the_order(LineKind::Log, 1, "answered"),
            of_the_order(LineKind::Error, 2, "Error:"),
        ],
        "{console:?}"
    );
    assert!(console.iter().all(|row| row.request == order));

    let network = session.network();
    let rows: Vec<(RequestOrigin, &str, &str, Option<u16>)> = network
        .iter()
        .map(|row| {
            let status = match row.state {
                RequestState::Answered { status, .. } => Some(status),
                _ => None,
            };
            (row.origin, row.method.as_str(), path_of(row), status)
        })
        .collect();
    let seen = seen.lock().expect("no request panicked").clone();
    assert!(
        rows.contains(&(RequestOrigin::Token, "POST", "token", Some(200))),
        "{rows:?}"
    );
    assert!(
        rows.contains(&(RequestOrigin::Script, "GET", "rate", Some(200))),
        "{rows:?}"
    );
    assert!(
        rows.contains(&(RequestOrigin::Script, "GET", "gone", None)),
        "{rows:?}"
    );
    assert!(
        rows.contains(&(RequestOrigin::Send, "POST", "old", Some(302))),
        "{rows:?}"
    );
    let redirected = rows.iter().any(|(origin, _, path, status)| {
        (*origin, *path, *status) == (RequestOrigin::Send, "orders", Some(201))
    });
    assert!(redirected, "{rows:?}");
    let answered: Vec<(String, u16)> = rows
        .iter()
        .filter_map(|(_, _, path, status)| Some((format!("/{path}"), (*status)?)))
        .collect();
    assert_eq!(answered, seen, "one row for each request the server saw");
    assert_eq!(rows.len(), seen.len() + 1, "and one for the closed server");
    for row in &network {
        assert!(row.time.is_some(), "{row:?}");
    }
    assert_eq!(
        session.find_in_network(NetworkFilter::Errors, "").ids.len(),
        1
    );

    let shown = format!("{console:?}{network:?}");
    assert_no_secret(&shown);
    let copied: String = console
        .iter()
        .map(|row| row.printed.text.to_string())
        .chain(network.iter().map(|row| row.url.to_string()))
        .collect();
    assert_no_secret(&copied);

    for value in [KEY, TOKEN, BASKET] {
        for root in [folder.path(), app_folder.path()] {
            let open: Vec<_> = files_that_hold(root, value)
                .into_iter()
                .filter(|path| path.extension().is_none_or(|ending| ending != "secret"))
                .collect();
            assert!(open.is_empty(), "a secret is in {open:?}");
        }
    }
    for root in [folder.path(), app_folder.path()] {
        for printed_only in ["answered 201", "failed with"] {
            let holding: Vec<_> = files_that_hold(root, printed_only)
                .into_iter()
                .filter(|path| !path.ends_with("create-order.yaml"))
                .collect();
            assert!(holding.is_empty(), "{printed_only} is in {holding:?}");
        }
    }
}

fn milliseconds_of_the_fastest_of_three(mut work: impl FnMut()) -> u128 {
    let times = (0..3).map(|_| {
        let start = Instant::now();
        work();
        start.elapsed().as_millis()
    });
    times.min().expect("three runs")
}

#[test]
fn a_flood_of_lines_keeps_the_list_within_its_cap_and_another_workspace_starts_empty() {
    let (server, _) = server();
    let (app_folder, folder, session) = workspace(&server);
    let (ports, consent) = (real_ports(), FakeConsent::yes());
    let run = |name: &str| {
        send(&session, &ports, &request(name), &consent).unwrap_or_else(|why| panic!("{why}"));
    };
    let quiet = milliseconds_of_the_fastest_of_three(|| run("quiet"));
    let noisy = milliseconds_of_the_fastest_of_three(|| run("noisy"));
    let long = milliseconds_of_the_fastest_of_three(|| run("long"));
    println!("a send: quiet {quiet} ms, 100,000 lines {noisy} ms, one line of 1 MB {long} ms");

    let console = session.console();
    assert_eq!(console.len(), MOST_CONSOLE_ROWS);
    let long = console.last().expect("the long line");
    assert!(long.is_cut);
    assert_eq!(long.printed.text.as_str().len(), 10 * 1024);
    assert_eq!(
        session
            .find_in_console(ConsoleFilter::All, "line 9999", None)
            .ids
            .len(),
        1
    );
    assert!(files_that_hold(folder.path(), "line 9999").is_empty());
    assert!(files_that_hold(app_folder.path(), "line 9999").is_empty());

    let other = TestFolder::new("other");
    write_the_workspace(other.path(), &server);
    let changed = open(&start(app_folder.path()), other.path());
    assert!(changed.console().is_empty() && changed.network().is_empty());
}
