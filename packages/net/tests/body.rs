#![expect(clippy::unwrap_used, reason = "a failed step of a test should stop it")]

mod common;

use std::fs;
use std::io::{ErrorKind, Write as _};
use std::path::Path;
use std::process::Command;
use std::sync::Arc;
use std::time::Duration;

use bytes::Bytes;
use common::certificates::{HTTP_2, Rules, acceptor};
use common::h2_server::{H2Server, echo};
use common::{Seen, Server, answer, http, listen, ok, order, pairs, read_request, send};
use flate2::Compression;
use flate2::write::{DeflateEncoder, GzEncoder, ZlibEncoder};
use http::Response;
use pirap_application::ports::{Answer, Part, PartContent, Payload, SendError, SendOrder};
use pirap_domain::request::HttpChoice;

const KEPT: usize = 100 * 1024 * 1024;

fn post(url: String, payload: Payload) -> SendOrder {
    SendOrder {
        payload,
        ..order("POST", url)
    }
}

fn sent(payload: Payload) -> Seen {
    let server = Server::start(|_| ok(""));
    let answer = send(&http(), &post(server.url("/"), payload)).unwrap();
    let seen = server.only();
    assert_eq!(answer.sent.body_size, seen.body.len() as u64);
    seen
}

mod sending {
    use super::*;

    #[test]
    fn bytes_go_as_they_are_with_their_type() {
        let bytes: Vec<u8> = (0..=255).cycle().take(200_000).collect();
        let seen = sent(Payload::Bytes {
            content_type: Some("application/x-made-up".to_owned()),
            bytes: bytes.clone(),
        });
        assert_eq!(seen.header("Content-Type"), Some("application/x-made-up"));
        assert_eq!(seen.header("Content-Length"), Some("200000"));
        assert!(seen.body == bytes);
    }

    #[test]
    fn a_form_is_encoded_the_way_browsers_do() {
        let seen = sent(Payload::Form(pairs(&[
            ("a b", "1&2=3"),
            ("ก", "x+y"),
            ("empty", ""),
        ])));
        assert_eq!(
            seen.header("Content-Type"),
            Some("application/x-www-form-urlencoded")
        );
        assert_eq!(seen.text(), "a+b=1%262%3D3&%E0%B8%81=x%2By&empty=");
    }

    fn part(name: &str, content_type: Option<&str>, content: PartContent) -> Part {
        Part {
            name: name.to_owned(),
            content_type: content_type.map(str::to_owned),
            content,
        }
    }

    #[test]
    fn multipart_carries_text_and_files_with_their_names_and_types() {
        let folder = tempfile::tempdir().unwrap();
        let picture = folder.path().join("a \"b\" ก.png");
        fs::write(&picture, b"\x89PNG\r\n\x00").unwrap();
        let seen = sent(Payload::Multipart(vec![
            part("na\"me\r\n", None, PartContent::Text("value".to_owned())),
            part(
                "json",
                Some("application/json"),
                PartContent::Text("{}".to_owned()),
            ),
            part("file", None, PartContent::Attached(picture.clone())),
            part("typed", Some("image/x-odd"), PartContent::Attached(picture)),
        ]));
        let content_type = seen.header("Content-Type").unwrap();
        let boundary = content_type
            .strip_prefix("multipart/form-data; boundary=")
            .unwrap();
        let expected = [
            format!("--{boundary}\r\nContent-Disposition: form-data; name=\"na%22me%0D%0A\"\r\n\r\nvalue\r\n").as_bytes(),
            format!("--{boundary}\r\nContent-Disposition: form-data; name=\"json\"\r\nContent-Type: application/json\r\n\r\n{{}}\r\n").as_bytes(),
            format!("--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"a %22b%22 ก.png\"\r\nContent-Type: image/png\r\n\r\n").as_bytes(),
            b"\x89PNG\r\n\x00\r\n",
            format!("--{boundary}\r\nContent-Disposition: form-data; name=\"typed\"; filename=\"a %22b%22 ก.png\"\r\nContent-Type: image/x-odd\r\n\r\n").as_bytes(),
            b"\x89PNG\r\n\x00\r\n",
            format!("--{boundary}--\r\n").as_bytes(),
        ]
        .concat();
        assert_eq!(seen.text(), String::from_utf8_lossy(&expected));
        assert!(seen.body == expected);
    }

