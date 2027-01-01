#![expect(clippy::unwrap_used, reason = "a failed step of a test should stop it")]

mod common;

use std::fs;
use std::io::{Read, Write};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use common::certificates::{
    self, EITHER, ELSEWHERE, HTTP_2, Rules, STRANGER, acceptor, write_old_pfx, write_pem, write_pfx,
};
use common::h2_server::{H2Server, echo};
use common::{
    NOTHING_LISTENS, Server, answer, http, http_with, listen, ok, order, pairs, read_request, send,
    text_order,
};
use openssl::ssl::SslOptions;
use pirap_application::ports::{
    AddedState, AddedValue, Answer, Certificate, CookieJar, Credentials, Payload, Proxy, SendError,
    SendOrder,
};
use pirap_domain::SecretValue;
use pirap_domain::request::{HttpChoice, Place, TlsVersion};
use pirap_net::{Http, SystemProxies, added_headers};

fn text(answer: &Answer) -> String {
    String::from_utf8(answer.body.clone()).unwrap()
}

fn header_of<'a>(headers: &'a [(String, String)], wanted: &str) -> Option<&'a str> {
    headers
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case(wanted))
        .map(|(_, value)| value.as_str())
}

mod headers {
    use super::*;

    #[test]
    fn typed_names_and_their_order_reach_an_http_1_server_as_typed() {
        let server = Server::start(|_| ok(""));
        let mut order = order("GET", server.url("/a?b=c"));
        order.headers = pairs(&[
            ("x-ONE", "1"),
            ("Accept", "text/x"),
            ("X-two", "2"),
            ("x-ONE", "3"),
        ]);
        let answer = send(&http(), &order).unwrap();
        let seen = server.only();
        assert_eq!(seen.line, "GET /a?b=c HTTP/1.1");
        let version = env!("CARGO_PKG_VERSION");
        let expected = format!(
            "GET /a?b=c HTTP/1.1\r\nHost: {}\r\nx-ONE: 1\r\nAccept: text/x\r\nX-two: 2\r\nx-ONE: 3\r\n\
             User-Agent: Pirap/{version}\r\nAccept-Encoding: gzip, br, zstd, deflate\r\n\
             Connection: keep-alive\r\n\r\n",
            server.address
        );
        assert_eq!(seen.head, expected);
        assert_eq!(answer.sent.headers, seen.headers);
        assert_eq!(answer.http, "HTTP/1.1");
    }

    #[test]
    fn an_added_header_that_is_turned_off_stays_home() {
        let server = Server::start(|_| ok(""));
        let mut order = text_order("POST", server.url("/"), "hello");
        order.added_headers_off = [
            "host",
            "User-Agent",
            "ACCEPT",
            "Accept-Encoding",
            "Connection",
            "Content-Type",
        ]
        .map(str::to_owned)
        .to_vec();
        send(&http(), &order).unwrap();
        assert_eq!(server.only().names(), ["Content-Length"]);
    }

    #[test]
    fn a_body_without_its_length_goes_in_chunks() {
        let server = Server::start(|_| ok(""));
        let mut order = text_order("POST", server.url("/"), "hello");
        order.added_headers_off = vec!["Content-Length".to_owned()];
        send(&http(), &order).unwrap();
        let seen = server.only();
        assert_eq!(seen.header("Transfer-Encoding"), Some("chunked"));
        assert_eq!(seen.wire_body, b"5\r\nhello\r\n0\r\n\r\n");
    }

    #[test]
    fn a_typed_length_is_sent_and_its_connection_is_not_used_again() {
        let server = Server::start(|_| ok(""));
        let http = http();
        let mut order = text_order("POST", server.url("/"), "hello");
        order.headers = pairs(&[("content-length", "3")]);
        send(&http, &order).unwrap();
        send(&http, &super::order("GET", server.url("/"))).unwrap();
        let seen = server.seen();
        assert_eq!(
            seen[0]
                .names()
                .iter()
                .filter(|name| name.eq_ignore_ascii_case("content-length"))
                .count(),
            1
        );
        assert_eq!(seen[0].text(), "hel");
        let last = seen.last().unwrap();
        assert_eq!((last.line.as_str(), last.connection), ("GET / HTTP/1.1", 1));
    }

    #[test]
    fn a_header_or_method_that_breaks_the_request_is_refused() {
        let http = http();
        let url = format!("http://{}/", *NOTHING_LISTENS);
        for (name, value) in [("X", "a\r\nY: b"), ("X Y", "a"), ("", "a"), ("X", "a\0b")] {
            let mut order = order("GET", url.clone());
            order.headers = pairs(&[(name, value)]);
            assert_eq!(
                send(&http, &order),
                Err(SendError::BadHeader(name.to_owned()))
            );
        }
        for method in ["", "GET /", "CONNECT"] {
            let refused = send(&http, &order(method, url.clone()));
            assert_eq!(refused, Err(SendError::BadMethod(method.to_owned())));
        }
    }

    #[test]
    fn the_headers_tab_lists_what_would_be_added() {
        let mut order = text_order("POST", "https://api.test:8443/x", "hello");
        order.headers = pairs(&[("accept", "text/x")]);
        order.added_headers_off = vec!["user-agent".to_owned()];
        order.cookies = Some(Arc::new(Jar::default()));
        let listed: Vec<_> = added_headers(&order)
            .into_iter()
            .map(|header| {
                let value = match header.value {
                    AddedValue::Text(text) => text,
                    AddedValue::FoundWhenSent => "?".to_owned(),
                    AddedValue::FromTheCookies => "jar".to_owned(),
                };
                (header.name, value, header.state)
            })
            .collect();
        let agent = format!("Pirap/{}", env!("CARGO_PKG_VERSION"));
        let expected = [
            ("Host", "api.test:8443", AddedState::Sent),
            ("User-Agent", agent.as_str(), AddedState::TurnedOff),
            ("Accept", "*/*", AddedState::Replaced),
            (
                "Accept-Encoding",
                "gzip, br, zstd, deflate",
                AddedState::Sent,
            ),
            ("Connection", "keep-alive", AddedState::Sent),
            ("Content-Type", "text/plain", AddedState::Sent),
            ("Content-Length", "5", AddedState::Sent),
            ("Cookie", "jar", AddedState::Sent),
        ]
        .map(|(name, value, state)| (name, value.to_owned(), state));
        assert_eq!(listed, expected);
    }

    fn listed_as_sent(order: &SendOrder) -> Vec<(String, Option<String>)> {
        added_headers(order)
            .into_iter()
            .filter(|header| header.state == AddedState::Sent)
            .map(|header| {
                let value = match header.value {
                    AddedValue::Text(text) => Some(text),
                    AddedValue::FoundWhenSent | AddedValue::FromTheCookies => None,
                };
                (header.name.to_owned(), value)
            })
            .collect()
    }

    fn check_the_list(order: &SendOrder, seen: &[(String, String)]) {
        let added: Vec<_> = seen
            .iter()
            .filter(|(name, value)| {
                !order
                    .headers
                    .iter()
                    .any(|(typed, text)| typed.eq_ignore_ascii_case(name) && text == value)
            })
            .collect();
        let listed = listed_as_sent(order);
        let names = |rows: Vec<&String>| {
            let mut names: Vec<_> = rows.iter().map(|name| name.to_ascii_lowercase()).collect();
            names.sort();
            names
        };
        assert_eq!(
            names(listed.iter().map(|(name, _)| name).collect()),
            names(added.iter().map(|(name, _)| name).collect()),
            "{order:?}"
        );
        for (name, value) in listed {
            let found = added
                .iter()
                .find(|(added, _)| added.eq_ignore_ascii_case(&name));
            assert!(
                value.is_none_or(|value| found.unwrap().1 == value),
                "{name}"
            );
        }
    }

