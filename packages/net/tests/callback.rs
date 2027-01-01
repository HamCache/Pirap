#![expect(clippy::unwrap_used, reason = "a failed step of a test should stop it")]

mod common;

use std::io::{ErrorKind, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::thread;
use std::time::{Duration, Instant};

use common::{LONGEST_WAIT, eventually};
use pirap_application::ports::{CallbackError, CallbackListener, StopSwitch};
use pirap_domain::Address;
use pirap_net::{CallbackWords, Callbacks};

type Answered = Result<Vec<(String, String)>, CallbackError>;

struct Login {
    callback: Address,
    stop: StopSwitch,
    waiting: thread::JoinHandle<Answered>,
}

fn callbacks() -> Callbacks {
    let words = |language: &str, received: &str| CallbackWords {
        language: language.to_owned(),
        received: received.to_owned(),
        nothing: "Nothing <came>".to_owned(),
        another: "Another <login>".to_owned(),
    };
    let words = vec![words("en", "Close this tab"), words("th", "ปิด tab นี้ได้")];
    Callbacks::saying(words).that_wait(LONGEST_WAIT)
}

fn free_port() -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.local_addr().unwrap().port()
}

fn login_at(url: &str) -> Login {
    let callback = Address::of(url).unwrap();
    let waiting = callbacks().listen(&callback, "x").unwrap();
    let stop = StopSwitch::default();
    let its_stop = stop.clone();
    Login {
        callback,
        stop,
        waiting: thread::spawn(move || waiting.wait(&its_stop)),
    }
}

fn login() -> Login {
    login_at(&format!("http://127.0.0.1:{}/callback", free_port()))
}

impl Login {
    fn connect(&self) -> TcpStream {
        let stream = TcpStream::connect(("127.0.0.1", self.callback.port)).unwrap();
        stream.set_read_timeout(Some(LONGEST_WAIT)).unwrap();
        stream
    }

    fn say(&self, text: &str) -> String {
        let mut stream = self.connect();
        stream.write_all(text.as_bytes()).unwrap();
        let mut answer = String::new();
        stream.read_to_string(&mut answer).unwrap();
        answer
    }

    fn visit(&self, target: &str, host: &str) -> String {
        self.say(&format!("GET {target} HTTP/1.1\r\nHost: {host}\r\n\r\n"))
    }

    fn host(&self) -> String {
        self.callback.to_string()
    }

    fn hand_over(&self, body: &str, origin: &str) -> String {
        let (host, length) = (self.host(), body.len());
        self.say(&format!(
            "POST /callback HTTP/1.1\r\nHost: {host}\r\nOrigin: {origin}\r\nContent-Length: {length}\r\n\r\n{body}"
        ))
    }

    fn answered(self) -> Answered {
        self.waiting.join().unwrap()
    }
}

fn pairs(pairs: &[(&str, &str)]) -> Answered {
    let pairs = pairs.iter();
    Ok(pairs
        .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
        .collect())
}

#[test]
fn the_answer_comes_from_the_query_and_the_page_says_that_the_tab_can_be_closed() {
    let login = login();
    let page = login.visit("/callback?code=a%2Bb+c&state=x", &login.host());
    assert!(page.starts_with("HTTP/1.1 200 OK\r\n"), "{page}");
    assert!(page.contains("<p lang=\"en\">Close this tab</p>"));
    assert!(page.contains("ปิด tab นี้ได้"));
    assert!(page.contains("Cache-Control: no-store"));
    assert!(!page.contains("a+b c") && !page.contains("a%2Bb"));
    let port = login.callback.port;
    assert_eq!(
        login.answered(),
        pairs(&[("code", "a+b c"), ("state", "x")])
    );
    let again = TcpStream::connect(("127.0.0.1", port));
    assert!(again.is_err(), "nobody listens after the answer");
}