    #[test]
    fn a_typed_multipart_type_and_the_body_agree_on_the_boundary() {
        for (typed, sent, boundary) in [
            ("multipart/form-data; boundary=mine", None, "mine"),
            ("multipart/form-data; boundary=\"a;b\"", None, "a;b"),
            (
                "multipart/form-data; boundary=\"my boundary\"",
                None,
                "my boundary",
            ),
            (
                "multipart/form-data; boundary=\"a\\\"b\"; x=1",
                None,
                "a\"b",
            ),
            (
                "multipart/form-data; x=\"; boundary=no\"; Boundary=yes",
                None,
                "yes",
            ),
            ("multipart/mixed", Some("multipart/mixed; boundary="), ""),
            ("multipart/mixed;", Some("multipart/mixed; boundary="), ""),
            (
                "multipart/mixed; boundary=\"\"; x=\"a;b\"",
                Some("multipart/mixed; x=\"a;b\"; boundary="),
                "",
            ),
        ] {
            let server = Server::start(|_| ok(""));
            let text = PartContent::Text("v".to_owned());
            let mut order = post(
                server.url("/"),
                Payload::Multipart(vec![part("n", None, text)]),
            );
            order.headers = pairs(&[("Content-Type", typed)]);
            send(&http(), &order).unwrap();
            let seen = server.only();
            let content_type = seen.header("Content-Type").unwrap();
            let boundary = match sent {
                None => {
                    assert_eq!(content_type, typed);
                    boundary
                }
                Some(start) => content_type.strip_prefix(start).unwrap(),
            };
            assert!(!boundary.is_empty());
            let text = seen.text();
            assert!(
                text.starts_with(&format!("--{boundary}\r\n")),
                "{typed}: {text}"
            );
            assert!(
                text.ends_with(&format!("\r\n--{boundary}--\r\n")),
                "{typed}: {text}"
            );
        }
    }

    #[test]
    fn the_boundary_is_quoted_again_when_the_typed_type_stays_at_home() {
        let other = Arc::new(Server::start(|_| ok("")));
        let place = other.url("/to");
        let server =
            Server::start(move |_| answer("307 Temporary Redirect", &[("Location", &place)], ""));
        let text = PartContent::Text("v".to_owned());
        let mut order = post(
            server.url("/"),
            Payload::Multipart(vec![part("n", None, text)]),
        );
        order.headers = pairs(&[("Content-Type", "multipart/form-data; boundary=\"a;\\\"b\"")]);
        order.private_headers = vec!["Content-Type".to_owned()];
        send(&http(), &order).unwrap();
        let seen = other.only();
        assert_eq!(
            seen.header("Content-Type"),
            Some("multipart/form-data; boundary=\"a;\\\"b\"")
        );
        assert!(seen.text().starts_with("--a;\"b\r\n"));
    }

    #[test]
    fn a_part_cannot_add_headers_through_its_type() {
        let text = PartContent::Text("v".to_owned());
        let parts = vec![part("n", Some("text/plain\r\nX: 1"), text)];
        let refused = send(
            &http(),
            &post("http://127.0.0.1:1/".to_owned(), Payload::Multipart(parts)),
        );
        assert_eq!(
            refused,
            Err(SendError::BadHeader("Content-Type".to_owned()))
        );
    }

    fn file_of(folder: &Path, size: usize) -> (std::path::PathBuf, Vec<u8>) {
        let path = folder.join("data.json");
        let bytes: Vec<u8> = (0..251).cycle().take(size).collect();
        fs::write(&path, &bytes).unwrap();
        (path, bytes)
    }