    #[test]
    fn the_headers_tab_lists_exactly_what_is_sent() {
        let typed: [&[(&str, &str)]; 5] = [
            &[],
            &[("transfer-encoding", "chunked")],
            &[("Transfer-Encoding", "made-up")],
            &[("Content-Length", "5")],
            &[("accept", "text/x"), ("Content-Type", "text/x")],
        ];
        let off: [&[&str]; 4] = [
            &[],
            &["Content-Length"],
            &["content-length", "Transfer-Encoding"],
            &["Host", "User-Agent", "Accept-Encoding", "Connection"],
        ];
        let address = listen(|mut stream, index| {
            let mut buffer = Vec::new();
            if let Some(seen) = read_request(&mut stream, &mut buffer, index) {
                let closes = [("Connection", "close")];
                stream
                    .write_all(&answer("200 OK", &closes, seen.head))
                    .unwrap();
            }
        });
        let second = H2Server::start(None, echo());
        let http = http();
        for (method, body) in [
            ("GET", ""),
            ("POST", ""),
            ("GET", "hello"),
            ("POST", "hello"),
        ] {
            let fits = |rows: &&&[(&str, &str)]| {
                !rows.contains(&("Content-Length", "5")) || body.len() == 5
            };
            for typed in typed.iter().filter(fits) {
                for off in off {
                    let mut order = text_order(method, format!("http://{address}/"), body);
                    order.headers = pairs(typed);
                    order.added_headers_off = off.iter().map(|name| (*name).to_owned()).collect();
                    let answer = send(&http, &order).unwrap();
                    check_the_list(&order, &answer.sent.headers);
                    let head = text(&answer);
                    for (name, value) in &answer.sent.headers {
                        assert!(head.contains(&format!("\r\n{name}: {value}\r\n")), "{head}");
                    }
                    order.url = second.url("/");
                    order.settings.http = HttpChoice::Http2;
                    let mut sent = send(&http, &order).unwrap().sent.headers;
                    let (_, authority) = sent.remove(0);
                    if !off.contains(&"Host") {
                        sent.push(("host".to_owned(), authority));
                    }
                    check_the_list(&order, &sent);
                }
            }
        }
    }

