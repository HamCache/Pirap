mod support;

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::thread;

use pirap_application::ports::HistoryQuery;
use pirap_application::session::{
    CookieForm, CookieFormError, CookiePlace, CookieScope, WorkspaceSession,
};
use pirap_application::testing::{CountingIds, FakeConsent, ManualClock, RecordingEditor};
use pirap_application::{App, AppPorts, SentAnswer};
use pirap_codec::EnvironmentCodec;
use pirap_domain::history::SendResult;
use pirap_domain::{
    Actor, Cookie, DocPath, Event, HistoryFilter, HistoryMenu, LoggedEvent, SameSite, SecretValue,
    Timestamp,
};
use pirap_store::{AppFolder, FolderWorkspaces, UserFiles};

use support::shop::{real_ports, send};
use support::{
    TestFolder, assert_index_is_clean, assert_only_in_secret_files, environment, files_that_hold,
    git, open, write,
};

const NOW: i64 = 1_800_000_000_000;
const SESSION_ID: &str = "made-up-session-one";
const SESSION_CHANGED: &str = "made-up-session-two";
const SCOPED: &str = "made-up-scoped-value";
const WIDE: &str = "made-up-wide-value";
const LOCKED: &str = "made-up-locked-value";
const BRIEF: &str = "made-up-brief-value";
const FROM_THE_FORM: &str = "made-up-from-the-form";
const CHANGED_IN_THE_FORM: &str = "made-up-changed-in-the-form";
const CSRF: &str = "a7Kq2";

#[derive(Debug, Clone)]
struct Received {
    cookie: String,
}

#[derive(Clone)]
struct Server {
    port: u16,
    received: Arc<Mutex<Vec<Received>>>,
}