    #[test]
    fn a_whole_file_is_sent_over_both_versions() {
        let folder = tempfile::tempdir().unwrap();
        for size in [0, 1, 64 * 1024, 3_000_000] {
            let (path, bytes) = file_of(folder.path(), size);
            let seen = sent(Payload::Attached(path));
            assert_eq!(seen.header("Content-Type"), Some("application/json"));
            assert!(seen.body == bytes, "{size}");
        }
        let path = folder.path().join("text");
        fs::write(&path, "x".repeat(9_000_000)).unwrap();
        let rules = Rules {
            protocols: HTTP_2,
            ..Rules::default()
        };
        let server = H2Server::start(Some(acceptor(rules)), echo());
        let answer = send(&http(), &post(server.tls_url("/"), Payload::Attached(path))).unwrap();
        let echoed = answer.body.iter().filter(|&&byte| byte == b'x').count();
        assert!(
            answer.body.ends_with(&[b'x'; 1000]) && echoed >= 9_000_000,
            "{echoed}"
        );
    }

    #[test]
    fn a_file_that_cannot_be_read_is_named_before_anything_is_sent() {
        let folder = tempfile::tempdir().unwrap();
        let missing = folder.path().join("none");
        for (path, kind) in [
            (missing, ErrorKind::NotFound),
            (folder.path().to_owned(), ErrorKind::IsADirectory),
        ] {
            let server = Server::start(|_| ok(""));
            let refused = send(
                &http(),
                &post(server.url("/"), Payload::Attached(path.clone())),
            );
            assert_eq!(refused, Err(SendError::Unreadable { path, kind }));
            assert!(server.seen().is_empty());
        }
    }

    type Change = fn(&Path);

    #[test]
    fn a_file_that_changes_size_while_it_is_sent_is_an_error() {
        let changes: [(Change, ErrorKind); 2] = [
            (
                |path| {
                    fs::File::options()
                        .write(true)
                        .open(path)
                        .unwrap()
                        .set_len(10_000_000)
                        .unwrap()
                },
                ErrorKind::UnexpectedEof,
            ),
            (
                |path| {
                    let mut file = fs::File::options().append(true).open(path).unwrap();
                    file.write_all(b"more").unwrap();
                },
                ErrorKind::InvalidData,
            ),
        ];
        for (change, kind) in changes {
            let folder = tempfile::tempdir().unwrap();
            let (path, _) = file_of(folder.path(), 640 * 64 * 1024);
            let changed = path.clone();
            let (tell, ended) = std::sync::mpsc::channel();
            let address = listen(move |mut stream, index| {
                let mut start = [0; 1];
                std::io::Read::read_exact(&mut stream, &mut start).unwrap();
                change(&changed);
                let mut buffer = start.to_vec();
                let whole = read_request(&mut stream, &mut buffer, index);
                tell.send(whole.is_some()).unwrap();
            });
            let url = format!("http://{address}/");
            let refused = send(&http(), &post(url, Payload::Attached(path.clone())));
            assert_eq!(refused, Err(SendError::Unreadable { path, kind }));
            assert_eq!(ended.recv_timeout(Duration::from_secs(20)), Ok(false));
        }
    }

    #[test]
    fn a_redirect_that_keeps_the_body_sends_the_file_again() {
        let folder = tempfile::tempdir().unwrap();
        let (path, bytes) = file_of(folder.path(), 500_000);
        let server = Server::start(|seen| {
            if seen.line.contains("/from") {
                answer("307 Temporary Redirect", &[("Location", "/to")], "")
            } else {
                ok("")
            }
        });
        send(&http(), &post(server.url("/from"), Payload::Attached(path))).unwrap();
        assert!(server.seen()[1].body == bytes);
    }

    #[test]
    fn an_answer_that_comes_before_the_upload_ends_is_read() {
        let folder = tempfile::tempdir().unwrap();
        let (path, _) = file_of(folder.path(), 50_000_000);
        let address = listen(|mut stream, _| {
            let mut head = [0; 1000];
            std::io::Read::read_exact(&mut stream, &mut head).unwrap();
            stream
                .write_all(&answer("413 Too Large", &[], "too large"))
                .unwrap();
            let _ = std::io::copy(&mut stream, &mut std::io::sink());
        });
        let url = format!("http://{address}/");
        let answer = send(&http(), &post(url, Payload::Attached(path))).unwrap();
        assert_eq!(
            (answer.status, answer.body.as_slice()),
            (413, &b"too large"[..])
        );
    }
}

