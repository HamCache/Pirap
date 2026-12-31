#![expect(clippy::unwrap_used, reason = "a failed step of a test should stop it")]

mod common;

use std::io::{Read, Write};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, Sender as Tell};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use bytes::Bytes;
use common::h2_server::{H2Server, Handler};
use common::{LONGEST_WAIT, eventually, http, listen, order, read_request, send};
use flate2::Compression;
use flate2::write::GzEncoder;
use http::Response;
use pirap_application::ports::{Payload, Proxy, SendError, SendOrder, Sender as _, StopSwitch};
use pirap_domain::SecretValue;
use pirap_domain::request::HttpChoice;
use pirap_net::Http;

const SOON: Duration = Duration::from_secs(1);

struct Stage {
    order: SendOrder,
    reached: Receiver<()>,
    left: Receiver<Instant>,
}

fn stage(play: impl Fn(&mut std::net::TcpStream) + Send + Sync + 'static) -> Stage {
    let (tell_reached, reached) = mpsc::channel();
    let (tell_left, left) = mpsc::channel();
    let address = listen(move |mut stream, _| {
        play(&mut stream);
        tell_reached.send(()).unwrap();
        let mut block = [0; 65536];
        while !matches!(stream.read(&mut block), Ok(0) | Err(_)) {}
        tell_left.send(Instant::now()).unwrap();
    });
    Stage {
        order: order("GET", format!("http://{address}/")),
        reached,
        left,
    }
}

fn stops_soon(http: &Http, stage: &Stage) {
    let stop = StopSwitch::default();
    thread::scope(|scope| {
        let order = &stage.order;
        let sending = scope.spawn(|| (http.send(order, &stop), Instant::now()));
        stage.reached.recv_timeout(LONGEST_WAIT).unwrap();
        let stopped = Instant::now();
        stop.stop();
        let (answer, returned) = sending.join().unwrap();
        assert_eq!(answer, Err(SendError::Stopped));
        assert!(
            returned - stopped < SOON,
            "returned after {:?}",
            returned - stopped
        );
        let left = stage.left.recv_timeout(LONGEST_WAIT).unwrap();
        assert!(
            left < stopped + SOON,
            "the server saw it after {:?}",
            left - stopped
        );
    });
}

fn times_out(http: &Http, stage: &mut Stage) {
    let limit = Duration::from_millis(300);
    stage.order.settings.timeout = Some(limit);
    let started = Instant::now();
    assert_eq!(send(http, &stage.order), Err(SendError::TimedOut(limit)));
    let taken = started.elapsed();
    assert!(taken >= limit && taken < limit + SOON, "{taken:?}");
    stage.left.recv_timeout(LONGEST_WAIT).unwrap();
}

fn each_way(make: impl Fn() -> Stage) {
    let http = http();
    stops_soon(&http, &make());
    times_out(&http, &mut make());
}

fn head(stream: &mut std::net::TcpStream) {
    read_request(stream, &mut Vec::new(), 0).unwrap();
}

#[test]
fn stopping_while_the_server_thinks_closes_the_connection() {
    each_way(|| stage(head));
}

#[test]
fn stopping_works_while_the_server_has_not_taken_the_connection() {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let listener = runtime.block_on(async {
        let socket = tokio::net::TcpSocket::new_v4().unwrap();
        socket.bind("127.0.0.1:0".parse().unwrap()).unwrap();
        socket.listen(1).unwrap()
    });
    let address = listener.local_addr().unwrap();
    let brief = Duration::from_millis(200);
    let mut waiting = Vec::new();
    while let Ok(stream) = std::net::TcpStream::connect_timeout(&address, brief) {
        waiting.push(stream);
        assert!(waiting.len() < 1000, "the queue never fills");
    }
    let http = http();
    let mut order = order("GET", format!("http://{address}/"));
    order.settings.timeout = Some(brief);
    let started = Instant::now();
    assert_eq!(send(&http, &order), Err(SendError::TimedOut(brief)));
    assert!(started.elapsed() < brief + SOON);
    order.settings.timeout = None;
    let stop = StopSwitch::default();
    thread::scope(|scope| {
        let sending = scope.spawn(|| http.send(&order, &stop));
        stop.stop();
        let stopped = Instant::now();
        assert_eq!(sending.join().unwrap(), Err(SendError::Stopped));
        assert!(stopped.elapsed() < SOON);
    });
}

#[test]
fn stopping_while_the_secure_connection_is_set_up_closes_it() {
    each_way(|| {
        let mut stage = stage(|_| {});
        stage.order.url = stage.order.url.replace("http://", "https://");
        stage
    });
}

#[test]
fn stopping_while_a_proxy_connects_closes_the_connection() {
    each_way(|| {
        let mut stage = stage(head);
        let url = std::mem::replace(&mut stage.order.url, "https://api.test/".to_owned());
        stage.order.settings.proxy = Proxy::Custom {
            url,
            username: String::new(),
            password: SecretValue::new(""),
            bypass: Vec::new(),
        };
        stage
    });
}