impl Server {
    fn open() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("a port is free");
        let port = listener.local_addr().expect("the port is known").port();
        let server = Self {
            port,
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

    fn last(&self) -> Received {
        let received = self.received.lock().expect("no request panicked");
        received.last().cloned().expect("a request arrived")
    }

    fn cookies_of_the_last(&self) -> Vec<String> {
        let header = self.last().cookie;
        let mut cookies: Vec<String> = header
            .split("; ")
            .filter(|pair| !pair.is_empty())
            .map(str::to_owned)
            .collect();
        cookies.sort();
        cookies
    }
}

fn serve(mut stream: TcpStream, received: &Mutex<Vec<Received>>) {
    let mut bytes = Vec::new();
    let mut block = [0; 4096];
    loop {
        let Some(end) = bytes.windows(4).position(|four| four == b"\r\n\r\n") else {
            match stream.read(&mut block) {
                Ok(0) | Err(_) => return,
                Ok(count) => bytes.extend_from_slice(&block[..count]),
            }
            continue;
        };
        let head = String::from_utf8_lossy(&bytes[..end]).into_owned();
        bytes.drain(..end + 4);
        let path = head.split(' ').nth(1).unwrap_or_default().to_owned();
        let cookie = head
            .lines()
            .filter_map(|line| line.split_once(": "))
            .find(|(name, _)| name.eq_ignore_ascii_case("cookie"))
            .map_or_else(String::new, |(_, value)| value.to_owned());
        let lines: String = set_cookies(&path)
            .iter()
            .map(|cookie| format!("Set-Cookie: {cookie}\r\n"))
            .collect();
        received
            .lock()
            .expect("no request panicked")
            .push(Received { cookie });
        let answer = format!("HTTP/1.1 200 OK\r\n{lines}Content-Length: 2\r\n\r\nok");
        if stream.write_all(answer.as_bytes()).is_err() {
            return;
        }
    }
}

fn set_cookies(path: &str) -> Vec<String> {
    match path {
        "/set" => vec![
            format!("session_id={SESSION_ID}; Path=/; HttpOnly; SameSite=Strict"),
            "theme=1; Path=/; Max-Age=86400".to_owned(),
            "lang=th; Path=/".to_owned(),
            format!("csrf_token={CSRF}; Path=/"),
            format!("scoped={SCOPED}; Path=/admin"),
            format!("wide={WIDE}; Domain=shop.localhost; Path=/"),
            format!("locked={LOCKED}; Path=/; Secure"),
            format!("brief={BRIEF}; Path=/; Max-Age=60"),
            "shared=made-up-shared; Domain=localhost".to_owned(),
            "foreign=made-up-foreign; Domain=co.th".to_owned(),
        ],
        "/change" => vec![format!(
            "session_id={SESSION_CHANGED}; Path=/; HttpOnly; SameSite=Strict"
        )],
        "/drop" => vec![
            "theme=1; Path=/; Max-Age=0".to_owned(),
            "session_id=; Path=/; Expires=Thu, 01 Jan 1970 00:00:00 GMT".to_owned(),
        ],
        _ => Vec::new(),
    }
}

fn start(app_folder: &Path, clock: &Arc<ManualClock>) -> App {
    App::start(AppPorts {
        workspaces: Arc::new(FolderWorkspaces::default()),
        store: Arc::new(AppFolder::at(app_folder)),
        codec: Arc::new(EnvironmentCodec),
        files: Arc::new(UserFiles::default()),
        clock: clock.clone(),
        ids: Arc::new(CountingIds::default()),
        editor: Arc::new(RecordingEditor::default()),
    })
}

const PRINTS: &str = "\
scripts:
  after_response: |
    for (const name of ['session_id', 'theme', 'lang', 'csrf_token', 'wide', 'hand']) {
      console.log(name, pm.cookies.get(name) || 'none');
    }
";

fn write_the_workspace(root: &Path, port: u16) {
    for (environment, host) in [("dev", "shop.localhost"), ("staging", "api.shop.localhost")] {
        let text = format!(
            "pirap: 1\nvariables:\n- name: base_url\n  value: http://{host}:{port}\n- name: plain_url\n  value: http://0.0.0.0:{port}\n"
        );
        write(
            root,
            &format!("pirap/environments/{environment}.yaml"),
            &text,
        );
    }
    for collection in ["shop", "other"] {
        let folder = format!("pirap/collections/{collection}");
        write(
            root,
            &format!("{folder}/collection.yaml"),
            &format!("pirap: 1\nname: {collection}\n"),
        );
        let requests = [
            ("set", "{{base_url}}/set"),
            ("change", "{{base_url}}/change"),
            ("drop", "{{base_url}}/drop"),
            ("check", "{{base_url}}/check"),
            ("admin", "{{base_url}}/admin/users"),
            ("plain", "{{plain_url}}/check"),
        ];
        for (name, url) in requests {
            let text = format!("pirap: 1\nname: {name}\nurl: '{url}'\n{PRINTS}");
            write(root, &format!("{folder}/{name}.yaml"), &text);
        }
    }
}

fn run(session: &WorkspaceSession, collection: &str, name: &str) -> SentAnswer {
    let document: DocPath = format!("collections/{collection}/{name}.yaml")
        .parse()
        .expect("a valid path");
    let sent = send(session, &real_ports(), &document, &FakeConsent::yes());
    sent.unwrap_or_else(|problem| panic!("{name}: {problem}"))
}

fn switch_to(session: &WorkspaceSession, stem: &str) {
    session
        .switch_environment(Some(&environment(stem)), &Actor::User)
        .expect("a known Environment");
}

fn console_of(sent: &SentAnswer) -> Vec<String> {
    let lines = sent.scripts.console.iter();
    lines.map(|line| line.text.as_str().to_owned()).collect()
}

fn all_cookies(session: &WorkspaceSession) -> Vec<Cookie> {
    let list = session.cookie_list().expect("the cookies read");
    let groups = list.groups.into_iter();
    groups.flat_map(|group| group.cookies).collect()
}

fn names(session: &WorkspaceSession) -> Vec<String> {
    let mut names: Vec<String> = all_cookies(session)
        .into_iter()
        .map(|cookie| cookie.name)
        .collect();
    names.sort();
    names
}

fn named(session: &WorkspaceSession, name: &str) -> Cookie {
    let found = all_cookies(session)
        .into_iter()
        .find(|cookie| cookie.name == name);
    found.unwrap_or_else(|| panic!("no cookie {name}"))
}

fn form(name: &str, value: &str, domain: &str) -> CookieForm {
    CookieForm {
        name: name.to_owned(),
        value: SecretValue::new(value),
        domain: domain.to_owned(),
        path: "/".to_owned(),
        expires: None,
        is_secure: false,
        is_for_subdomains: false,
    }
}

fn history(session: &WorkspaceSession) -> Vec<(String, u16)> {
    let query = HistoryQuery {
        menu: HistoryMenu::Request,
        filter: HistoryFilter::default(),
        older_than: None,
        limit: 100.try_into().expect("100 is not zero"),
    };
    let page = session.history(&query, "").expect("history reads");
    let entries = page.newest_first.iter().rev();
    entries
        .filter_map(|entry| match &entry.event {
            LoggedEvent::Known(Event::RequestSent {
                url,
                result: SendResult::Answered { status, .. },
                ..
            }) => Some((url.as_str().to_owned(), *status)),
            _ => None,
        })
        .collect()
}

#[test]
fn cookies_managed_from_the_window_are_what_the_server_gets_and_no_value_leaks() {
    let (app_folder, folder) = (TestFolder::new("app"), TestFolder::new("jar"));
    let server = Server::open();
    write_the_workspace(folder.path(), server.port);
    git(folder.path(), &["init", "-q"]);
    let clock = Arc::new(ManualClock::at(Timestamp::from_millis(NOW)));
    let app = start(app_folder.path(), &clock);
    let session = open(&app, folder.path());
    switch_to(&session, "dev");

    let set = run(&session, "shop", "set");
    assert_eq!(
        names(&session),
        [
            "brief",
            "csrf_token",
            "lang",
            "locked",
            "scoped",
            "session_id",
            "theme",
            "wide"
        ]
    );
    let all = [
        "brief=made-up-brief-value",
        "csrf_token=a7Kq2",
        "lang=th",
        "locked=made-up-locked-value",
        "session_id=made-up-session-one",
        "theme=1",
        "wide=made-up-wide-value",
    ];
    assert_eq!(
        console_of(&set),
        [
            "session_id ***",
            "theme 1",
            "lang th",
            "csrf_token ***",
            "wide ***",
            "hand none"
        ]
    );

    run(&session, "other", "check");
    assert_eq!(server.cookies_of_the_last(), all);
    run(&session, "shop", "admin");
    assert!(server.last().cookie.contains(SCOPED));

    switch_to(&session, "staging");
    run(&session, "other", "check");
    assert_eq!(server.cookies_of_the_last(), [format!("wide={WIDE}")]);
    switch_to(&session, "dev");

    clock.advance_millis(61_000);
    run(&session, "shop", "check");
    assert!(!server.last().cookie.contains("brief="), "it expired");
    assert!(!names(&session).contains(&"brief".to_owned()));

    for (name, value, domain) in [
        ("hand", FROM_THE_FORM, "shop.localhost"),
        ("bare", "made-up-bare", "0.0.0.0"),
    ] {
        session
            .save_cookie(None, &form(name, value, domain))
            .expect("the form is right");
    }
    let secure = CookieForm {
        is_secure: true,
        ..form("sealed", "made-up-sealed", "0.0.0.0")
    };
    session
        .save_cookie(None, &secure)
        .expect("the form is right");
    for domain in ["co.th", "co.th.", "github.io"] {
        let refused = session.save_cookie(None, &form("no", "made-up-no", domain));
        assert!(
            matches!(
                refused,
                Err(CookieFormError::SharedDomain(_) | CookieFormError::NotADomain)
            ),
            "{domain}: {refused:?}"
        );
    }
    run(&session, "shop", "plain");
    assert_eq!(server.cookies_of_the_last(), ["bare=made-up-bare"]);
    let checked = run(&session, "shop", "check");
    assert!(
        server
            .last()
            .cookie
            .contains(&format!("hand={FROM_THE_FORM}"))
    );
    assert!(console_of(&checked).contains(&"hand ***".to_owned()));

    let before = named(&session, "session_id");
    let changed = CookieForm {
        value: SecretValue::new(CHANGED_IN_THE_FORM),
        ..form("session_id", "", "shop.localhost")
    };
    session
        .save_cookie(Some(&CookiePlace::of(&before)), &changed)
        .expect("the form is right");
    let after = named(&session, "session_id");
    assert!(after.is_http_only);
    assert_eq!(after.same_site, Some(SameSite::Strict));
    run(&session, "shop", "check");
    let header = server.last().cookie;
    assert!(header.contains(CHANGED_IN_THE_FORM) && !header.contains(SESSION_ID));

    run(&session, "shop", "change");
    run(&session, "shop", "check");
    assert!(server.last().cookie.contains(SESSION_CHANGED));
    run(&session, "shop", "drop");
    run(&session, "shop", "check");
    let header = server.last().cookie;
    assert!(
        !header.contains("session_id=") && !header.contains("theme="),
        "{header}"
    );

    let sent_before = server.cookies_of_the_last();
    let hand = CookiePlace::of(&named(&session, "hand"));
    session
        .delete_cookies(&CookieScope::One(hand))
        .expect("the cookies are writable");
    run(&session, "shop", "check");
    assert!(!server.last().cookie.contains("hand="));
    session
        .undo_cookie_delete()
        .expect("the cookies are writable");
    run(&session, "shop", "check");
    assert_eq!(server.cookies_of_the_last(), sent_before);
    session
        .delete_cookies(&CookieScope::Domain("shop.localhost".to_owned()))
        .expect("the cookies are writable");
    run(&session, "shop", "check");
    assert!(server.last().cookie.is_empty());
    session
        .undo_cookie_delete()
        .expect("the cookies are writable");
    run(&session, "shop", "check");
    assert_eq!(server.cookies_of_the_last(), sent_before);

    let shown = format!("{:?}{:?}", session.console(), session.network());
    assert!(shown.contains("csrf_token ***") && shown.contains("/check"));

    let kept = names(&session);
    drop(session);
    drop(app);
    let app = start(app_folder.path(), &clock);
    let session = open(&app, folder.path());
    assert_eq!(names(&session), kept);

    let second = TestFolder::new("second");
    write_the_workspace(second.path(), server.port);
    let elsewhere = open(&app, second.path());
    switch_to(&elsewhere, "dev");
    assert!(names(&elsewhere).is_empty());
    run(&elsewhere, "shop", "check");
    assert!(
        server.last().cookie.is_empty(),
        "a cookie crossed workspaces"
    );

    session
        .delete_cookies(&CookieScope::All)
        .expect("the cookies are writable");
    switch_to(&session, "dev");
    run(&session, "shop", "check");
    assert!(server.last().cookie.is_empty());
    session
        .undo_cookie_delete()
        .expect("the cookies are writable");
    assert_eq!(names(&session), kept);

    let entries = history(&session);
    let check = format!("http://shop.localhost:{}/check", server.port);
    assert!(entries.contains(&(check, 200)), "{entries:?}");
    assert!(entries.iter().all(|(_, status)| *status == 200));

    git(folder.path(), &["add", "-A"]);
    let secrets = [
        SESSION_ID,
        SESSION_CHANGED,
        SCOPED,
        WIDE,
        LOCKED,
        BRIEF,
        FROM_THE_FORM,
        CHANGED_IN_THE_FORM,
        CSRF,
    ];
    assert_index_is_clean(folder.path(), &secrets);
    for value in secrets {
        assert!(!shown.contains(value), "Dev Tools show {value}");
        assert_only_in_secret_files(folder.path(), value);
        assert!(
            files_that_hold(app_folder.path(), value).is_empty(),
            "{value}"
        );
    }
    assert!(!files_that_hold(folder.path(), FROM_THE_FORM).is_empty());
}
