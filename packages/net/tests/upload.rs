#![expect(clippy::unwrap_used, reason = "a failed step of a test should stop it")]

mod common;

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::sync::{Arc, Mutex, mpsc};
use std::thread;
use std::time::{Duration, Instant};

use common::h2_server::H2Server;
use common::{LONGEST_WAIT, answer, http, listen, order, send};
use http::Response;
use pirap_application::ports::{Payload, SendError, SendOrder, Sender as _, StopSwitch};
use pirap_domain::request::HttpChoice;

const SIZE: usize = 20_000_000;
const BEFORE_THE_ANSWER: usize = 100_000;
const SOON: Duration = Duration::from_secs(1);

fn large(url: String) -> SendOrder {
    SendOrder {
        payload: Payload::Bytes {
            content_type: None,
            bytes: vec![b'x'; SIZE],
        },
        ..order("POST", url)
    }
}

fn endless(folder: &tempfile::TempDir, address: SocketAddr) -> SendOrder {
    let path = folder.path().join("large");
    let file = std::fs::File::create(&path).unwrap();
    file.set_len(1 << 40).unwrap();
    let mut order = order("POST", format!("http://{address}/"));
    order.payload = Payload::Attached(path);
    order
}

fn answers_early(
    status: &'static str,
    then: impl Fn(TcpStream) + Send + Sync + 'static,
) -> SocketAddr {
    listen(move |mut stream, _| {
        stream.read_exact(&mut [0; BEFORE_THE_ANSWER]).unwrap();
        stream.write_all(&answer(status, &[], "early")).unwrap();
        then(stream);
    })
}

fn read_to_the_end_of_the_upload(mut stream: TcpStream) -> usize {
    let mut block = vec![0; 65536];
    let mut seen = BEFORE_THE_ANSWER;
    while seen < SIZE {
        match stream.read(&mut block) {
            Ok(0) | Err(_) => break,
            Ok(read) => seen += read,
        }
    }
    seen
}

#[test]
fn an_upload_goes_on_after_an_early_answer_while_the_server_reads() {
    let (tell, got) = mpsc::channel();
    let address = answers_early("200 OK", move |stream| {
        tell.send(read_to_the_end_of_the_upload(stream)).unwrap();
    });
    let answer = send(&http(), &large(format!("http://{address}/"))).unwrap();
    assert_eq!(
        (answer.status, answer.body.as_slice()),
        (200, &b"early"[..])
    );
    assert_eq!(answer.sent.body_size, SIZE as u64);
    assert!(got.recv_timeout(LONGEST_WAIT).unwrap() >= SIZE);
}

#[test]
fn an_http_2_upload_goes_on_after_an_early_answer_while_the_server_reads() {
    let (tell, got) = mpsc::channel();
    let server = H2Server::start(
        None,
        Arc::new(move |request, mut respond| {
            let tell = tell.clone();
            Box::pin(async move {
                respond.send_response(Response::new(()), true).unwrap();
                let read = common::h2_server::read_all(&mut request.into_body()).await;
                tell.send(read.map(|body| body.len())).unwrap();
            })
        }),
    );
    let mut order = large(server.url("/"));
    order.settings.http = HttpChoice::Http2;
    let http = http();
    let answer = send(&http, &order).unwrap();
    assert_eq!((answer.status, answer.sent.body_size), (200, SIZE as u64));
    assert_eq!(got.recv_timeout(LONGEST_WAIT).unwrap(), Some(SIZE));
}

#[test]
fn an_upload_that_the_server_cuts_says_how_much_went_out() {
    let address = answers_early("200 OK", drop);
    let answer = send(&http(), &large(format!("http://{address}/"))).unwrap();
    assert_eq!(answer.status, 200);
    let sent = usize::try_from(answer.sent.body_size).unwrap();
    assert!((BEFORE_THE_ANSWER - 1000..SIZE).contains(&sent), "{sent}");
}

#[test]
fn an_http_2_upload_that_the_server_cuts_says_how_much_went_out() {
    let server = H2Server::start(
        None,
        Arc::new(|request, mut respond| {
            Box::pin(async move {
                let mut body = request.into_body();
                body.data().await.unwrap().unwrap();
                respond.send_response(Response::new(()), true).unwrap();
            })
        }),
    );
    let mut order = large(server.url("/"));
    order.settings.http = HttpChoice::Http2;
    let answer = send(&http(), &order).unwrap();
    assert_eq!(answer.status, 200);
    let sent = usize::try_from(answer.sent.body_size).unwrap();
    assert!((1..SIZE).contains(&sent), "{sent}");
}

#[test]
fn an_upload_ends_when_the_server_answers_and_reads_no_more() {
    let kept = Mutex::new(Vec::new());
    let address = answers_early("200 OK", move |stream| kept.lock().unwrap().push(stream));
    let folder = tempfile::tempdir().unwrap();
    let mut order = endless(&folder, address);
    order.settings.timeout = None;
    let started = Instant::now();
    let answer = send(&http(), &order).unwrap();
    assert!(started.elapsed() < LONGEST_WAIT);
    assert_eq!(
        (answer.status, answer.body.as_slice()),
        (200, &b"early"[..])
    );
    let sent = answer.sent.body_size;
    assert!((99_000..1 << 30).contains(&sent), "{sent}");
}

#[test]
fn an_answer_that_refuses_the_request_ends_the_upload() {
    let address = answers_early("413 Content Too Large", |mut stream| {
        let _ = std::io::copy(&mut stream, &mut std::io::sink());
    });
    let folder = tempfile::tempdir().unwrap();
    let answer = send(&http(), &endless(&folder, address)).unwrap();
    assert_eq!(
        (answer.status, answer.body.as_slice()),
        (413, &b"early"[..])
    );
    assert!(answer.sent.body_size < 1 << 40);
}

#[test]
fn stopping_works_while_an_upload_goes_on_after_the_answer() {
    let (tell, reached) = mpsc::channel();
    let address = answers_early("200 OK", move |mut stream| {
        stream.read_exact(&mut vec![0; SIZE]).unwrap();
        tell.send(()).unwrap();
        let _ = std::io::copy(&mut stream, &mut std::io::sink());
    });
    let folder = tempfile::tempdir().unwrap();
    let order = endless(&folder, address);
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
