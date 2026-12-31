#![expect(clippy::unwrap_used, reason = "a failed step of a test should stop it")]

mod common;

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, mpsc};
use std::thread;
use std::time::Duration;

use bytes::Bytes;
use common::certificates::{HTTP_1, HTTP_2, Rules, acceptor};
use common::h2_server::{H2Server, echo};
use common::relay::Relay;
use common::{LONGEST_WAIT, Server, answer, http, ok, order, send};
use http::Response;
use openssl::ssl::SslAcceptor;
use pirap_application::ports::{SendError, SendOrder, Sender as _, StopSwitch};
use pirap_domain::request::HttpChoice;

const BRIEF: Duration = Duration::from_millis(700);

fn over_http_2(relay: &Relay, path: &str) -> SendOrder {
    let mut order = order("GET", format!("http://{}{path}", relay.address));
    order.settings.http = HttpChoice::Http2;
    order
}

#[test]
fn a_dead_http_2_connection_is_not_lent_again_after_a_timeout() {
    let server = H2Server::start(None, echo());
    let to = server.address;
    let relay = Relay::to(move |_| to);
    let http = http();
    let mut order = over_http_2(&relay, "/");
    order.settings.timeout = Some(BRIEF);
    send(&http, &order).unwrap();
    relay.lose_everything_on_the_first_connection();
    assert_eq!(send(&http, &order), Err(SendError::TimedOut(BRIEF)));
    for _ in 0..3 {
        assert_eq!(send(&http, &order).unwrap().status, 200);
    }
    assert_eq!(relay.connections(), 2);
}

#[test]
fn a_dead_http_2_connection_is_not_lent_again_after_a_stop() {
    let server = H2Server::start(None, echo());
    let to = server.address;
    let relay = Relay::to(move |_| to);
    let http = http();
    let order = over_http_2(&relay, "/");
    send(&http, &order).unwrap();
    relay.lose_everything_on_the_first_connection();
    let stop = StopSwitch::default();
    thread::scope(|scope| {
        let sending = scope.spawn(|| http.send(&order, &stop));
        thread::sleep(BRIEF);
        stop.stop();
        assert_eq!(sending.join().unwrap(), Err(SendError::Stopped));
    });
    assert_eq!(send(&http, &order).unwrap().status, 200);
    assert_eq!(relay.connections(), 2);
}

#[test]
fn replacing_a_connection_leaves_the_answer_that_still_comes_on_it() {
    let (tell, arrived) = mpsc::channel();
    let go = Arc::new(tokio::sync::Notify::new());
    let waits = Arc::clone(&go);
    let server = H2Server::start(
        None,
        Arc::new(move |request, mut respond| {
            let (tell, waits) = (tell.clone(), Arc::clone(&waits));
            Box::pin(async move {
                let is_long = request.uri().path() == "/long";
                let mut stream = respond.send_response(Response::new(()), false).unwrap();
                if is_long {
                    tell.send(()).unwrap();
                    waits.notified().await;
                }
                stream.send_data(Bytes::from_static(b"end"), true).unwrap();
            })
        }),
    );
    let to = server.address;
    let relay = Relay::to(move |_| to);
    let http = http();
    send(&http, &over_http_2(&relay, "/first")).unwrap();
    thread::scope(|scope| {
        let long = scope.spawn(|| send(&http, &over_http_2(&relay, "/long")));
        arrived.recv_timeout(LONGEST_WAIT).unwrap();
        relay.lose_what_the_client_says_on_the_first_connection();
        let mut order = over_http_2(&relay, "/short");
        order.settings.timeout = Some(BRIEF);
        assert_eq!(send(&http, &order), Err(SendError::TimedOut(BRIEF)));
        assert_eq!(send(&http, &order).unwrap().body, b"end");
        assert_eq!(relay.connections(), 2);
        assert!(!long.is_finished());
        go.notify_one();
        assert_eq!(long.join().unwrap().unwrap().body, b"end");
    });
}

fn tls(protocols: &'static [u8]) -> SslAcceptor {
    acceptor(Rules {
        protocols,
        ..Rules::default()
    })
}

fn requires_http_1() -> H2Server {
    H2Server::start(
        Some(tls(HTTP_2)),
        Arc::new(|_, mut respond| {
            respond.send_reset(h2::Reason::HTTP_1_1_REQUIRED);
            Box::pin(async {})
        }),
    )
}