mod receiving {
    use super::*;

    fn received(encoding: &str, body: Vec<u8>) -> Result<Answer, SendError> {
        let encoding = encoding.to_owned();
        let server =
            Server::start(move |_| answer("200 OK", &[("Content-Encoding", &encoding)], &body));
        send(&http(), &order("GET", server.url("/")))
    }

    fn gzip(bytes: &[u8]) -> Vec<u8> {
        let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
        encoder.write_all(bytes).unwrap();
        encoder.finish().unwrap()
    }

    fn zlib(bytes: &[u8]) -> Vec<u8> {
        let mut encoder = ZlibEncoder::new(Vec::new(), Compression::default());
        encoder.write_all(bytes).unwrap();
        encoder.finish().unwrap()
    }

    fn deflate(bytes: &[u8]) -> Vec<u8> {
        let mut encoder = DeflateEncoder::new(Vec::new(), Compression::default());
        encoder.write_all(bytes).unwrap();
        encoder.finish().unwrap()
    }

    fn zstd(bytes: &[u8]) -> Vec<u8> {
        zstd::bulk::compress(bytes, 3).unwrap()
    }

    const BROTLI_HELLO: &[u8] = b"\x0b\x02\x80hello\x03";

    #[test]
    fn every_offered_encoding_is_opened() {
        let long: Vec<u8> = (0..40_000_u32).flat_map(u32::to_le_bytes).collect();
        let twice = zstd(&gzip(&long));
        let members = [gzip(&long[..70_000]), gzip(&long[70_000..])].concat();
        let frames = [zstd(&long[..70_000]), zstd(&long[70_000..])].concat();
        for (encoding, body) in [
            ("gzip", gzip(&long)),
            ("X-GZIP", members),
            ("deflate", zlib(&long)),
            ("deflate", deflate(&long)),
            ("zstd", zstd(&long)),
            ("zstd", frames),
            ("gzip, zstd", twice),
            ("identity", long.clone()),
        ] {
            let answer = received(encoding, body).unwrap();
            assert!(answer.body == long, "{encoding}");
            assert_eq!(
                (answer.body_size, answer.is_body_cut),
                (long.len() as u64, false)
            );
        }
        assert_eq!(
            received("br", BROTLI_HELLO.to_vec()).unwrap().body,
            b"hello"
        );
    }

    #[test]
    fn an_unknown_encoding_is_shown_as_it_came() {
        assert_eq!(received("made-up", b"raw".to_vec()).unwrap().body, b"raw");
    }

    #[test]
    fn a_compressed_body_that_is_broken_or_ends_early_is_an_error() {
        let long: Vec<u8> = (0..40_000_u32).flat_map(u32::to_le_bytes).collect();
        for (encoding, whole) in [
            ("gzip", gzip(&long)),
            ("deflate", zlib(&long)),
            ("zstd", zstd(&long)),
            ("br", BROTLI_HELLO.to_vec()),
        ] {
            let short = received(encoding, whole[..whole.len() - 3].to_vec());
            assert!(
                matches!(short, Err(SendError::BadAnswer(_))),
                "{encoding} short: {short:?}"
            );
            let broken = received(encoding, vec![0xff; 5000]);
            assert!(
                matches!(broken, Err(SendError::BadAnswer(_))),
                "{encoding} broken"
            );
        }
    }

    fn zstd_with_a_window_of(log: u32) -> Vec<u8> {
        let mut encoder = zstd::stream::Encoder::new(Vec::new(), 1).unwrap();
        encoder.window_log(log).unwrap();
        encoder.write_all(b"hel").unwrap();
        encoder.flush().unwrap();
        encoder.write_all(b"lo").unwrap();
        encoder.finish().unwrap()
    }