#[test]
fn stopping_an_upload_closes_the_connection() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("large");
    std::fs::File::create(&path)
        .unwrap()
        .set_len(1 << 40)
        .unwrap();
    each_way(|| {
        let mut stage = stage(|stream| {
            stream.read_exact(&mut [0; 100_000]).unwrap();
        });
        stage.order.method = "POST".to_owned();
        stage.order.payload = Payload::Attached(path.clone());
        stage
    });
}

#[test]
fn stopping_an_upload_that_the_server_does_not_read_ends_the_call() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("large");
    std::fs::File::create(&path)
        .unwrap()
        .set_len(1 << 40)
        .unwrap();
    let (tell, reached) = mpsc::channel();
    let kept = Mutex::new(Vec::new());
    let address = listen(move |stream, _| {
        kept.lock().unwrap().push(stream);
        tell.send(()).unwrap();
    });
    let mut order = order("POST", format!("http://{address}/"));
    order.payload = Payload::Attached(path);
    let (http, stop) = (http(), StopSwitch::default());
    thread::scope(|scope| {
        let sending = scope.spawn(|| http.send(&order, &stop));
        reached.recv_timeout(LONGEST_WAIT).unwrap();
        let stopped = Instant::now();
        stop.stop();
        assert_eq!(sending.join().unwrap(), Err(SendError::Stopped));
        assert!(stopped.elapsed() < SOON);
    });
}

#[test]
fn stopping_while_the_body_comes_closes_the_connection() {
    each_way(|| {
        stage(|stream| {
            head(stream);
            let start = b"HTTP/1.1 200 OK\r\nContent-Length: 100\r\n\r\nstart";
            stream.write_all(start).unwrap();
        })
    });
}

#[test]
fn stopping_works_while_a_huge_body_is_being_opened() {
    let mut encoder = GzEncoder::new(Vec::new(), Compression::fast());
    let block = vec![0; 1024 * 1024];
    for _ in 0..64 {
        encoder.write_all(&block).unwrap();
    }
    let member = encoder.finish().unwrap();
    let (tell, reached) = mpsc::channel();
    let address = listen(move |mut stream, _| {
        head(&mut stream);
        let start = b"HTTP/1.1 200 OK\r\nContent-Encoding: gzip\r\n\r\n";
        stream.write_all(start).unwrap();
        stream.write_all(&member).unwrap();
        tell.send(()).unwrap();
        while stream.write_all(&member).is_ok() {}
    });
    let order = order("GET", format!("http://{address}/"));
    let (http, stop) = (http(), StopSwitch::default());
    thread::scope(|scope| {
        let sending = scope.spawn(|| http.send(&order, &stop));
        reached.recv_timeout(LONGEST_WAIT).unwrap();
        let stopped = Instant::now();
        stop.stop();
        assert_eq!(sending.join().unwrap(), Err(SendError::Stopped));
        assert!(stopped.elapsed() < SOON, "{:?}", stopped.elapsed());
    });
}

fn opens_to_much_that_nobody_sees() -> Vec<u8> {
    const OPENED: usize = 256 * 1024 * 1024;
    let empty = zstd::bulk::compress(b"", 1).unwrap();
    let many = empty.repeat(OPENED / empty.len());
    zstd::bulk::compress(&many, 1).unwrap().repeat(64)
}

fn answers_with_hidden_work() -> (SendOrder, Receiver<()>) {
    let body = opens_to_much_that_nobody_sees();
    let (tell, reached) = mpsc::channel();
    let address = listen(move |mut stream, _| {
        head(&mut stream);
        let start = format!(
            "HTTP/1.1 200 OK\r\nContent-Encoding: gzip, zstd, zstd\r\nContent-Length: {}\r\n\r\n",
            body.len()
        );
        stream.write_all(start.as_bytes()).unwrap();
        tell.send(()).unwrap();
        let _ = stream.write_all(&body);
    });
    (order("GET", format!("http://{address}/")), reached)
}

#[test]
fn stopping_works_while_a_body_opens_to_bytes_that_nobody_sees() {
    let (order, reached) = answers_with_hidden_work();
    let (http, stop) = (http(), StopSwitch::default());
    thread::scope(|scope| {
        let sending = scope.spawn(|| http.send(&order, &stop));
        reached.recv_timeout(LONGEST_WAIT).unwrap();
        thread::sleep(Duration::from_millis(100));
        let stopped = Instant::now();
        stop.stop();
        assert_eq!(sending.join().unwrap(), Err(SendError::Stopped));
        assert!(stopped.elapsed() < SOON, "{:?}", stopped.elapsed());
    });
}

