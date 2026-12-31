#![expect(clippy::unwrap_used, reason = "a failed step of a test should stop it")]

mod common;

use std::sync::{Arc, mpsc};
use std::thread;
use std::time::Duration;

use bytes::Bytes;
use common::certificates::{HTTP_1, HTTP_2, Rules, acceptor};
use common::h2_server::{H2Server, echo};
use common::relay::Relay;
use common::{LONGEST_WAIT, Server, http, ok, order, send};
use http::Response;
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

#[test]
fn a_server_that_requires_http_1_gets_it_when_the_choice_is_automatic() {
    let tls = |protocols| {
        acceptor(Rules {
            protocols,
            ..Rules::default()
        })
    };
    let refusing = H2Server::start(
        Some(tls(HTTP_2)),
        Arc::new(|_, mut respond| {
            respond.send_reset(h2::Reason::HTTP_1_1_REQUIRED);
            Box::pin(async {})
        }),
    );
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