    #[test]
    fn a_window_larger_than_browsers_accept_is_refused() {
        assert_eq!(
            received("zstd", zstd_with_a_window_of(23)).unwrap().body,
            b"hello"
        );
        for log in [24, 27] {
            let refused = received("zstd", zstd_with_a_window_of(log));
            let Err(SendError::BadAnswer(reason)) = refused else {
                panic!("{log}: {refused:?}");
            };
            assert!(reason.contains("memory"), "{reason}");
        }
        const LARGE_WINDOW_BROTLI: &[u8] = b"\x11\x16\x08\x00\x02hello\x03";
        let refused = received("br", LARGE_WINDOW_BROTLI.to_vec());
        assert!(
            matches!(refused, Err(SendError::BadAnswer(_))),
            "{refused:?}"
        );
    }

    #[test]
    fn a_body_encoded_twice_may_be_large() {
        let mut long = vec![0; 150_000_000];
        openssl::rand::rand_bytes(&mut long).unwrap();
        let answer = received("zstd, zstd", zstd(&zstd(&long))).unwrap();
        assert_eq!(answer.body_size, long.len() as u64);
        assert!(answer.body == long[..KEPT]);
    }

    #[test]
    fn an_empty_answer_with_an_encoding_is_empty() {
        assert_eq!(received("gzip", Vec::new()).unwrap().body, b"");
        let server = Server::start(|_| {
            b"HTTP/1.1 200 OK\r\nContent-Encoding: gzip\r\nContent-Length: 90\r\n\r\n".to_vec()
        });
        let answer = send(&http(), &order("HEAD", server.url("/"))).unwrap();
        assert_eq!((answer.status, answer.body_size), (200, 0));
    }

    fn raw(bytes: &'static [u8]) -> Result<Answer, SendError> {
        let address = listen(move |mut stream, index| {
            if read_request(&mut stream, &mut Vec::new(), index).is_some() {
                stream.write_all(bytes).unwrap();
            }
        });
        send(&http(), &order("GET", format!("http://{address}/")))
    }

    #[test]
    fn a_body_ends_by_chunks_by_length_or_when_the_server_closes() {
        let chunks = b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n3;x=y\r\nhel\r\n2\r\nlo\r\n0\r\nT: 1\r\n\r\n";
        assert_eq!(raw(chunks).unwrap().body, b"hello");
        assert_eq!(raw(b"HTTP/1.1 200 OK\r\n\r\nhello").unwrap().body, b"hello");
        assert_eq!(
            raw(b"HTTP/1.0 200 OK\r\n\r\nhello").unwrap().http,
            "HTTP/1.0"
        );
        let early = b"HTTP/1.1 103 Early Hints\r\nLink: x\r\n\r\nHTTP/1.1 204 None\r\nX: 1\r\n\r\n";
        let answer = raw(early).unwrap();
        assert_eq!((answer.status, answer.headers), (204, pairs(&[("X", "1")])));
    }

    #[test]
    fn a_body_that_ends_early_is_an_error() {
        let short: [&'static [u8]; 3] = [
            b"HTTP/1.1 200 OK\r\nContent-Length: 9\r\n\r\nhello",
            b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n5\r\nhello\r\n",
            b"HTTP/1.1 200 OK\r\nContent-Le",
        ];
        for bytes in short {
            assert_eq!(raw(bytes), Err(SendError::ConnectionLost));
        }
    }

    fn over_http_2(length: Option<&'static str>, end: bool) -> Result<Answer, SendError> {
        let server = H2Server::start(
            None,
            Arc::new(move |_, mut respond| {
                Box::pin(async move {
                    let mut head = Response::builder();
                    if let Some(length) = length {
                        head = head.header("Content-Length", length);
                    }
                    let head = head.body(()).unwrap();
                    let mut stream = respond.send_response(head, false).unwrap();
                    stream.send_data(Bytes::from_static(b"half"), end).unwrap();
                    tokio::time::sleep(Duration::from_millis(50)).await;
                    stream.send_reset(h2::Reason::NO_ERROR);
                })
            }),
        );
        let mut order = post(server.url("/"), Payload::Empty);
        order.settings.http = HttpChoice::Http2;
        send(&http(), &order)
    }