#[test]
fn a_timeout_works_while_a_body_opens_to_bytes_that_nobody_sees() {
    let (mut order, _reached) = answers_with_hidden_work();
    let limit = Duration::from_millis(300);
    order.settings.timeout = Some(limit);
    let started = Instant::now();
    assert_eq!(send(&http(), &order), Err(SendError::TimedOut(limit)));
    assert!(started.elapsed() < limit + SOON, "{:?}", started.elapsed());
}

#[test]
fn a_body_that_opens_to_bytes_that_nobody_sees_has_an_end() {
    let (mut order, _reached) = answers_with_hidden_work();
    order.settings.timeout = Some(Duration::from_secs(60));
    let refused = send(&http(), &order);
    let Err(SendError::BadAnswer(reason)) = refused else {
        panic!("{refused:?}");
    };
    assert!(reason.contains("too much"), "{reason}");
}

#[test]
fn a_switch_that_is_off_already_sends_nothing() {
    let asked = Arc::new(AtomicUsize::new(0));
    let counted = Arc::clone(&asked);
    let address = listen(move |_, _| {
        counted.fetch_add(1, Ordering::SeqCst);
    });
    let stop = StopSwitch::default();
    stop.stop();
    let order = order("GET", format!("http://{address}/"));
    assert_eq!(http().send(&order, &stop), Err(SendError::Stopped));
    assert_eq!(asked.load(Ordering::SeqCst), 0);
}

type Seen = (String, Option<h2::Reason>, Instant);

fn watched(tell: Tell<Seen>, go: Arc<tokio::sync::Notify>) -> Handler {
    Arc::new(move |request, mut respond| {
        let (tell, go) = (tell.clone(), Arc::clone(&go));
        Box::pin(async move {
            let path = request.uri().path().to_owned();
            let _ = tell.send((path.clone(), None, Instant::now()));
            let mut stream = match path.as_str() {
                "/silent" => {
                    let reason = std::future::poll_fn(|cx| respond.poll_reset(cx)).await;
                    let _ = tell.send((path, Some(reason.unwrap()), Instant::now()));
                    return;
                }
                _ => respond.send_response(Response::new(()), false).unwrap(),
            };
            stream
                .send_data(Bytes::from_static(b"start "), false)
                .unwrap();
            if path == "/half" {
                let reason = std::future::poll_fn(|cx| stream.poll_reset(cx)).await;
                let _ = tell.send((path, Some(reason.unwrap()), Instant::now()));
                return;
            }
            go.notified().await;
            stream.send_data(Bytes::from_static(b"end"), true).unwrap();
        })
    })
}

#[test]
fn stopping_over_http_2_ends_only_that_stream() {
    let (tell, seen) = mpsc::channel::<Seen>();
    let arrives = |path: &str| {
        let (arrived, reason, _) = seen.recv_timeout(LONGEST_WAIT).unwrap();
        assert_eq!((arrived.as_str(), reason), (path, None));
    };
    let go = Arc::new(tokio::sync::Notify::new());
    let server = H2Server::start(None, watched(tell, Arc::clone(&go)));
    let over_2 = |path: &str| {
        let mut order = order("GET", server.url(path));
        order.settings.http = HttpChoice::Http2;
        order
    };
    let http = http();
    go.notify_one();
    send(&http, &over_2("/first")).unwrap();
    arrives("/first");
    thread::scope(|scope| {
        let other = scope.spawn(|| send(&http, &over_2("/other")));
        arrives("/other");
        for path in ["/silent", "/half"] {
            let stop = StopSwitch::default();
            let sending = scope.spawn({
                let (http, order, stop) = (&http, over_2(path), stop.clone());
                move || http.send(&order, &stop)
            });
            arrives(path);
            let stopped = Instant::now();
            stop.stop();
            assert_eq!(sending.join().unwrap(), Err(SendError::Stopped));
            let (reset, reason, at) = seen.recv_timeout(LONGEST_WAIT).unwrap();
            assert_eq!((reset.as_str(), reason), (path, Some(h2::Reason::CANCEL)));
            assert!(at < stopped + SOON, "{:?}", at - stopped);
        }
        assert!(!other.is_finished());
        go.notify_one();
        assert_eq!(other.join().unwrap().unwrap().body, b"start end");
    });
    assert_eq!(server.connections(), 1);
}

#[test]
fn a_stopped_request_leaves_the_next_one_alone() {
    let count = AtomicUsize::new(0);
    let address = listen(move |mut stream, _| {
        head(&mut stream);
        if count.fetch_add(1, Ordering::SeqCst) == 0 {
            let _ = stream.read(&mut [0; 1]);
        } else {
            stream.write_all(&common::ok("next")).unwrap();
        }
    });
    let http = http();
    let mut order = order("GET", format!("http://{address}/"));
    order.settings.timeout = Some(Duration::from_millis(200));
    assert!(matches!(send(&http, &order), Err(SendError::TimedOut(_))));
    order.settings.timeout = None;
    eventually("the next request is answered", || {
        send(&http, &order).is_ok_and(|answer| answer.body == b"next")
    });
}
