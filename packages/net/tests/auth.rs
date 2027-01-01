#![expect(clippy::unwrap_used, reason = "a failed step of a test should stop it")]

mod common;
mod support {
    #![allow(dead_code, reason = "the tests inside the package use the rest")]
    pub mod auth;
}

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use bytes::Bytes;
use common::certificates::{HTTP_2, Rules, acceptor};
use common::h2_server::{H2Server, read_all};
use common::{
    LONGEST_WAIT, Seen, Server, answer, http, listen, ok, order, pairs, read_request_body,
    read_request_head, send,
};
use pirap_application::ports::{Answer, CookieJar, Credentials, Payload, SendError, SendOrder};
use pirap_domain::SecretValue;
use pirap_domain::request::{
    AwsSignature, DigestLogin, EdgeGrid, Hawk, HawkAlgorithm, HttpChoice, JwtAlgorithm, JwtBearer,
    NtlmLogin, OAuth1, OAuth1Method, Place,
};
use support::auth::ntlm::{Account, Said};
use support::auth::{
    Received, Verdict, aws, basic, digest, edgegrid, hawk, jwt, ntlm, oauth1, text,
};

const RIGHT: &str = "made-up-secret";
const WRONG: &str = "another-secret";

fn secret(text: &str) -> SecretValue {
    SecretValue::new(text)
}

fn received(seen: &Seen, is_tls: bool) -> Received {
    let mut line = seen.line.split(' ');
    Received {
        is_tls,
        method: line.next().unwrap().to_owned(),
        target: line.next().unwrap().to_owned(),
        headers: seen.headers.clone(),
        body: seen.body.clone(),
    }
}

fn judged(verdict: Verdict) -> Vec<u8> {
    match verdict {
        Ok(()) => ok("welcome"),
        Err(reason) => answer("403 Forbidden", &[], reason),
    }
}

fn said(answer: &Answer) -> String {
    format!(
        "{} {}",
        answer.status,
        String::from_utf8_lossy(&answer.body)
    )
}

fn post(url: String, payload: Payload, credentials: Credentials) -> SendOrder {
    SendOrder {
        payload,
        credentials,
        ..order("POST", url)
    }
}

fn json() -> Payload {
    Payload::Bytes {
        content_type: Some("application/json; charset=utf-8".to_owned()),
        bytes: br#"{"pay":"ann"}"#.to_vec(),
    }
}

fn attached(folder: &tempfile::TempDir) -> Payload {
    let path = folder.path().join("data.json");
    std::fs::write(&path, "0123456789".repeat(30_000)).unwrap();
    Payload::Attached(path)
}

fn only_the_right_one_is_let_in(
    payload: Payload,
    credentials: impl Fn(&str) -> Credentials,
    check: impl Fn(&Received) -> Verdict + Send + Sync + 'static,
) {
    let server = Server::start(move |seen| judged(check(&received(seen, false))));
    let http = http();
    let url = server.url("/a b/c?x=1&y=ก z");
    let mut order = post(url, payload, credentials(RIGHT));
    let let_in = send(&http, &order).unwrap();
    assert_eq!(said(&let_in), "200 welcome");
    order.credentials = credentials(WRONG);
    let kept_out = send(&http, &order).unwrap();
    assert_eq!(kept_out.status, 403, "{}", said(&kept_out));
    assert!(
        !said(&kept_out).contains("no scheme"),
        "{}",
        said(&kept_out)
    );
}

#[test]
fn a_bearer_token_an_oauth_2_token_and_an_openid_token_arrive() {
    only_the_right_one_is_let_in(
        json(),
        |token| Credentials::Text {
            place: Place::Header,
            name: "Authorization".to_owned(),
            value: secret(&format!("Bearer {token}")),
        },
        |received| text::check_header(received, "Authorization", &format!("Bearer {RIGHT}")),
    );
}