    #[test]
    fn an_http_2_body_ends_only_with_the_end_of_its_stream() {
        for length in [None, Some("10")] {
            let cut = over_http_2(length, false);
            assert!(matches!(cut, Err(SendError::BadAnswer(_))), "{cut:?}");
        }
        for length in [None, Some("4")] {
            assert_eq!(over_http_2(length, true).unwrap().body, b"half");
        }
        assert!(over_http_2(Some("10"), true).is_err());
    }

    #[test]
    fn a_body_keeps_its_first_100_mb_and_counts_the_rest() {
        let size = KEPT + 5;
        let mut encoder = GzEncoder::new(Vec::new(), Compression::fast());
        let block = vec![b'a'; 1024 * 1024];
        for _ in 0..100 {
            encoder.write_all(&block).unwrap();
        }
        encoder.write_all(b"bbbbb").unwrap();
        let answer = received("gzip", encoder.finish().unwrap()).unwrap();
        assert_eq!((answer.body.len(), answer.body_size), (KEPT, size as u64));
        assert!(answer.is_body_cut);
        assert_eq!(answer.body.last(), Some(&b'a'));
    }

    pub fn bomb() -> Vec<u8> {
        let once = zstd(&vec![0; 256 * 1024 * 1024]);
        once.repeat(8)
    }
}

const MOST_MEMORY: u64 = 320 * 1024 * 1024;

fn memory_of(test: &str) -> u64 {
    let run = Command::new("/usr/bin/time")
        .arg("-l")
        .arg(std::env::current_exe().unwrap())
        .args(["--exact", test, "--ignored"])
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&run.stderr);
    let output = String::from_utf8_lossy(&run.stdout);
    assert!(
        run.status.success() && output.contains("1 passed"),
        "{output}{text}"
    );
    text.lines()
        .find(|line| line.contains("maximum resident set size"))
        .and_then(|line| line.split_whitespace().next())
        .unwrap()
        .parse()
        .unwrap()
}

#[test]
fn a_two_gigabyte_file_is_sent_without_being_loaded() {
    let used = memory_of("sends_a_two_gigabyte_file");
    assert!(used < MOST_MEMORY, "{used}");
}

#[test]
fn a_small_answer_that_opens_to_two_gigabytes_does_not_fill_the_memory() {
    let used = memory_of("opens_a_two_gigabyte_answer");
    assert!(used < MOST_MEMORY + 256 * 1024 * 1024, "{used}");
}

#[test]
#[ignore = "run by a_two_gigabyte_file_is_sent_without_being_loaded in a process of its own"]
fn sends_a_two_gigabyte_file() {
    const SIZE: u64 = 2 * 1024 * 1024 * 1024;
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("large");
    fs::File::create(&path).unwrap().set_len(SIZE).unwrap();
    let address = listen(|mut stream, _| {
        let mut block = vec![0; 1024 * 1024];
        let mut seen = 0;
        while seen < SIZE {
            seen += std::io::Read::read(&mut stream, &mut block).unwrap() as u64;
        }
        stream.write_all(&ok("all of it")).unwrap();
    });
    let mut order = post(format!("http://{address}/"), Payload::Attached(path));
    order.settings.timeout = Some(Duration::from_secs(120));
    assert_eq!(send(&http(), &order).unwrap().body, b"all of it");
}

#[test]
#[ignore = "run by a_small_answer_that_opens_to_two_gigabytes_does_not_fill_the_memory in a process of its own"]
fn opens_a_two_gigabyte_answer() {
    let body = receiving::bomb();
    let server = Server::start(move |_| answer("200 OK", &[("Content-Encoding", "zstd")], &body));
    let mut order = order("GET", server.url("/"));
    order.settings.timeout = Some(Duration::from_secs(120));
    let answer = send(&http(), &order).unwrap();
    assert_eq!(answer.body_size, 2 * 1024 * 1024 * 1024);
    assert_eq!((answer.body.len(), answer.is_body_cut), (KEPT, true));
}