#[test]
fn another_path_another_host_and_another_method_are_refused_and_the_wait_goes_on() {
    let login = login();
    let host = login.host();
    let port = login.callback.port;
    let wrong = [
        login.visit("/favicon.ico", &host),
        login.visit("/callback/more?code=1", &host),
        login.visit("/callback?code=1", "evil.test"),
        login.visit("/callback?code=1", &format!("localhost:{port}")),
        login.say("GET /callback?code=1 HTTP/1.1\r\n\r\n"),
        login.say(&format!(
            "GET /callback?code=1 HTTP/1.1\r\nHost: {host}\r\nHost: {host}\r\n\r\n"
        )),
        login.say(&format!(
            "PUT /callback?code=1 HTTP/1.1\r\nHost: {host}\r\n\r\n"
        )),
        login.say("no request at all\r\n\r\n"),
        login.hand_over("access_token=1", "http://evil.test"),
        login.hand_over("access_token=1", "null"),
    ];
    let statuses: Vec<&str> = wrong.iter().map(|answer| &answer[9..12]).collect();
    let expected = [
        "404", "404", "421", "421", "421", "421", "405", "400", "405", "405",
    ];
    assert_eq!(statuses, expected);
    login.visit("/callback?error=access_denied&state=x", &host);
    assert_eq!(
        login.answered(),
        pairs(&[("error", "access_denied"), ("state", "x")])
    );
}

#[test]
fn a_page_hands_over_what_came_behind_the_hash() {
    let login = login();
    let page = login.visit("/callback", &login.host());
    assert!(page.contains("<script>") && page.contains("location.hash"));
    assert!(page.contains("Nothing &lt;came>"));
    assert!(page.contains(
        "<div id=\"another\" role=\"status\" hidden><p lang=\"en\">Another &lt;login></p>"
    ));
    assert!(page.contains("answer.status===403?'another'"));
    let origin = format!("http://{}", login.host());
    let done = login.hand_over("access_token=t%20k&state=x", &origin);
    assert!(done.starts_with("HTTP/1.1 200 OK"), "{done}");
    let expected = [("access_token", "t k"), ("state", "x")];
    assert_eq!(login.answered(), pairs(&expected));
}

#[test]
fn an_answer_with_the_state_of_another_login_is_given_a_page_and_the_wait_goes_on() {
    let login = login();
    let origin = format!("http://{}", login.host());
    let others = [
        "code=1",
        "error=access_denied",
        "code=1&state=",
        "code=1&state=y",
        "code=1&state=X",
        "code=1&state=y&state=x",
        "code=1&state=x&state=y",
        "access_token=1&state=y",
    ];
    for other in others {
        let visited = login.visit(&format!("/callback?{other}"), &login.host());
        let handed_over = login.hand_over(other, &origin);
        assert!(
            visited.starts_with("HTTP/1.1 200 OK\r\n"),
            "{other}: {visited}"
        );
        assert!(visited.contains("location.hash"), "{other}: {visited}");
        let status = "HTTP/1.1 403 Forbidden\r\n";
        assert!(handed_over.starts_with(status), "{other}: {handed_over}");
    }
    login.visit("/callback?code=2&state=x", &login.host());
    assert_eq!(login.answered(), pairs(&[("code", "2"), ("state", "x")]));
}

#[test]
fn a_hand_over_that_comes_in_pieces_is_read_to_its_end() {
    let login = login();
    let (host, mut stream) = (login.host(), login.connect());
    let head = format!(
        "POST /callback HTTP/1.1\r\nHost: {host}\r\nOrigin: http://{host}\r\nContent-Length: 20\r\n\r\nid_token=1"
    );
    stream.write_all(head.as_bytes()).unwrap();
    login.visit("/favicon.ico", &host);
    login.visit("/favicon.ico", &host);
    stream.write_all(b"23&state=x").unwrap();
    let expected = [("id_token", "123"), ("state", "x")];
    assert_eq!(login.answered(), pairs(&expected));
}