#[test]
fn an_api_key_arrives_in_a_header_the_query_or_a_cookie() {
    let key = |place| {
        move |value: &str| Credentials::Text {
            place,
            name: "api_key".to_owned(),
            value: secret(value),
        }
    };
    only_the_right_one_is_let_in(json(), key(Place::Header), |received| {
        text::check_header(received, "api_key", RIGHT)
    });
    only_the_right_one_is_let_in(json(), key(Place::Query), |received| {
        text::check_query(received, "api_key", RIGHT)
    });
    only_the_right_one_is_let_in(json(), key(Place::Cookie), |received| {
        text::check_cookie(received, "api_key", RIGHT)
    });
}

#[test]
fn an_api_key_replaces_a_header_that_pirap_adds() {
    for name in ["User-Agent", "Accept"] {
        let key = |value: &str| Credentials::Text {
            place: Place::Header,
            name: name.to_owned(),
            value: secret(value),
        };
        only_the_right_one_is_let_in(json(), key, move |received| {
            text::check_header(received, name, RIGHT)
        });
    }
    let server = Server::start(|_| ok(""));
    let mut order = order("GET", server.url("/"));
    order.headers = pairs(&[("user-agent", "typed")]);
    order.credentials = Credentials::Text {
        place: Place::Header,
        name: "User-Agent".to_owned(),
        value: secret(RIGHT),
    };
    send(&http(), &order).unwrap();
    let arrived = received(&server.only(), false);
    assert_eq!(text::check_header(&arrived, "User-Agent", "typed"), Ok(()));
}

#[derive(Debug)]
struct Jar;

impl CookieJar for Jar {
    fn header_for(&self, _url: &str) -> Option<SecretValue> {
        Some(secret("session=9"))
    }

    fn take(&self, _url: &str, _set_cookies: &[String]) {}
}

#[test]
fn an_api_key_named_cookie_travels_with_the_cookies_of_the_jar() {
    let server = Server::start(|_| ok(""));
    let mut order = order("GET", server.url("/"));
    order.cookies = Some(Arc::new(Jar));
    order.credentials = Credentials::Text {
        place: Place::Header,
        name: "Cookie".to_owned(),
        value: secret("key=made-up"),
    };
    send(&http(), &order).unwrap();
    let arrived = received(&server.only(), false);
    assert_eq!(arrived.all("cookie"), ["session=9; key=made-up"]);
}

fn basic_login(password: &str) -> Credentials {
    Credentials::Basic {
        username: "ก ann".to_owned(),
        password: secret(password),
    }
}

#[test]
fn a_basic_login_arrives() {
    only_the_right_one_is_let_in(json(), basic_login, |received| {
        basic::check(received, "ก ann", RIGHT)
    });
}

#[test]
fn a_jwt_is_signed_for_the_header_and_the_query() {
    let login = |place| {
        move |key: &str| {
            Credentials::Jwt(JwtBearer {
                algorithm: JwtAlgorithm::Hs256,
                secret: secret(key),
                secret_is_base64: false,
                payload: r#"{"sub":"ann"}"#.to_owned(),
                headers: "{}".to_owned(),
                prefix: "Bearer".to_owned(),
                place,
                query_name: "token".to_owned(),
            })
        }
    };
    let key = || jwt::Key::Shared(RIGHT.as_bytes());
    only_the_right_one_is_let_in(json(), login(Place::Header), move |received| {
        jwt::check(received, "Bearer", "HS256", key()).map(|_| ())
    });
    only_the_right_one_is_let_in(json(), login(Place::Query), move |received| {
        jwt::check_query(received, "token", "HS256", key()).map(|_| ())
    });
}

fn oauth1_login(place: Place) -> impl Fn(&str) -> Credentials {
    move |consumer_secret| {
        Credentials::OAuth1(OAuth1 {
            method: OAuth1Method::HmacSha256,
            consumer_key: "consumer".to_owned(),
            consumer_secret: secret(consumer_secret),
            private_key: secret(""),
            token: "token".to_owned(),
            token_secret: secret("token-secret"),
            place,
            callback: String::new(),
            verifier: String::new(),
            timestamp: None,
            nonce: String::new(),
            version: "1.0".to_owned(),
            realm: "here".to_owned(),
            adds_body_hash: false,
            signs_empty_values: false,
            encodes_header: true,
        })
    }
}