    #[test]
    fn the_headers_tab_knows_what_an_api_key_replaces() {
        const KEY: &str = "made-up-key";
        let server = Server::start(|_| ok(""));
        let http = http();
        for place in [Place::Header, Place::Query, Place::Cookie] {
            for name in [
                "user-agent",
                "Accept",
                "Connection",
                "Accept-Encoding",
                "Cookie",
                "X-Key",
            ] {
                for (typed, off) in [(None, false), (Some("typed"), false), (None, true)] {
                    let mut order = text_order("GET", server.url("/"), "");
                    let jar = Jar::default();
                    jar.take("", &["jar=1".to_owned()]);
                    order.cookies = Some(Arc::new(jar));
                    order.credentials = Credentials::Text {
                        place,
                        name: name.to_owned(),
                        value: SecretValue::new(KEY),
                    };
                    order.headers = typed
                        .map(|typed| (name.to_owned(), typed.to_owned()))
                        .into_iter()
                        .collect();
                    if off {
                        order.added_headers_off = vec![name.to_owned()];
                    }
                    send(&http, &order).unwrap();
                    let seen = server.seen().pop().unwrap();
                    for header in added_headers(&order) {
                        let what =
                            format!("{} with {name} in {place:?}, {typed:?}, {off}", header.name);
                        let values: Vec<_> = seen
                            .headers
                            .iter()
                            .filter(|(name, _)| name.eq_ignore_ascii_case(header.name))
                            .map(|(_, value)| value.as_str())
                            .collect();
                        let own = match header.value {
                            AddedValue::Text(own) => own,
                            AddedValue::FromTheCookies => "jar=1".to_owned(),
                            AddedValue::FoundWhenSent => unreachable!(),
                        };
                        let is_there = values
                            .iter()
                            .any(|value| value.split("; ").any(|part| part == own));
                        assert_eq!(
                            is_there,
                            header.state == AddedState::Sent,
                            "{what}: {values:?}"
                        );
                        let is_another = !is_there && !values.is_empty();
                        let is_a_cookie_key = header.name == "Cookie" && typed.is_none();
                        if !is_a_cookie_key {
                            assert_eq!(
                                is_another,
                                header.state == AddedState::Replaced,
                                "{what}: {values:?}"
                            );
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn a_login_in_the_url_becomes_basic_authentication() {
        let server = Server::start(|_| ok(""));
        let url = format!("http://ann:p%40ss@{}/", server.address);
        let answer = send(&http(), &order("GET", url)).unwrap();
        assert_eq!(
            server.only().header("Authorization"),
            Some("Basic YW5uOnBAc3M=")
        );
        assert_eq!(answer.sent.url, server.url("/"));
    }

    #[test]
    fn a_login_in_the_url_gives_way_only_to_an_auth_that_writes_the_same_header() {
        const OF_THE_URL: &str = "Basic YW5uOnBAc3M=";
        let key = |place, name: &str| Credentials::Text {
            place,
            name: name.to_owned(),
            value: SecretValue::new("made-up-key"),
        };
        let basic = Credentials::Basic {
            username: "bob".to_owned(),
            password: SecretValue::new("made-up"),
        };
        for (credentials, expected) in [
            (key(Place::Header, "X-Key"), OF_THE_URL),
            (key(Place::Query, "Authorization"), OF_THE_URL),
            (key(Place::Cookie, "key"), OF_THE_URL),
            (key(Place::Header, "authorization"), "made-up-key"),
            (basic, "Basic Ym9iOm1hZGUtdXA="),
        ] {
            let server = Server::start(|_| ok(""));
            let mut order = order("GET", format!("http://ann:p%40ss@{}/", server.address));
            order.credentials = credentials;
            let answer = send(&http(), &order).unwrap();
            let seen = server.only();
            let written: Vec<&str> = seen
                .headers
                .iter()
                .filter(|(name, _)| name.eq_ignore_ascii_case("Authorization"))
                .map(|(_, value)| value.as_str())
                .collect();
            assert_eq!(written, [expected], "{:?}", order.credentials);
            assert_eq!(
                header_of(&answer.sent.headers, "Authorization"),
                Some(expected)
            );
        }
    }
}

mod url {
    use super::*;

    #[test]
    fn encoding_happens_once_and_only_where_it_must() {
        let server = Server::start(|_| ok(""));
        send(&http(), &order("GET", server.url("/a b/ก%20x?q={1}#part"))).unwrap();
        assert_eq!(
            server.only().line,
            "GET /a%20b/%E0%B8%81%20x?q=%7B1%7D HTTP/1.1"
        );
    }

    #[test]
    fn without_encoding_the_url_goes_as_typed_or_not_at_all() {
        let server = Server::start(|_| ok(""));
        let http = http();
        let mut order = order("GET", server.url("/{a}|ก?q=\"<%zz>\""));
        order.settings.encode_url = false;
        send(&http, &order).unwrap();
        assert_eq!(server.only().line, "GET /{a}|ก?q=\"<%zz>\" HTTP/1.1");
        for path in ["/a b", "/a\r\nX: 1", "/?a\tb"] {
            order.url = server.url(path);
            let refused = send(&http, &order).unwrap_err();
            assert!(matches!(refused, SendError::BadUrl(_)), "{refused:?}");
        }
        assert_eq!(server.seen().len(), 1);
    }
}

mod versions {
    use super::*;

    fn tls_h2(protocols: &'static [u8]) -> H2Server {
        let rules = Rules {
            protocols,
            ..Rules::default()
        };
        H2Server::start(Some(acceptor(rules)), echo())
    }

    #[test]
    fn automatic_takes_http_2_when_the_server_offers_it() {
        let server = tls_h2(EITHER);
        let mut order = text_order("POST", server.tls_url("/x?y=1"), "hello");
        order.headers = pairs(&[("X-One", "1"), ("TE", "gzip")]);
        let answer = send(&http(), &order).unwrap();
        assert_eq!(
            (answer.status, answer.http.as_str(), answer.reason.as_str()),
            (200, "HTTP/2", "OK")
        );
        let text = text(&answer);
        let place = format!("https://localhost:{}/x?y=1", server.address.port());
        assert!(text.starts_with(&format!("POST {place}\n")), "{text}");
        assert!(
            text.contains("x-one: 1\n") && text.contains("content-length: 5\n"),
            "{text}"
        );
        assert!(
            !text.contains("connection:") && !text.contains("\nte:"),
            "{text}"
        );
        assert!(text.ends_with("\n\nhello"), "{text}");
        assert_eq!(
            answer.headers,
            pairs(&[("set-cookie", "a=1"), ("set-cookie", "b=2")])
        );
        assert_eq!(answer.sent.headers[0].0, ":authority");
    }

    #[test]
    fn automatic_falls_back_to_http_1() {
        let server = Server::tls(acceptor(Rules::default()), |_| ok("one"));
        let answer = send(&http(), &order("GET", server.tls_url("/"))).unwrap();
        assert_eq!(answer.http, "HTTP/1.1");
    }

    #[test]
    fn http_1_only_never_offers_http_2() {
        let rules = Rules {
            protocols: EITHER,
            ..Rules::default()
        };
        let server = Server::tls(acceptor(rules), |_| ok("one"));
        let mut order = order("GET", server.tls_url("/"));
        order.settings.http = HttpChoice::Http1;
        assert_eq!(send(&http(), &order).unwrap().http, "HTTP/1.1");
    }

    #[test]
    fn http_2_only_refuses_a_server_without_it() {
        let server = Server::tls(acceptor(Rules::default()), |_| ok("one"));
        let mut order = order("GET", server.tls_url("/"));
        order.settings.http = HttpChoice::Http2;
        assert!(matches!(send(&http(), &order), Err(SendError::Tls(_))));
        assert_eq!(
            send(&http(), &super::order("GET", tls_h2(HTTP_2).tls_url("/")))
                .unwrap()
                .http,
            "HTTP/2"
        );
    }

    #[test]
    fn http_2_only_works_without_tls() {
        let server = H2Server::start(None, echo());
        let mut order = order("GET", server.url("/plain"));
        order.settings.http = HttpChoice::Http2;
        let answer = send(&http(), &order).unwrap();
        assert_eq!(answer.http, "HTTP/2");
        assert!(text(&answer).starts_with(&format!("GET http://{}/plain\n", server.address)));
        assert_eq!(answer.tls, None);
    }

    #[test]
    fn a_url_too_long_for_http_2_is_refused_for_its_length() {
        let server = H2Server::start(None, echo());
        let mut order = order("GET", server.url(&format!("/?q={}", "a".repeat(66_000))));
        order.settings.http = HttpChoice::Http2;
        let Err(SendError::BadUrl(reason)) = send(&http(), &order) else {
            panic!("a URL of 66 KB was sent");
        };
        assert!(
            reason.contains("66004") && reason.contains("65534"),
            "{reason}"
        );
        assert!(
            !reason.contains("aaa") && !reason.contains("character that"),
            "{reason}"
        );
    }

    #[test]
    fn many_requests_share_one_http_2_connection() {
        let server = tls_h2(HTTP_2);
        let http = http();
        send(&http, &order("GET", server.tls_url("/first"))).unwrap();
        std::thread::scope(|scope| {
            for index in 0..8 {
                let (http, server) = (&http, &server);
                scope.spawn(move || {
                    let path = format!("/{index}");
                    let answer = send(http, &order("GET", server.tls_url(&path))).unwrap();
                    assert!(text(&answer).contains(&path));
                });
            }
        });
        assert_eq!(server.connections(), 1);
    }
}

mod tls {
    use super::*;

    #[test]
    fn a_known_authority_is_trusted_by_name_and_by_address() {
        let server = Server::tls(acceptor(Rules::default()), |_| ok(""));
        let answer = send(&http(), &order("GET", server.tls_url("/"))).unwrap();
        let facts = answer.tls.unwrap();
        assert_eq!(
            (facts.version.as_str(), facts.is_trusted),
            ("TLSv1.3", true)
        );
        assert!(facts.cipher.starts_with("TLS_"), "{}", facts.cipher);
        assert_eq!(answer.remote, Some(server.address.to_string()));
        let url = format!("https://{}/", server.address);
        assert!(
            send(&http(), &order("GET", url))
                .unwrap()
                .tls
                .unwrap()
                .is_trusted
        );
    }

    fn with(identity: &'static certificates::Identity) -> Server {
        let rules = Rules {
            identity,
            ..Rules::default()
        };
        Server::tls(acceptor(rules), |_| ok("in"))
    }

    #[test]
    fn a_host_with_a_final_dot_is_the_host_without_it() {
        let server = with(&certificates::LOCALHOST);
        let url = |host: &str| format!("https://{host}:{}/", server.address.port());
        let answer = send(&http(), &order("GET", url("localhost."))).unwrap();
        assert_eq!(answer.status, 200);
        assert_eq!(answer.tls.map(|tls| tls.is_trusted), Some(true));
        let refused = send(
            &http(),
            &order(
                "GET",
                format!("https://localhost.:{}/", with(&ELSEWHERE).address.port()),
            ),
        );
        assert!(
            matches!(refused, Err(SendError::NotTrusted(_))),
            "{refused:?}"
        );
    }

    #[test]
    fn a_stranger_and_a_wrong_name_are_refused_before_anything_is_sent() {
        for identity in [&*STRANGER, &*ELSEWHERE] {
            let server = with(identity);
            let refused = send(&http(), &order("GET", server.tls_url("/")));
            assert!(
                matches!(refused, Err(SendError::NotTrusted(_))),
                "{refused:?}"
            );
            assert!(server.seen().is_empty());
        }
    }

    #[test]
    fn the_roots_of_macos_do_not_trust_an_authority_nobody_added() {
        let server = Server::tls(acceptor(Rules::default()), |_| ok(""));
        let refused = send(&Http::new().unwrap(), &order("GET", server.tls_url("/")));
        assert!(
            matches!(refused, Err(SendError::NotTrusted(_))),
            "{refused:?}"
        );
    }

    #[test]
    fn without_the_check_the_answer_still_says_the_server_is_not_trusted() {
        for identity in [&*STRANGER, &*ELSEWHERE] {
            let mut order = order("GET", with(identity).tls_url("/"));
            order.settings.verify_tls = false;
            let answer = send(&http(), &order).unwrap();
            assert_eq!(text(&answer), "in");
            assert!(!answer.tls.unwrap().is_trusted);
        }
        let mut order = order("GET", with(&certificates::LOCALHOST).tls_url("/"));
        order.settings.verify_tls = false;
        assert!(send(&http(), &order).unwrap().tls.unwrap().is_trusted);
    }

    #[test]
    fn a_connection_that_was_not_checked_is_not_lent_to_a_checked_request() {
        let server = with(&STRANGER);
        let http = http();
        let mut order = order("GET", server.tls_url("/"));
        order.settings.verify_tls = false;
        send(&http, &order).unwrap();
        order.settings.verify_tls = true;
        assert!(matches!(send(&http, &order), Err(SendError::NotTrusted(_))));
    }

    fn only(version: TlsVersion) -> SslOptions {
        let of = |version| match version {
            TlsVersion::V1_0 => SslOptions::NO_TLSV1,
            TlsVersion::V1_1 => SslOptions::NO_TLSV1_1,
            TlsVersion::V1_2 => SslOptions::NO_TLSV1_2,
            TlsVersion::V1_3 => SslOptions::NO_TLSV1_3,
        };
        TlsVersion::ALL
            .into_iter()
            .filter(|other| *other != version)
            .map(of)
            .fold(SslOptions::empty(), |all, one| all | one)
    }

    #[test]
    fn each_tls_version_works_when_it_is_on_and_not_when_it_is_off() {
        for (version, name) in [
            (TlsVersion::V1_0, "TLSv1"),
            (TlsVersion::V1_1, "TLSv1.1"),
            (TlsVersion::V1_2, "TLSv1.2"),
            (TlsVersion::V1_3, "TLSv1.3"),
        ] {
            let rules = Rules {
                off: only(version),
                ..Rules::default()
            };
            let server = Server::tls(acceptor(rules), |_| ok(""));
            let mut order = order("GET", server.tls_url("/"));
            order.settings.tls_versions_off = Vec::new();
            let answer = send(&http(), &order).unwrap();
            assert_eq!(answer.tls.unwrap().version, name);
            order.settings.tls_versions_off = vec![version];
            let refused = send(&http(), &order);
            assert!(
                matches!(refused, Err(SendError::Tls(_))),
                "{name}: {refused:?}"
            );
        }
    }

    #[test]
    fn turning_every_version_off_is_an_error() {
        let mut order = order("GET", "https://127.0.0.1:1/");
        let server = Server::tls(acceptor(Rules::default()), |_| ok(""));
        order.url = server.tls_url("/");
        order.settings.tls_versions_off = TlsVersion::ALL.to_vec();
        assert!(matches!(send(&http(), &order), Err(SendError::Tls(_))));
    }

    #[test]
    fn the_chosen_ciphers_are_the_only_ones() {
        let server = Server::tls(acceptor(Rules::default()), |_| ok(""));
        for cipher in [
            "ECDHE-RSA-AES128-GCM-SHA256",
            "ECDHE-RSA-CHACHA20-POLY1305",
            "TLS_CHACHA20_POLY1305_SHA256",
            "TLS_AES_128_GCM_SHA256",
        ] {
            let mut order = order("GET", server.tls_url("/"));
            order.settings.ciphers = vec![cipher.to_owned()];
            let answer = send(&http(), &order).unwrap();
            assert_eq!(answer.tls.unwrap().cipher, cipher);
        }
        for unknown in ["NO-SUCH-CIPHER", "TLS_NO_SUCH", "ALL:!aNULL"] {
            let mut order = order("GET", server.tls_url("/"));
            order.settings.ciphers = vec![unknown.to_owned()];
            let refused = send(&http(), &order);
            assert_eq!(
                refused,
                Err(SendError::Tls(format!("there is no cipher {unknown}")))
            );
        }
    }

    #[test]
    fn the_order_of_the_ciphers_is_ours_to_ask_and_the_servers_to_follow() {
        let two = ["ECDHE-RSA-AES128-GCM-SHA256", "ECDHE-RSA-AES256-GCM-SHA384"];
        let chosen = |prefers: SslOptions, ours: [&str; 2], server_cipher_order: bool| {
            let rules = Rules {
                off: prefers,
                ciphers: Some("ECDHE-RSA-AES256-GCM-SHA384:ECDHE-RSA-AES128-GCM-SHA256"),
                ..Rules::default()
            };
            let server = Server::tls(acceptor(rules), |_| ok(""));
            let mut order = order("GET", server.tls_url("/"));
            order.settings.ciphers = ours.map(str::to_owned).to_vec();
            order.settings.server_cipher_order = server_cipher_order;
            send(&http(), &order).unwrap().tls.unwrap().cipher
        };
        for ignored in [false, true] {
            assert_eq!(
                chosen(SslOptions::CIPHER_SERVER_PREFERENCE, two, ignored),
                two[1]
            );
        }
        let follows_us = SslOptions::empty();
        assert_eq!(chosen(follows_us, two, false), two[0]);
        assert_eq!(chosen(follows_us, two, true), two[0]);
        assert_eq!(chosen(follows_us, [two[1], two[0]], true), two[1]);
    }

    fn asking() -> Server {
        let rules = Rules {
            asks_for_a_certificate: true,
            ..Rules::default()
        };
        Server::tls(acceptor(rules), |_| ok("in"))
    }

    fn with_certificate(url: String, certificate: Certificate) -> SendOrder {
        let mut order = order("GET", url);
        order.settings.client_certificate = Some(certificate);
        order
    }

    #[test]
    fn a_server_that_asks_for_a_certificate_gets_it_from_pem_and_pfx() {
        let server = asking();
        let folder = tempfile::tempdir().unwrap();
        let refused = send(&http(), &order("GET", server.tls_url("/")));
        assert!(
            matches!(refused, Err(SendError::Tls(_) | SendError::ConnectionLost)),
            "{refused:?}"
        );
        for passphrase in [None, Some("made-up-words")] {
            let (certificate, key) = write_pem(folder.path(), passphrase);
            let order = with_certificate(
                server.tls_url("/"),
                Certificate::Pem {
                    certificate,
                    key,
                    passphrase: SecretValue::new(passphrase.unwrap_or_default()),
                },
            );
            assert_eq!(text(&send(&http(), &order).unwrap()), "in");
        }
        for file in [
            write_pfx(folder.path(), "made-up-words"),
            write_old_pfx(folder.path(), "made-up-words"),
        ] {
            let passphrase = SecretValue::new("made-up-words");
            let order =
                with_certificate(server.tls_url("/"), Certificate::Pfx { file, passphrase });
            assert_eq!(text(&send(&http(), &order).unwrap()), "in");
        }
    }

    #[test]
    fn a_wrong_passphrase_is_an_error_that_does_not_repeat_it() {
        let server = asking();
        let folder = tempfile::tempdir().unwrap();
        let (certificate, key) = write_pem(folder.path(), Some("made-up-words"));
        let file = write_pfx(folder.path(), "made-up-words");
        for passphrase in ["hunter2", ""] {
            let passphrase = SecretValue::new(passphrase);
            for certificate in [
                Certificate::Pem {
                    certificate: certificate.clone(),
                    key: key.clone(),
                    passphrase: passphrase.clone(),
                },
                Certificate::Pfx {
                    file: file.clone(),
                    passphrase,
                },
            ] {
                let error =
                    send(&http(), &with_certificate(server.tls_url("/"), certificate)).unwrap_err();
                assert!(matches!(error, SendError::BadCertificate(_)), "{error:?}");
                assert!(error.to_string().contains("passphrase"), "{error}");
                assert!(!format!("{error:?} {error}").contains("hunter2"));
            }
        }
    }

    #[test]
    fn a_certificate_file_that_is_missing_or_broken_says_so() {
        let server = asking();
        let folder = tempfile::tempdir().unwrap();
        let missing = folder.path().join("none.pfx");
        let broken = folder.path().join("broken.pfx");
        fs::write(&broken, "not a certificate").unwrap();
        let passphrase = SecretValue::new("");
        let of = |file: &std::path::Path| {
            let certificate = Certificate::Pfx {
                file: file.to_owned(),
                passphrase: passphrase.clone(),
            };
            send(&http(), &with_certificate(server.tls_url("/"), certificate)).unwrap_err()
        };
        let kind = std::io::ErrorKind::NotFound;
        assert_eq!(
            of(&missing),
            SendError::Unreadable {
                path: missing.clone(),
                kind
            }
        );
        assert!(matches!(of(&broken), SendError::BadCertificate(_)));
    }
}

mod redirects {
    use super::*;

    fn redirecting(
        status: &'static str,
        to: impl Fn() -> String + Send + Sync + 'static,
    ) -> Server {
        Server::start(move |seen| {
            if seen.line.contains(" /from") {
                answer(status, &[("Location", &to())], "moved")
            } else {
                ok("arrived")
            }
        })
    }

    fn posted(server: &Server, change: impl FnOnce(&mut SendOrder)) -> (Answer, String, String) {
        let mut order = text_order("POST", server.url("/from"), "hello");
        change(&mut order);
        let answer = send(&http(), &order).unwrap();
        let last = server.seen().pop().unwrap();
        (answer, last.line.clone(), last.text())
    }

    #[test]
    fn the_method_becomes_get_after_301_302_and_303_only() {
        for (status, line, body) in [
            ("301 Moved Permanently", "GET /to HTTP/1.1", ""),
            ("302 Found", "GET /to HTTP/1.1", ""),
            ("303 See Other", "GET /to HTTP/1.1", ""),
            ("307 Temporary Redirect", "POST /to HTTP/1.1", "hello"),
            ("308 Permanent Redirect", "POST /to HTTP/1.1", "hello"),
        ] {
            let server = redirecting(status, || "/to".to_owned());
            let (answer, seen_line, seen_body) = posted(&server, |_| {});
            assert_eq!(
                (seen_line.as_str(), seen_body.as_str()),
                (line, body),
                "{status}"
            );
            assert_eq!(text(&answer), "arrived");
            let hop = &answer.hops[0];
            assert_eq!(
                (answer.hops.len(), hop.status),
                (1, status[..3].parse().unwrap())
            );
            assert_eq!(
                (hop.sent.method.as_str(), hop.sent.url.clone()),
                ("POST", server.url("/from"))
            );
            assert_eq!(answer.sent.url, server.url("/to"));
            let last = server.seen().pop().unwrap();
            assert_eq!(last.header("Content-Type").is_some(), !body.is_empty());
        }
    }

    #[test]
    fn keep_method_keeps_the_method_and_the_body() {
        let server = redirecting("302 Found", || "/to".to_owned());
        let (_, line, body) = posted(&server, |order| order.settings.keep_method = true);
        assert_eq!(
            (line.as_str(), body.as_str()),
            ("POST /to HTTP/1.1", "hello")
        );
    }

    #[test]
    fn head_stays_head() {
        let server = redirecting("303 See Other", || "/to".to_owned());
        send(&http(), &order("HEAD", server.url("/from"))).unwrap();
        assert_eq!(server.seen()[1].line, "HEAD /to HTTP/1.1");
    }

    #[test]
    fn a_redirect_is_the_answer_when_nothing_follows_it() {
        let server = redirecting("302 Found", || "/to".to_owned());
        let (answer, ..) = posted(&server, |order| order.settings.follow_redirects = false);
        assert_eq!((answer.status, text(&answer).as_str()), (302, "moved"));
        assert_eq!(server.seen().len(), 1);
        let server = redirecting("302 Found", || "myapp://signed-in".to_owned());
        assert_eq!(posted(&server, |_| {}).0.status, 302);
    }

    #[test]
    fn a_redirect_that_names_no_place_is_the_answer() {
        for nowhere in ["", "  ", "#part"] {
            for status in ["307 Temporary Redirect", "302 Found"] {
                let server = redirecting(status, || nowhere.to_owned());
                let (answer, ..) = posted(&server, |_| {});
                let expected = status[..3].parse().unwrap();
                assert_eq!((answer.status, text(&answer).as_str()), (expected, "moved"));
                assert_eq!(server.seen().len(), 1, "{nowhere:?}");
            }
        }
        let server = redirecting("307 Temporary Redirect", || "\r\nLocation: /to".to_owned());
        assert_eq!(text(&posted(&server, |_| {}).0), "arrived");
    }

    #[test]
    fn the_number_of_redirects_has_an_end() {
        let server = redirecting("302 Found", || "/from".to_owned());
        let mut order = order("GET", server.url("/from"));
        order.settings.most_redirects = 3;
        assert_eq!(send(&http(), &order), Err(SendError::TooManyRedirects(3)));
        assert_eq!(server.seen().len(), 4);
    }

    fn with_secrets(order: &mut SendOrder) {
        order.headers = pairs(&[
            ("Authorization", "Bearer made-up"),
            ("Cookie", "sid=made-up"),
            ("X-Other", "stays"),
        ]);
    }

    #[test]
    fn credentials_stay_at_home_unless_the_settings_say_otherwise() {
        for (sends_on, expected) in [(false, None), (true, Some("Bearer made-up"))] {
            let other = Arc::new(Server::start(|_| ok("other")));
            let place = other.url("/to");
            let server = redirecting("307 Temporary Redirect", move || place.clone());
            posted(&server, |order| {
                with_secrets(order);
                order.settings.send_auth_to_other_hosts = sends_on;
            });
            let seen = other.only();
            assert_eq!(seen.header("Authorization"), expected);
            assert_eq!(seen.header("Cookie").is_some(), sends_on);
            assert_eq!(seen.header("X-Other"), Some("stays"));
            assert_eq!(
                seen.header("Host"),
                Some(other.address.to_string().as_str())
            );
        }
        let server = redirecting("307 Temporary Redirect", || "/to".to_owned());
        posted(&server, with_secrets);
        assert_eq!(
            server.seen()[1].header("Authorization"),
            Some("Bearer made-up")
        );
    }

    #[test]
    fn a_private_body_goes_to_another_origin_only_when_the_settings_say_so() {
        let ask = |status: &'static str, change: fn(&mut SendOrder)| {
            let other = Arc::new(Server::start(|_| ok("other")));
            let place = other.url("/to");
            let server = redirecting(status, move || place.clone());
            let mut order = text_order("POST", server.url("/from"), "made-up");
            order.is_payload_private = true;
            change(&mut order);
            let result = send(&http(), &order).map(|answer| answer.status);
            let bodies: Vec<String> = other.seen().iter().map(|seen| seen.text()).collect();
            (result, bodies, other.address.to_string())
        };
        type Change = fn(&mut SendOrder);
        let changes: [(&str, Change); 3] = [
            ("307 Temporary Redirect", |_| {}),
            ("308 Permanent Redirect", |_| {}),
            ("302 Found", |order| order.settings.keep_method = true),
        ];
        for (status, change) in changes {
            let (result, bodies, host) = ask(status, change);
            assert_eq!(result, Err(SendError::PrivatePayloadKept { host }));
            assert!(bodies.is_empty(), "{status}");
        }
        let sent = |body: &str| (Ok(200), vec![body.to_owned()]);
        let (result, bodies, _) = ask("302 Found", |_| {});
        assert_eq!((result, bodies), sent(""), "a GET has no body to protect");
        let (result, bodies, _) = ask("307 Temporary Redirect", |order| {
            order.settings.send_auth_to_other_hosts = true;
        });
        assert_eq!((result, bodies), sent("made-up"));
        let (result, bodies, _) = ask("307 Temporary Redirect", |order| {
            order.is_payload_private = false;
        });
        assert_eq!((result, bodies), sent("made-up"));

        let server = redirecting("307 Temporary Redirect", || "/to".to_owned());
        let (_, _, body) = posted(&server, |order| order.is_payload_private = true);
        assert_eq!(body, "hello", "the same origin gets it again");
    }

    #[test]
    fn a_typed_header_that_carries_a_secret_stays_at_home_too() {
        for sends_on in [false, true] {
            let other = Arc::new(Server::start(|_| ok("other")));
            let place = other.url("/to");
            let server = redirecting("307 Temporary Redirect", move || place.clone());
            posted(&server, |order| {
                order.headers = pairs(&[("X-Api-Key", "made-up"), ("X-Other", "stays")]);
                order.private_headers = vec!["x-api-key".to_owned()];
                order.settings.send_auth_to_other_hosts = sends_on;
            });
            assert_eq!(server.only().header("X-Api-Key"), Some("made-up"));
            let seen = other.only();
            assert_eq!(seen.header("X-Api-Key").is_some(), sends_on);
            assert_eq!(seen.header("X-Other"), Some("stays"));
        }
        let server = redirecting("307 Temporary Redirect", || "/to".to_owned());
        posted(&server, |order| {
            order.headers = pairs(&[("X-Api-Key", "made-up")]);
            order.private_headers = vec!["X-Api-Key".to_owned()];
        });
        assert_eq!(server.seen()[1].header("X-Api-Key"), Some("made-up"));
    }

    #[test]
    fn a_typed_host_never_goes_to_another_origin() {
        for sends_on in [false, true] {
            let other = Arc::new(Server::start(|_| ok("other")));
            let place = other.url("/to");
            let server = redirecting("307 Temporary Redirect", move || place.clone());
            posted(&server, |order| {
                order.headers = pairs(&[("Host", "typed.test")]);
                order.settings.send_auth_to_other_hosts = sends_on;
            });
            assert_eq!(server.only().header("Host"), Some("typed.test"));
            let address = other.address.to_string();
            assert_eq!(other.only().header("Host"), Some(address.as_str()));
        }
    }

    #[test]
    fn a_redirect_is_followed_although_its_body_never_ends() {
        let other = Server::start(|_| ok("arrived"));
        let place = other.url("/to");
        let address = listen(move |mut stream, index| {
            read_request(&mut stream, &mut Vec::new(), index).unwrap();
            let head = format!("HTTP/1.1 302 Found\r\nLocation: {place}\r\n\r\n");
            stream.write_all(head.as_bytes()).unwrap();
            let _ = stream.read(&mut [0; 1]);
        });
        let started = Instant::now();
        let answer = send(&http(), &order("GET", format!("http://{address}/"))).unwrap();
        assert_eq!((text(&answer).as_str(), answer.hops.len()), ("arrived", 1));
        assert!(started.elapsed() < Duration::from_secs(1));
    }

    #[test]
    fn a_step_from_https_to_http_loses_the_credentials_and_the_referer() {
        let plain = Arc::new(Server::start(|_| ok("plain")));
        let place = plain.url("/to");
        let server = Server::tls(acceptor(Rules::default()), move |_| {
            answer("302 Found", &[("Location", &place)], "")
        });
        let mut order = order("GET", server.tls_url("/from"));
        with_secrets(&mut order);
        send(&http(), &order).unwrap();
        let seen = plain.only();
        assert_eq!(
            (seen.header("Authorization"), seen.header("Referer")),
            (None, None)
        );
    }

    #[test]
    fn a_client_certificate_stays_with_the_first_server() {
        let rules = || Rules {
            asks_for_a_certificate: true,
            ..Rules::default()
        };
        for sends_on in [false, true] {
            let other = Arc::new(Server::tls(acceptor(rules()), |_| ok("other")));
            let place = other.tls_url("/to");
            let server = Server::tls(acceptor(rules()), move |_| {
                answer("302 Found", &[("Location", &place)], "")
            });
            let folder = tempfile::tempdir().unwrap();
            let (certificate, key) = write_pem(folder.path(), None);
            let mut order = order("GET", server.tls_url("/from"));
            order.settings.send_auth_to_other_hosts = sends_on;
            order.settings.client_certificate = Some(Certificate::Pem {
                certificate,
                key,
                passphrase: SecretValue::new(""),
            });
            assert_eq!(send(&http(), &order).is_ok(), sends_on);
            assert_eq!(other.seen().len(), usize::from(sends_on));
        }
    }

    #[test]
    fn the_referer_names_the_page_to_its_own_server_and_only_the_server_to_others() {
        let server = redirecting("302 Found", || "/to".to_owned());
        posted(&server, |_| {});
        assert_eq!(
            server.seen()[1].header("Referer"),
            Some(server.url("/from").as_str())
        );
        posted(&server, |order| {
            order.settings.drop_referer = true;
            order.headers = pairs(&[("Referer", "http://typed.test/")]);
        });
        let seen = server.seen();
        assert_eq!(seen[2].header("Referer"), Some("http://typed.test/"));
        assert_eq!(seen[3].header("Referer"), None);
        let other = Arc::new(Server::start(|_| ok("")));
        let place = other.url("/to");
        let server = redirecting("302 Found", move || place.clone());
        posted(&server, |order| order.url.push_str("?token=made-up"));
        assert_eq!(
            other.only().header("Referer"),
            Some(server.url("/").as_str())
        );
    }
}

#[derive(Debug, Default)]
struct Jar {
    asked: Mutex<Vec<String>>,
    taken: Mutex<Vec<(String, Vec<String>)>>,
}

impl CookieJar for Jar {
    fn header_for(&self, url: &str) -> Option<SecretValue> {
        self.asked.lock().unwrap().push(url.to_owned());
        let taken = self.taken.lock().unwrap();
        let last = taken.last()?;
        Some(SecretValue::new(last.1.join("; ")))
    }

    fn take(&self, url: &str, set_cookie: &[String]) {
        self.taken
            .lock()
            .unwrap()
            .push((url.to_owned(), set_cookie.to_vec()));
    }
}

#[test]
fn cookies_are_asked_for_and_given_back_at_each_hop() {
    let server = Server::start(|seen| {
        if seen.line.contains("/from") {
            let headers = [
                ("Location", "/to"),
                ("Set-Cookie", "a=1"),
                ("Set-Cookie", "b=2"),
            ];
            answer("302 Found", &headers, "")
        } else {
            ok("")
        }
    });
    let jar = Arc::new(Jar::default());
    let mut order = order("GET", server.url("/from"));
    order.cookies = Some(jar.clone());
    let http = http();
    send(&http, &order).unwrap();
    let (from, to) = (server.url("/from"), server.url("/to"));
    assert_eq!(*jar.asked.lock().unwrap(), [from.clone(), to]);
    let taken = vec![(from, vec!["a=1".to_owned(), "b=2".to_owned()])];
    assert_eq!(*jar.taken.lock().unwrap(), taken);
    let seen = server.seen();
    assert_eq!(
        (seen[0].header("Cookie"), seen[1].header("Cookie")),
        (None, Some("a=1; b=2"))
    );
    order.added_headers_off = vec!["Cookie".to_owned()];
    send(&http, &order).unwrap();
    assert!(
        server.seen()[2..]
            .iter()
            .all(|seen| seen.header("Cookie").is_none())
    );
    order.added_headers_off.clear();
    order.headers = pairs(&[("cookie", "typed=1")]);
    send(&http, &order).unwrap();
    assert_eq!(server.seen()[5].header("Cookie"), Some("typed=1"));
}

mod proxies {
    use super::*;

    fn custom(url: String) -> Proxy {
        Proxy::Custom {
            url,
            username: "ann".to_owned(),
            password: SecretValue::new("hunter2"),
            bypass: Vec::new(),
        }
    }

    const LOGIN: &str = "Basic YW5uOmh1bnRlcjI=";

    fn tunnel(verdict: &'static str) -> (std::net::SocketAddr, Arc<Mutex<Vec<String>>>) {
        let heads = Arc::new(Mutex::new(Vec::new()));
        let kept = Arc::clone(&heads);
        let address = listen(move |mut stream, index| {
            let mut buffer = Vec::new();
            let Some(seen) = read_request(&mut stream, &mut buffer, index) else {
                return;
            };
            kept.lock().unwrap().push(seen.head.clone());
            stream
                .write_all(format!("HTTP/1.1 {verdict}\r\n\r\n").as_bytes())
                .unwrap();
            if !verdict.starts_with("200") {
                return;
            }
            let place = seen.line.split(' ').nth(1).unwrap().to_owned();
            pipe(stream, &place);
        });
        (address, heads)
    }

    fn pipe(client: std::net::TcpStream, place: &str) {
        let server = std::net::TcpStream::connect(place).unwrap();
        let (mut from_client, mut to_server) =
            (client.try_clone().unwrap(), server.try_clone().unwrap());
        std::thread::spawn(move || {
            let _ = std::io::copy(&mut from_client, &mut to_server);
            let _ = to_server.shutdown(std::net::Shutdown::Write);
        });
        let (mut from_server, mut to_client) = (server, client);
        let _ = std::io::copy(&mut from_server, &mut to_client);
        let _ = to_client.shutdown(std::net::Shutdown::Write);
    }

    #[test]
    fn http_goes_to_the_proxy_with_the_whole_url_and_the_login() {
        let proxy = Server::start(|_| ok("from the proxy"));
        let mut order = order("GET", "http://api.test:81/x?y=1");
        order.settings.proxy = custom(proxy.url(""));
        let answer = send(&http(), &order).unwrap();
        let seen = proxy.only();
        assert_eq!(seen.line, "GET http://api.test:81/x?y=1 HTTP/1.1");
        assert_eq!(seen.header("Host"), Some("api.test:81"));
        assert_eq!(seen.header("Proxy-Authorization"), Some(LOGIN));
        assert_eq!(header_of(&answer.sent.headers, "Proxy-Authorization"), None);
    }

    #[test]
    fn https_goes_through_a_tunnel_that_never_sees_the_request() {
        let server = Server::tls(acceptor(Rules::default()), |_| ok("secret"));
        let (proxy, heads) = tunnel("200 Connection established");
        let mut order = order("GET", server.tls_url("/x"));
        order.settings.proxy = custom(format!("http://{proxy}"));
        assert_eq!(text(&send(&http(), &order).unwrap()), "secret");
        let place = format!("localhost:{}", server.address.port());
        let expected = format!(
            "CONNECT {place} HTTP/1.1\r\nHost: {place}\r\nProxy-Authorization: {LOGIN}\r\n\r\n"
        );
        assert_eq!(*heads.lock().unwrap(), [expected]);
        assert_eq!(server.only().header("Proxy-Authorization"), None);
    }

    #[test]
    fn a_host_that_no_certificate_can_name_is_an_error_with_a_reason() {
        let proxy = listen(|mut stream, index| {
            read_request(&mut stream, &mut Vec::new(), index).unwrap();
            stream.write_all(b"HTTP/1.1 200 OK\r\n\r\n").unwrap();
            let _ = stream.read(&mut [0; 1]);
        });
        for host in ["a.test..", "a..test"] {
            let mut order = order("GET", format!("https://{host}/"));
            order.settings.proxy = custom(format!("http://{proxy}"));
            assert_eq!(
                send(&http(), &order),
                Err(SendError::Tls(
                    "no certificate can name this host".to_owned()
                )),
                "{host}"
            );
        }
    }

    #[test]
    fn a_proxy_can_be_reached_over_https_when_its_name_is_right() {
        for (identity, is_right) in [(&*certificates::LOCALHOST, true), (&*ELSEWHERE, false)] {
            let rules = Rules {
                identity,
                ..Rules::default()
            };
            let proxy = Server::tls(acceptor(rules), |_| ok("from the proxy"));
            let mut order = order("GET", "http://api.test/x");
            order.settings.proxy = custom(proxy.tls_url(""));
            let answer = send(&http(), &order);
            assert_eq!(answer.is_ok(), is_right, "{answer:?}");
            assert_eq!(proxy.seen().len(), usize::from(is_right));
        }
    }

    #[test]
    fn a_proxy_over_https_is_checked_although_the_request_does_not_check() {
        let rules = Rules {
            identity: &ELSEWHERE,
            ..Rules::default()
        };
        let proxy = Server::tls(acceptor(rules), |_| ok("from the proxy"));
        let mut order = order("GET", "http://api.test/x");
        order.settings.proxy = custom(proxy.tls_url(""));
        order.settings.verify_tls = false;
        let refused = send(&http(), &order);
        assert!(
            matches!(refused, Err(SendError::NotTrusted(_))),
            "{refused:?}"
        );
        assert!(proxy.seen().is_empty());
    }

    #[test]
    fn a_proxy_that_refuses_is_named_without_its_login() {
        let (proxy, _) = tunnel("407 Proxy Authentication Required");
        let mut order = order("GET", "https://api.test/");
        order.settings.proxy = custom(format!("http://{proxy}"));
        let refused = SendError::ProxyRefused {
            proxy: proxy.to_string(),
            reason: "407 Proxy Authentication Required".to_owned(),
        };
        assert_eq!(send(&http(), &order), Err(refused));
        order.settings.proxy = custom(format!("http://{}", *NOTHING_LISTENS));
        let error = send(&http(), &order).unwrap_err();
        let kind = std::io::ErrorKind::ConnectionRefused;
        let address = NOTHING_LISTENS.to_string();
        assert_eq!(error, SendError::NotConnected { address, kind });
    }

    #[test]
    fn a_socks_proxy_gets_the_login_and_the_name_of_the_host() {
        let server = Arc::new(Server::start(|_| ok("through socks")));
        let port = server.address.port();
        let asked = Arc::new(Mutex::new(Vec::new()));
        let kept = Arc::clone(&asked);
        let proxy = listen(move |mut stream, _| {
            let mut read = |size: usize| {
                let mut bytes = vec![0; size];
                stream.read_exact(&mut bytes).unwrap();
                bytes
            };
            assert_eq!(read(4), [5, 2, 0, 2]);
            stream.write_all(&[5, 2]).unwrap();
            let mut login = vec![0; 13];
            stream.read_exact(&mut login).unwrap();
            assert_eq!(login, b"\x01\x03ann\x07hunter2");
            stream.write_all(&[1, 0]).unwrap();
            let mut order = vec![0; 5 + 8 + 2];
            stream.read_exact(&mut order).unwrap();
            kept.lock().unwrap().push(order);
            stream.write_all(&[5, 0, 0, 1, 0, 0, 0, 0, 0, 0]).unwrap();
            pipe(stream, &format!("127.0.0.1:{port}"));
        });
        let mut order = order("GET", "http://api.test:82/");
        order.settings.proxy = custom(format!("socks5://{proxy}"));
        assert_eq!(text(&send(&http(), &order).unwrap()), "through socks");
        assert_eq!(
            *asked.lock().unwrap(),
            [b"\x05\x01\x00\x03\x08api.test\x00\x52".to_vec()]
        );
        assert_eq!(server.only().line, "GET / HTTP/1.1");
    }

    #[test]
    fn a_host_on_the_bypass_list_goes_direct() {
        let server = Server::start(|_| ok("direct"));
        let mut order = order("GET", server.url("/"));
        order.settings.proxy = Proxy::Custom {
            url: format!("http://{}", *NOTHING_LISTENS),
            username: String::new(),
            password: SecretValue::new(""),
            bypass: vec!["127.0.0.0/8".to_owned()],
        };
        assert_eq!(text(&send(&http(), &order).unwrap()), "direct");
    }

    #[test]
    fn the_system_proxy_is_used_except_for_this_machine_and_when_it_is_off() {
        let proxy = Server::start(|_| ok("proxy"));
        let server = Server::start(|_| ok("direct"));
        let proxies = SystemProxies {
            http: Some(proxy.address.to_string()),
            ..SystemProxies::default()
        };
        let http = http_with(proxies);
        let mut far = order("GET", "http://api.test/");
        far.settings.proxy = Proxy::System;
        assert_eq!(text(&send(&http, &far).unwrap()), "proxy");
        let mut near = order("GET", server.url("/"));
        near.settings.proxy = Proxy::System;
        assert_eq!(text(&send(&http, &near).unwrap()), "direct");
        let nowhere = format!("{}.test", "a".repeat(64));
        far.url = format!("http://{nowhere}/");
        far.settings.proxy = Proxy::Off;
        let missing = SendError::HostNotFound(nowhere);
        assert_eq!(send(&http, &far), Err(missing));
    }
}

mod reading {
    use super::*;

    fn read_both(answer: &'static [u8]) -> [Result<Answer, SendError>; 2] {
        [false, true].map(|strict_http| {
            let server = Server::start(move |_| answer.to_vec());
            let mut order = order("GET", server.url("/"));
            order.settings.strict_http = strict_http;
            send(&http(), &order)
        })
    }

    #[test]
    fn strict_reading_refuses_what_loose_reading_accepts() {
        let loose: [(&str, &'static [u8]); 9] = [
            ("a bare line feed", b"HTTP/1.1 200 OK\nContent-Length: 2\n\nhi"),
            ("a space before the colon", b"HTTP/1.1 200 OK\r\nContent-Length : 2\r\n\r\nhi"),
            ("a folded header", b"HTTP/1.1 200 OK\r\nX: a\r\n b\r\nContent-Length: 2\r\n\r\nhi"),
            ("a header without a colon", b"HTTP/1.1 200 OK\r\nnonsense\r\nContent-Length: 2\r\n\r\nhi"),
            ("two spaces in the status line", b"HTTP/1.1  200  OK\r\nContent-Length: 2\r\n\r\nhi"),
            ("a status above 599", b"HTTP/1.1 799 Odd\r\nContent-Length: 2\r\n\r\nhi"),
            ("an empty line first", b"\r\nHTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nhi"),
            ("a length twice", b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nContent-Length: 2\r\n\r\nhi"),
            (
                "a length and chunks, with a space after the size",
                b"HTTP/1.1 200 OK\r\nContent-Length: 9\r\nTransfer-Encoding: chunked\r\n\r\n2 \r\nhi\r\n0\r\n\r\n",
            ),
        ];
        for (what, bytes) in loose {
            let [loosely, strictly] = read_both(bytes);
            let loosely = loosely.unwrap_or_else(|error| panic!("{what}: {error:?}"));
            assert_eq!(text(&loosely), "hi", "{what}");
            assert!(
                matches!(strictly, Err(SendError::BadAnswer(_))),
                "{what}: {strictly:?}"
            );
        }
        let [folded, _] = read_both(b"HTTP/1.1 200 OK\r\nX: a\r\n b\r\nContent-Length: 0\r\n\r\n");
        assert_eq!(header_of(&folded.unwrap().headers, "X"), Some("a b"));
    }

    #[test]
    fn an_encoding_that_changes_nothing_leaves_the_length_in_charge() {
        for encoding in ["identity", "", "Identity, ,identity", " , "] {
            let server =
                Server::start(move |_| answer("200 OK", &[("Transfer-Encoding", encoding)], "hi"));
            let http = http();
            let mut order = order("GET", server.url("/"));
            for _ in 0..2 {
                assert_eq!(text(&send(&http, &order).unwrap()), "hi", "{encoding:?}");
            }
            let used: Vec<usize> = server.seen().iter().map(|seen| seen.connection).collect();
            assert_eq!(
                used,
                [0, 1],
                "a connection with two framings is not lent again"
            );
            order.settings.strict_http = true;
            let strictly = send(&http, &order);
            assert!(
                matches!(strictly, Err(SendError::BadAnswer(_))),
                "{strictly:?}"
            );
        }
    }

    #[test]
    fn chunks_decide_where_the_body_ends_whatever_stands_beside_them() {
        for encoding in ["identity, chunked", "chunked, identity", "chunked,"] {
            let server = Server::start(move |_| {
                format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: 40\r\nTransfer-Encoding: {encoding}\r\n\r\n\
                     2\r\nhi\r\n0\r\n\r\n"
                )
                .into_bytes()
            });
            let http = http();
            for _ in 0..2 {
                let answer = send(&http, &order("GET", server.url("/"))).unwrap();
                assert_eq!(text(&answer), "hi", "{encoding:?}");
            }
            assert_eq!(server.seen()[1].connection, 1);
        }
    }

    #[test]
    fn a_secure_connection_that_just_ends_is_complete_only_when_reading_loosely() {
        let acceptor = acceptor(Rules::default());
        let address = listen(move |stream, index| {
            let Ok(mut stream) = acceptor.accept(stream) else {
                return;
            };
            if read_request(&mut stream, &mut Vec::new(), index).is_some() {
                stream.write_all(b"HTTP/1.1 200 OK\r\n\r\nhi").unwrap();
            }
        });
        let mut order = order("GET", format!("https://{address}/"));
        let answer = send(&http(), &order).unwrap();
        assert_eq!(
            (text(&answer).as_str(), answer.is_maybe_incomplete),
            ("hi", true)
        );
        order.settings.strict_http = true;
        assert_eq!(send(&http(), &order), Err(SendError::ConnectionLost));
    }

    #[test]
    fn an_answer_with_a_known_end_is_complete() {
        for (head, says_goodbye) in [("", true), ("Content-Length: 2\r\n", false)] {
            let acceptor = acceptor(Rules::default());
            let address = listen(move |stream, index| {
                let mut stream = acceptor.accept(stream).unwrap();
                read_request(&mut stream, &mut Vec::new(), index).unwrap();
                let answer = format!("HTTP/1.1 200 OK\r\n{head}\r\nhi");
                stream.write_all(answer.as_bytes()).unwrap();
                if says_goodbye {
                    stream.shutdown().unwrap();
                }
            });
            for strict_http in [false, true] {
                let mut order = order("GET", format!("https://{address}/"));
                order.settings.strict_http = strict_http;
                let answer = send(&http(), &order).unwrap();
                assert_eq!(
                    (text(&answer).as_str(), answer.is_maybe_incomplete),
                    ("hi", false)
                );
            }
        }
    }

    #[test]
    fn both_ways_refuse_what_nobody_can_read() {
        let hopeless: [&'static [u8]; 4] = [
            b"SMTP ready\r\n\r\n",
            b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nContent-Length: 3\r\n\r\nhi",
            b"HTTP/1.1 200 OK\r\nContent-Length: two\r\n\r\nhi",
            b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\nzz\r\nhi\r\n0\r\n\r\n",
        ];
        for bytes in hopeless {
            for read in read_both(bytes) {
                assert!(matches!(read, Err(SendError::BadAnswer(_))), "{read:?}");
            }
        }
    }

    #[test]
    fn a_plain_answer_is_the_same_both_ways() {
        let bytes = b"HTTP/1.1 404 Not Here\r\nX-A: 1\r\nB: 2\r\nx-a: \xE0\xB8\x81\r\nContent-Length: 2\r\n\r\nhi";
        for read in read_both(bytes) {
            let read = read.unwrap();
            assert_eq!((read.status, read.reason.as_str()), (404, "Not Here"));
            let expected = pairs(&[
                ("X-A", "1"),
                ("B", "2"),
                ("x-a", "ก"),
                ("Content-Length", "2"),
            ]);
            assert_eq!(read.headers, expected);
        }
    }
}

mod connections {
    use super::*;

    #[test]
    fn a_connection_is_used_again_when_the_settings_are_equal() {
        let server = Server::tls(acceptor(Rules::default()), |_| ok("again"));
        let http = http();
        let mut order = order("GET", server.tls_url("/"));
        let first = send(&http, &order).unwrap();
        assert!(first.timings.connect.is_some() && first.timings.tls.is_some());
        assert!(first.timings.total >= first.timings.first_byte);
        let second = send(&http, &order).unwrap();
        assert_eq!((second.timings.connect, second.timings.tls), (None, None));
        assert_eq!((second.tls, second.remote), (first.tls, first.remote));
        order.settings.tls_versions_off.push(TlsVersion::V1_3);
        send(&http, &order).unwrap();
        let used: Vec<usize> = server.seen().iter().map(|seen| seen.connection).collect();
        assert_eq!(used, [0, 0, 1]);
    }

    #[test]
    fn a_server_that_says_close_gets_a_new_connection() {
        let server = Server::start(|_| answer("200 OK", &[("Connection", "close")], ""));
        let http = http();
        for _ in 0..2 {
            send(&http, &order("POST", server.url("/"))).unwrap();
        }
        assert_eq!(server.seen()[1].connection, 1);
    }

    fn drops_the_second_request() -> Server {
        let count = AtomicUsize::new(0);
        Server::start(move |_| {
            if count.fetch_add(1, Ordering::SeqCst) == 1 {
                Vec::new()
            } else {
                ok("fine")
            }
        })
    }

    #[test]
    fn a_get_on_a_used_connection_that_closes_is_sent_once_more() {
        let server = drops_the_second_request();
        let http = http();
        let get = order("GET", server.url("/"));
        send(&http, &get).unwrap();
        assert_eq!(text(&send(&http, &get).unwrap()), "fine");
        let used: Vec<usize> = server.seen().iter().map(|seen| seen.connection).collect();
        assert_eq!(used, [0, 0, 1]);
    }

    #[test]
    fn a_post_that_may_have_arrived_is_never_sent_twice() {
        let server = drops_the_second_request();
        let http = http();
        send(&http, &order("GET", server.url("/"))).unwrap();
        let lost = send(&http, &text_order("POST", server.url("/"), "pay"));
        assert_eq!(lost, Err(SendError::ConnectionLost));
        assert_eq!(server.seen().len(), 2);
    }

    fn over_http_2(server: &H2Server, method: &str) -> SendOrder {
        let mut order = text_order(method, server.url("/"), "pay");
        order.settings.http = HttpChoice::Http2;
        order
    }

    #[test]
    fn a_stream_that_http_2_refuses_was_not_read_and_is_sent_once_more() {
        let count = Arc::new(AtomicUsize::new(0));
        let echo = echo();
        let asked = Arc::clone(&count);
        let server = H2Server::start(
            None,
            Arc::new(move |request, mut respond| {
                if asked.fetch_add(1, Ordering::SeqCst) == 1 {
                    respond.send_reset(h2::Reason::REFUSED_STREAM);
                    return Box::pin(async {});
                }
                echo(request, respond)
            }),
        );
        let http = http();
        for _ in 0..2 {
            let answer = send(&http, &over_http_2(&server, "POST")).unwrap();
            assert!(text(&answer).ends_with("\n\npay"));
        }
        assert_eq!((count.load(Ordering::SeqCst), server.connections()), (3, 2));
    }

    #[test]
    fn a_stream_that_breaks_after_it_was_read_is_not_sent_again() {
        let count = Arc::new(AtomicUsize::new(0));
        let echo = echo();
        let asked = Arc::clone(&count);
        let server = H2Server::start(
            None,
            Arc::new(move |request, mut respond| {
                if asked.fetch_add(1, Ordering::SeqCst) == 1 {
                    respond.send_reset(h2::Reason::INTERNAL_ERROR);
                    return Box::pin(async {});
                }
                echo(request, respond)
            }),
        );
        let http = http();
        send(&http, &over_http_2(&server, "GET")).unwrap();
        let broken = send(&http, &over_http_2(&server, "GET"));
        assert!(matches!(broken, Err(SendError::BadAnswer(_))), "{broken:?}");
        send(&http, &over_http_2(&server, "GET")).unwrap();
        assert_eq!((count.load(Ordering::SeqCst), server.connections()), (3, 1));
    }

    #[test]
    fn a_new_connection_that_closes_is_not_tried_again() {
        let server = Server::start(|_| Vec::new());
        assert_eq!(
            send(&http(), &order("GET", server.url("/"))),
            Err(SendError::ConnectionLost)
        );
        assert_eq!(server.seen().len(), 1);
    }

    #[test]
    fn a_server_that_is_not_there_is_named() {
        let url = format!("http://{}/", *NOTHING_LISTENS);
        let expected = SendError::NotConnected {
            address: NOTHING_LISTENS.to_string(),
            kind: std::io::ErrorKind::ConnectionRefused,
        };
        assert_eq!(send(&http(), &order("GET", url)), Err(expected));
    }
}

#[test]
fn an_empty_payload_sends_no_body_and_a_post_says_so() {
    let server = Server::start(|_| ok(""));
    let http = http();
    send(&http, &order("GET", server.url("/"))).unwrap();
    let mut post = order("POST", server.url("/"));
    post.payload = Payload::Empty;
    post.settings.timeout = Some(Duration::from_secs(10));
    send(&http, &post).unwrap();
    let seen = server.seen();
    assert_eq!(seen[0].header("Content-Length"), None);
    assert_eq!(seen[1].header("Content-Length"), Some("0"));
}