#[test]
fn the_page_may_run_only_its_own_script() {
    let login = login();
    let page = login.visit("/callback", &login.host());
    let script = page.split_once("<script>").unwrap().1;
    let script = script.split_once("</script>").unwrap().0;
    let digest = openssl::sha::sha256(script.as_bytes());
    let digest = openssl::base64::encode_block(&digest);
    assert!(page.contains(&format!("script-src 'sha256-{digest}'")));
    login.stop.stop();
    assert_eq!(login.answered(), Err(CallbackError::Stopped));
}

#[test]
fn a_visit_that_says_nothing_or_comes_in_pieces_does_not_hold_up_the_answer() {
    let login = login();
    let mut silent: Vec<TcpStream> = (0..20).map(|_| login.connect()).collect();
    let end = silent[0].read(&mut [0; 8]);
    assert!(matches!(end, Ok(0)), "the oldest made room: {end:?}");
    let mut slow = login.connect();
    slow.write_all(b"GET /callback?code=1&state=x HT").unwrap();
    login.visit("/favicon.ico", &login.host());
    let rest = format!("TP/1.1\r\nHost: {}\r\n\r\n", login.host());
    slow.write_all(rest.as_bytes()).unwrap();
    assert_eq!(login.answered(), pairs(&[("code", "1"), ("state", "x")]));
    drop(silent);
}

#[test]
fn a_stop_ends_the_wait_at_once_and_frees_the_port() {
    let login = login();
    let port = login.callback.port;
    let _half = login.connect().write_all(b"GET /callback");
    let started = Instant::now();
    login.stop.stop();
    assert_eq!(login.answered(), Err(CallbackError::Stopped));
    assert!(started.elapsed() < Duration::from_secs(1));
    eventually("the port is free", || {
        TcpListener::bind(("127.0.0.1", port)).is_ok()
    });
}

#[test]
fn a_user_who_never_comes_back_ends_in_a_time_out() {
    let callback = Address::of(&format!("http://127.0.0.1:{}/", free_port())).unwrap();
    let waits = callbacks().that_wait(Duration::from_millis(30));
    let waiting = waits.listen(&callback, "x").unwrap();
    let answered = waiting.wait(&StopSwitch::default());
    assert_eq!(answered, Err(CallbackError::Failed(ErrorKind::TimedOut)));
}

#[test]
fn a_port_that_another_program_uses_is_named() {
    let other = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = other.local_addr().unwrap().port();
    let callback = Address::of(&format!("http://127.0.0.1:{port}/callback")).unwrap();
    let taken = callbacks().listen(&callback, "x").err();
    assert_eq!(taken, Some(CallbackError::PortTaken(port)));
}

#[test]
fn only_this_computer_can_reach_the_listener() {
    for host in ["127.0.0.1", "localhost", "app.localhost", "[::1]"] {
        let port = free_port();
        let login = login_at(&format!("http://{host}:{port}/callback"));
        let near = if host == "[::1]" { "::1" } else { "127.0.0.1" };
        assert!(TcpStream::connect((near, port)).is_ok(), "{host}");
        let everywhere = TcpListener::bind(("0.0.0.0", port));
        assert!(everywhere.is_ok(), "{host} took every address");
        login.stop.stop();
        assert_eq!(login.answered(), Err(CallbackError::Stopped));
    }
}

#[test]
fn a_request_without_end_is_refused() {
    let login = login();
    let mut stream = login.connect();
    let long = format!("GET /callback?code={}", "a".repeat(200 * 1024));
    let _ = stream.write_all(long.as_bytes());
    let mut answer = Vec::new();
    let end = stream.read_to_end(&mut answer);
    let waited = end.is_err_and(|error| error.kind() == ErrorKind::WouldBlock);
    assert!(!waited, "it was not refused");
    login.visit("/callback?code=1&state=x", &login.host());
    assert_eq!(login.answered(), pairs(&[("code", "1"), ("state", "x")]));
}