#[test]
fn oauth_1_signs_the_query_and_the_form() {
    for place in [Place::Header, Place::Query] {
        let form = Payload::Form(pairs(&[("a b", "1&2"), ("ก", "+")]));
        only_the_right_one_is_let_in(form, oauth1_login(place), |received| {
            let secrets = oauth1::Secrets {
                consumer: RIGHT,
                token: "token-secret",
                public_pem: b"",
            };
            oauth1::check(received, secrets)
        });
    }
}

fn aws_login(place: Place) -> impl Fn(&str) -> Credentials {
    move |secret_key| {
        Credentials::AwsSignature(AwsSignature {
            access_key: "AKIDMADEUP".to_owned(),
            secret_key: secret(secret_key),
            region: "eu-west-1".to_owned(),
            service: "execute-api".to_owned(),
            session_token: secret("made-up-session"),
            place,
        })
    }
}

fn check_aws(received: &Received) -> Verdict {
    aws::check(received, "AKIDMADEUP", RIGHT)
}

#[test]
fn aws_signs_what_arrives_with_bytes_and_with_a_file() {
    let folder = tempfile::tempdir().unwrap();
    for place in [Place::Header, Place::Query] {
        only_the_right_one_is_let_in(json(), aws_login(place), check_aws);
        only_the_right_one_is_let_in(attached(&folder), aws_login(place), check_aws);
    }
}

fn hawk_login(adds_payload_hash: bool) -> impl Fn(&str) -> Credentials {
    move |key| {
        Credentials::Hawk(Hawk {
            id: "ann".to_owned(),
            key: secret(key),
            algorithm: HawkAlgorithm::Sha256,
            user: String::new(),
            nonce: String::new(),
            ext: "some ext".to_owned(),
            app: String::new(),
            dlg: String::new(),
            timestamp: None,
            adds_payload_hash,
        })
    }
}

#[test]
fn hawk_signs_the_place_and_the_body_with_bytes_and_with_a_file() {
    let folder = tempfile::tempdir().unwrap();
    for adds_payload_hash in [false, true] {
        for payload in [json(), attached(&folder)] {
            only_the_right_one_is_let_in(payload, hawk_login(adds_payload_hash), move |received| {
                let login = hawk::check(received, RIGHT, "sha256")?;
                (login.has_hash == adds_payload_hash)
                    .then_some(())
                    .ok_or_else(|| "the hash of the body is wrong".to_owned())
            });
        }
    }
}

#[test]
fn edgegrid_signs_the_start_of_the_body_and_the_named_headers() {
    let folder = tempfile::tempdir().unwrap();
    for payload in [json(), attached(&folder)] {
        only_the_right_one_is_let_in(
            payload,
            |client_secret| {
                Credentials::EdgeGrid(EdgeGrid {
                    access_token: secret("access"),
                    client_token: secret("client"),
                    client_secret: secret(client_secret),
                    nonce: String::new(),
                    timestamp: String::new(),
                    base_url: String::new(),
                    headers_to_sign: vec!["Content-Type".to_owned()],
                    most_body_bytes: 131_072,
                })
            },
            |received| {
                let client = edgegrid::Client {
                    access_token: "access",
                    client_token: "client",
                    client_secret: RIGHT,
                    headers_to_sign: &["Content-Type"],
                    most_body_bytes: 131_072,
                };
                client.check(received)
            },
        );
    }
}