#[test]
fn a_server_that_requires_http_1_gets_it_when_the_choice_is_automatic() {
    let refusing = requires_http_1();
    let plain = Arc::new(Server::tls(tls(HTTP_1), |_| ok("over HTTP/1.1")));
    let (first, second) = (refusing.address, plain.address);
    let relay = Relay::to(move |index| if index == 0 { first } else { second });
    let url = format!("https://localhost:{}/", relay.address.port());
    let mut order = common::text_order("POST", url, "pay");
    let answer = send(&http(), &order).unwrap();
    assert_eq!(
        (answer.http.as_str(), answer.body.as_slice()),
        ("HTTP/1.1", &b"over HTTP/1.1"[..])
    );
    assert_eq!(plain.only().text(), "pay");
    order.settings.http = HttpChoice::Http2;
    order.url = refusing.tls_url("/");
    let refused = send(&http(), &order);
    assert!(
        matches!(refused, Err(SendError::BadAnswer(_))),
        "{refused:?}"
    );
}

#[test]
fn a_get_that_falls_back_to_a_used_http_1_connection_is_sent_once_more_when_that_closes() {
    for (method, arrives) in [("GET", true), ("POST", false)] {
        let refusing = requires_http_1();
        let count = AtomicUsize::new(0);
        let plain = Arc::new(Server::tls(tls(HTTP_1), move |_| {
            if count.fetch_add(1, Ordering::SeqCst) == 1 {
                Vec::new()
            } else {
                ok("fine")
            }
        }));
        let (first, second) = (plain.address, refusing.address);
        let relay = Relay::to(move |index| if index == 1 { second } else { first });
        let http = http();
        let url = format!("https://localhost:{}/", relay.address.port());
        let mut order = order(method, url);
        order.settings.http = HttpChoice::Http1;
        send(&http, &order).unwrap();
        order.settings.http = HttpChoice::Automatic;
        let answer = send(&http, &order);
        assert_eq!(answer.is_ok(), arrives, "{method}: {answer:?}");
        let used: Vec<usize> = plain.seen().iter().map(|seen| seen.connection).collect();
        assert_eq!(used, if arrives { vec![0, 0, 1] } else { vec![0, 0] });
    }
}

#[test]
fn only_the_server_that_requires_http_1_gets_it() {
    let other = H2Server::start(Some(tls(HTTP_2)), echo());
    let place = other.tls_url("/to");
    let refusing = requires_http_1();
    let plain = Arc::new(Server::tls(tls(HTTP_1), move |_| {
        answer("302 Found", &[("Location", &place)], "")
    }));
    let (first, second) = (refusing.address, plain.address);
    let relay = Relay::to(move |index| if index == 0 { first } else { second });
    let url = format!("https://localhost:{}/", relay.address.port());
    assert_eq!(send(&http(), &order("GET", url)).unwrap().http, "HTTP/2");
}

#[test]
fn a_request_does_not_wait_for_a_free_stream_of_a_busy_http_2_connection() {
    for answers_first in [true, false] {
        let (tell, arrived) = mpsc::channel();
        let go = Arc::new(tokio::sync::Notify::new());
        let waits = Arc::clone(&go);
        let server = H2Server::with_one_stream_at_a_time(Arc::new(move |request, mut respond| {
            let (tell, waits) = (tell.clone(), Arc::clone(&waits));
            Box::pin(async move {
                if request.uri().path() == "/long" {
                    tell.send(()).unwrap();
                    waits.notified().await;
                }
                respond.send_response(Response::new(()), true).unwrap();
            })
        }));
        let http = http();
        let over_2 = |path: &str| {
            let mut order = order("GET", server.url(path));
            order.settings.http = HttpChoice::Http2;
            order
        };
        if answers_first {
            send(&http, &over_2("/first")).unwrap();
        }
        thread::scope(|scope| {
            let long = scope.spawn(|| send(&http, &over_2("/long")));
            arrived.recv_timeout(LONGEST_WAIT).unwrap();
            let short: Vec<_> = (0..2).map(|_| send(&http, &over_2("/short"))).collect();
            let was_still_running = !long.is_finished();
            go.notify_one();
            assert!(short.iter().all(Result::is_ok), "{short:?}");
            assert!(was_still_running && long.join().unwrap().is_ok());
        });
        assert_eq!(server.connections(), 2);
    }
}

#[test]
fn http_2_tells_why_the_secure_connection_ended_like_http_1() {
    let [over_1, over_2] = [HTTP_1, HTTP_2].map(|protocols| {
        let rules = Rules {
            protocols,
            asks_for_a_certificate: true,
            ..Rules::default()
        };
        let server = H2Server::start(Some(acceptor(rules)), echo());
        send(&http(), &order("GET", server.tls_url("/")))
    });
    assert!(
        matches!(&over_1, Err(SendError::Tls(reason)) if reason.contains("certificate required")),
        "{over_1:?}"
    );
    assert_eq!(over_2, over_1);
}