#[test]
fn aws_signs_the_authority_of_http_2() {
    let handler = Arc::new(
        |request: http::Request<h2::RecvStream>, mut respond: h2::server::SendResponse<Bytes>| {
            Box::pin(async move {
                let (parts, mut body) = request.into_parts();
                let mut headers = vec![(
                    "host".to_owned(),
                    parts.uri.authority().unwrap().to_string(),
                )];
                for (name, value) in &parts.headers {
                    headers.push((name.to_string(), value.to_str().unwrap().to_owned()));
                }
                let received = Received {
                    is_tls: true,
                    method: parts.method.to_string(),
                    target: parts.uri.path_and_query().unwrap().to_string(),
                    headers,
                    body: read_all(&mut body).await.unwrap(),
                };
                let text = check_aws(&received).err().unwrap_or("welcome".to_owned());
                let mut stream = respond
                    .send_response(http::Response::new(()), false)
                    .unwrap();
                stream.send_data(Bytes::from(text), true).unwrap();
            }) as common::h2_server::Work
        },
    );
    let rules = Rules {
        protocols: HTTP_2,
        ..Rules::default()
    };
    let server = H2Server::start(Some(acceptor(rules)), handler);
    let login = aws_login(Place::Header);
    for (key, is_right) in [(RIGHT, true), (WRONG, false)] {
        let order = post(server.tls_url("/a b?x=ก"), json(), login(key));
        let answer = send(&http(), &order).unwrap();
        assert_eq!(answer.http, "HTTP/2");
        assert_eq!(answer.body == b"welcome", is_right, "{}", said(&answer));
    }
}

fn digest_login(password: &str) -> Credentials {
    Credentials::Digest(DigestLogin {
        username: "ก ann".to_owned(),
        password: secret(password),
        never_retries: false,
        realm: String::new(),
        nonce: String::new(),
        algorithm: None,
        qop: String::new(),
        nonce_count: String::new(),
        client_nonce: String::new(),
        opaque: String::new(),
    })
}

fn digest_challenge(
    qop: &'static str,
    nonce: &'static str,
    is_stale: bool,
) -> digest::Challenge<'static> {
    digest::Challenge {
        realm: "made up",
        nonce,
        algorithm: Some("SHA-256"),
        qop: Some(qop),
        opaque: Some("opaque"),
        is_stale,
    }
}

fn asks_again(challenge: &(String, String), reason: &str) -> Vec<u8> {
    let header = (challenge.0.as_str(), challenge.1.as_str());
    answer("401 Unauthorized", &[header], reason)
}

#[test]
fn digest_answers_the_challenge_and_stops_when_it_is_refused() {
    let folder = tempfile::tempdir().unwrap();
    for (qop, payload) in [("auth", json()), ("auth-int", attached(&folder))] {
        let server = Server::start(move |seen| {
            let challenge = digest_challenge(qop, "one", false);
            match challenge.check(&received(seen, false), "ก ann", RIGHT) {
                Ok(_) => ok("welcome"),
                Err(reason) => asks_again(&challenge.header(), &reason),
            }
        });
        let http = http();
        let mut order = post(server.url("/a?b=c"), payload, digest_login(RIGHT));
        let answer = send(&http, &order).unwrap();
        assert_eq!(said(&answer), "200 welcome");
        let hops: Vec<u16> = answer.hops.iter().map(|hop| hop.status).collect();
        assert_eq!(hops, [401]);
        assert!(server.seen().iter().all(|seen| !seen.body.is_empty()));
        order.credentials = digest_login(WRONG);
        let refused = send(&http, &order).unwrap();
        assert!(
            said(&refused).starts_with("401 the response is"),
            "{}",
            said(&refused)
        );
        assert_eq!(server.seen().len(), 4);
    }
}

#[test]
fn digest_answers_again_when_only_the_nonce_is_old() {
    let server = Server::start(|seen| {
        let received = received(seen, false);
        let (old, new) = (
            digest_challenge("auth", "old", false),
            digest_challenge("auth", "new", true),
        );
        if new.check(&received, "ก ann", RIGHT).is_ok() {
            ok("welcome")
        } else if old.check(&received, "ก ann", RIGHT).is_ok() {
            asks_again(&new.header(), "stale")
        } else {
            asks_again(&old.header(), "who are you")
        }
    });
    let order = post(server.url("/"), json(), digest_login(RIGHT));
    assert_eq!(said(&send(&http(), &order).unwrap()), "200 welcome");
    assert_eq!(server.seen().len(), 3);
}

fn ntlm_login(password: &str) -> Credentials {
    Credentials::Ntlm(NtlmLogin {
        username: "ann".to_owned(),
        password: secret(password),
        never_retries: false,
        domain: "MADEUP".to_owned(),
        workstation: "PIRAP".to_owned(),
    })
}

fn ntlm_server(connection: usize) -> ntlm::Server {
    ntlm::Server {
        nonce: [u8::try_from(connection + 1).unwrap(); 8],
        target: "MADEUP",
        time: Some(133_000_000_000_000_000),
    }
}

fn ntlm_says(seen: &Seen) -> Vec<u8> {
    let received = received(seen, false);
    let server = ntlm_server(seen.connection);
    let account = Account {
        user: "ann",
        domain: "MADEUP",
        workstation: "PIRAP",
        password: RIGHT,
    };
    let plain = ("WWW-Authenticate".to_owned(), "NTLM".to_owned());
    match server.listen(&received) {
        Ok(Said::Nothing) => asks_again(&plain, "who are you"),
        Ok(Said::Offer { .. }) => asks_again(&server.challenge(), "prove it"),
        Ok(Said::Answer) => match server.check(&received, account) {
            Ok(()) => ok("welcome"),
            Err(reason) => asks_again(&plain, &reason),
        },
        Err(reason) => asks_again(&plain, &reason),
    }
}

fn start_ntlm() -> Server {
    Server::start(ntlm_says)
}

#[test]
fn ntlm_proves_itself_on_the_connection_that_asked() {
    let server = start_ntlm();
    let http = http();
    let answer = send(&http, &post(server.url("/a"), json(), ntlm_login(RIGHT))).unwrap();
    assert_eq!(said(&answer), "200 welcome");
    let hops: Vec<u16> = answer.hops.iter().map(|hop| hop.status).collect();
    assert_eq!(hops, [401, 401]);
    let seen = server.seen();
    assert_eq!(seen.len(), 3);
    assert_eq!(seen[1].connection, seen[2].connection);
    assert!(seen.iter().all(|seen| seen.body == br#"{"pay":"ann"}"#));

    let refused = send(&http, &post(server.url("/a"), json(), ntlm_login(WRONG))).unwrap();
    assert_eq!(said(&refused), "401 the proof is wrong");
    assert_eq!(server.seen().len(), 6);
}

#[test]
fn a_connection_that_ntlm_logged_in_is_not_lent_to_another_request() {
    let server = start_ntlm();
    let http = http();
    send(&http, &post(server.url("/a"), json(), ntlm_login(RIGHT))).unwrap();
    let logged_in = server.seen()[2].connection;
    for credentials in [Credentials::None, ntlm_login(WRONG)] {
        send(&http, &post(server.url("/b"), json(), credentials)).unwrap();
    }
    let seen = server.seen();
    assert!(seen.len() > 3);
    assert!(seen[3..].iter().all(|seen| seen.connection != logged_in));
}

fn ntlm_that_answers_before_the_body(
    then: impl Fn(&mut TcpStream, &mut Vec<u8>, Seen) -> Option<Seen> + Send + Sync + 'static,
) -> SocketAddr {
    listen(move |mut stream, index| {
        let mut buffer = Vec::new();
        while let Some(seen) = read_request_head(&mut stream, &mut buffer, index) {
            if stream.write_all(&ntlm_says(&seen)).is_err()
                || then(&mut stream, &mut buffer, seen).is_none()
            {
                return;
            }
        }
    })
}

#[test]
fn ntlm_with_a_large_body_logs_in_although_the_server_answers_before_it_read_the_body() {
    const SIZE: usize = 20_000_000;
    let address = ntlm_that_answers_before_the_body(|stream, buffer, seen| {
        read_request_body(stream, buffer, seen)
    });
    let large = Payload::Bytes {
        content_type: None,
        bytes: vec![b'x'; SIZE],
    };
    let answer = send(
        &http(),
        &post(format!("http://{address}/"), large, ntlm_login(RIGHT)),
    )
    .unwrap();
    assert_eq!(said(&answer), "200 welcome");
    let sent: Vec<u64> = answer.hops.iter().map(|hop| hop.sent.body_size).collect();
    assert_eq!((sent.len(), sent[1]), (2, SIZE as u64));
    assert_eq!(answer.sent.body_size, SIZE as u64);
}

fn is_a_login_cut_short(answer: &Result<Answer, SendError>) -> bool {
    matches!(answer, Err(SendError::BadCredentials(reason)) if reason.contains("NTLM"))
}

#[test]
fn ntlm_says_so_when_the_server_closes_in_the_middle_of_the_login() {
    let count = Arc::new(AtomicUsize::new(0));
    let asked = Arc::clone(&count);
    let server = Server::start(move |seen| {
        asked.fetch_add(1, Ordering::SeqCst);
        let says = String::from_utf8(ntlm_says(seen)).unwrap();
        says.replacen("\r\n", "\r\nConnection: close\r\n", 1)
            .into_bytes()
    });
    let answer = send(&http(), &post(server.url("/"), json(), ntlm_login(RIGHT)));
    assert!(is_a_login_cut_short(&answer), "{answer:?}");
    assert_eq!(count.load(Ordering::SeqCst), 2);
}

#[test]
fn ntlm_ends_when_the_server_reads_no_more_of_the_body() {
    let address = ntlm_that_answers_before_the_body(|stream, _, _| {
        while !matches!(stream.peek(&mut [0; 1]), Ok(0) | Err(_)) {
            std::thread::sleep(Duration::from_millis(20));
        }
        None
    });
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("large");
    let file = std::fs::File::create(&path).unwrap();
    file.set_len(1 << 40).unwrap();
    let mut order = post(
        format!("http://{address}/"),
        Payload::Attached(path),
        ntlm_login(RIGHT),
    );
    order.settings.timeout = None;
    let started = Instant::now();
    let answer = send(&http(), &order);
    assert!(is_a_login_cut_short(&answer), "{answer:?}");
    assert!(started.elapsed() < LONGEST_WAIT);
}

#[test]
fn a_redirect_after_an_ntlm_login_does_not_wait_for_its_body() {
    let address = listen(|mut stream, index| {
        let mut buffer = Vec::new();
        while let Some(seen) = common::read_request(&mut stream, &mut buffer, index) {
            let says = ntlm_says(&seen);
            if seen.line.contains("/from") && says.starts_with(b"HTTP/1.1 200") {
                stream
                    .write_all(
                        b"HTTP/1.1 303 See Other\r\nLocation: /to\r\nContent-Length: 9\r\n\r\n",
                    )
                    .unwrap();
                let _ = stream.read(&mut [0; 1]);
                return;
            }
            stream.write_all(&says).unwrap();
        }
    });
    let mut order = post(format!("http://{address}/from"), json(), ntlm_login(RIGHT));
    order.settings.timeout = Some(LONGEST_WAIT);
    let started = Instant::now();
    assert_eq!(said(&send(&http(), &order).unwrap()), "200 welcome");
    assert!(started.elapsed() < Duration::from_secs(1));
}

#[test]
fn a_server_that_does_not_get_the_ntlm_login_may_talk_http_2() {
    let rules = Rules {
        protocols: HTTP_2,
        ..Rules::default()
    };
    let other = H2Server::start(Some(acceptor(rules)), common::h2_server::echo());
    let place = other.tls_url("/to");
    let server =
        Server::start(move |_| answer("307 Temporary Redirect", &[("Location", &place)], ""));
    let order = post(server.url("/"), json(), ntlm_login(RIGHT));
    assert_eq!(send(&http(), &order).unwrap().http, "HTTP/2");
}

#[test]
fn ntlm_never_talks_http_2() {
    let mut order = post("http://127.0.0.1:1/".to_owned(), json(), ntlm_login(RIGHT));
    order.settings.http = HttpChoice::Http2;
    assert!(matches!(
        send(&http(), &order),
        Err(SendError::BadCredentials(_))
    ));
    let rules = Rules {
        protocols: common::certificates::EITHER,
        ..Rules::default()
    };
    let server = Server::tls(acceptor(rules), |_| ok(""));
    order.url = server.tls_url("/");
    order.settings.http = HttpChoice::Automatic;
    assert_eq!(send(&http(), &order).unwrap().http, "HTTP/1.1");
}

type Check = fn(&Received) -> Verdict;

#[test]
fn another_host_gets_the_login_only_when_the_settings_say_so() {
    let kinds: [(Credentials, Check); 4] = [
        (basic_login(RIGHT), |received| {
            basic::check(received, "ก ann", RIGHT)
        }),
        (aws_login(Place::Header)(RIGHT), check_aws),
        (aws_login(Place::Query)(RIGHT), check_aws),
        (
            Credentials::Text {
                place: Place::Header,
                name: "X-Api-Key".to_owned(),
                value: secret(RIGHT),
            },
            |received| text::check_header(received, "X-Api-Key", RIGHT),
        ),
    ];
    for (credentials, check) in kinds {
        for sends_on in [false, true] {
            let first = Arc::new(Mutex::new(Vec::new()));
            let other = Server::start(|_| ok("other"));
            let place = other.url("/to?z=1");
            let kept = Arc::clone(&first);
            let server = Server::start(move |seen| {
                kept.lock().unwrap().push(check(&received(seen, false)));
                answer("307 Temporary Redirect", &[("Location", &place)], "")
            });
            let mut order = post(server.url("/from"), json(), credentials.clone());
            order.settings.send_auth_to_other_hosts = sends_on;
            let answer = send(&http(), &order).unwrap();
            assert_eq!(said(&answer), "200 other");
            assert_eq!(*first.lock().unwrap(), [Ok(())]);
            let seen = other.only();
            let arrived = received(&seen, false);
            if sends_on {
                assert_eq!(check(&arrived), Ok(()));
            } else {
                assert_eq!(arrived.target, "/to?z=1");
                assert!(!seen.head.contains(RIGHT));
                for name in [
                    "Authorization",
                    "X-Api-Key",
                    "X-Amz-Date",
                    "X-Amz-Security-Token",
                ] {
                    assert_eq!(arrived.header(name), None);
                }
            }
        }
    }
}

#[test]
fn a_redirect_on_the_same_host_is_signed_again_for_its_own_place() {
    let server = Server::start(|seen| {
        let verdict = check_aws(&received(seen, false));
        if verdict.is_ok() && seen.line.contains("/from") {
            answer("303 See Other", &[("Location", "/to?q=ก")], "")
        } else {
            judged(verdict)
        }
    });
    for place in [Place::Header, Place::Query] {
        let order = post(server.url("/from"), json(), aws_login(place)(RIGHT));
        assert_eq!(said(&send(&http(), &order).unwrap()), "200 welcome");
    }
}

#[test]
fn an_endless_challenge_ends() {
    let count = Arc::new(AtomicUsize::new(0));
    let asked = Arc::clone(&count);
    let server = Server::start(move |_| {
        let nonce = asked.fetch_add(1, Ordering::SeqCst);
        let header = format!("Digest realm=\"r\", nonce=\"{nonce}\", stale=true");
        answer("401 Unauthorized", &[("WWW-Authenticate", &header)], "")
    });
    let order = post(server.url("/"), json(), digest_login(RIGHT));
    assert_eq!(send(&http(), &order).unwrap().status, 401);
    assert!(count.load(Ordering::SeqCst) <= 6);
}
