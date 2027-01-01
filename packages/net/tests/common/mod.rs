#![allow(dead_code, reason = "each test binary uses its own part")]

pub mod certificates;
pub mod h2_server;
pub mod relay;

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::{Arc, LazyLock, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use openssl::ssl::SslAcceptor;
use openssl::x509::X509;
use pirap_application::ports::{
    Answer, Credentials, Payload, Proxy, SendError, SendOrder, SendSettings, Sender, StopSwitch,
};
use pirap_domain::request::{HttpChoice, TlsVersion};
use pirap_net::{Http, System, SystemProxies, check_like_macos};

pub const LONGEST_WAIT: Duration = Duration::from_secs(20);

pub struct TestSystem {
    pub roots: Vec<X509>,
    pub proxies: SystemProxies,
}

impl System for TestSystem {
    fn trusts(&self, chain: &[X509], host: &str) -> Result<(), String> {
        check_like_macos(chain, host, Some(&self.roots))
    }

    fn proxies(&self) -> SystemProxies {
        self.proxies.clone()
    }
}

pub fn http() -> Http {
    http_with(SystemProxies::default())
}

pub fn http_with(proxies: SystemProxies) -> Http {
    let roots = vec![certificates::AUTHORITY.certificate.clone()];
    Http::on(Arc::new(TestSystem { roots, proxies })).unwrap()
}

pub fn settings() -> SendSettings {
    SendSettings {
        http: HttpChoice::Automatic,
        timeout: Some(LONGEST_WAIT),
        proxy: Proxy::Off,
        follow_redirects: true,
        most_redirects: 10,
        keep_method: false,
        send_auth_to_other_hosts: false,
        drop_referer: false,
        encode_url: true,
        strict_http: false,
        verify_tls: true,
        client_certificate: None,
        server_cipher_order: false,
        tls_versions_off: vec![TlsVersion::V1_0, TlsVersion::V1_1],
        ciphers: Vec::new(),
    }
}

pub fn order(method: &str, url: impl Into<String>) -> SendOrder {
    SendOrder {
        method: method.to_owned(),
        url: url.into(),
        headers: Vec::new(),
        private_headers: Vec::new(),
        added_headers_off: Vec::new(),
        credentials: Credentials::None,
        payload: Payload::Empty,
        is_payload_private: false,
        settings: settings(),
        cookies: None,
    }
}

pub fn text_order(method: &str, url: impl Into<String>, body: &str) -> SendOrder {
    SendOrder {
        payload: Payload::Bytes {
            content_type: Some("text/plain".to_owned()),
            bytes: body.as_bytes().to_vec(),
        },
        ..order(method, url)
    }
}

pub fn pairs(rows: &[(&str, &str)]) -> Vec<(String, String)> {
    rows.iter()
        .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
        .collect()
}

pub fn send(http: &Http, order: &SendOrder) -> Result<Answer, SendError> {
    http.send(order, &StopSwitch::default())
}

pub fn eventually(what: &str, mut is_true: impl FnMut() -> bool) {
    let started = Instant::now();
    while !is_true() {
        assert!(started.elapsed() < LONGEST_WAIT, "never happened: {what}");
        thread::sleep(Duration::from_millis(5));
    }
}

#[derive(Debug, Clone)]
pub struct Seen {
    pub connection: usize,
    pub line: String,
    pub headers: Vec<(String, String)>,
    pub head: String,
    pub body: Vec<u8>,
    pub wire_body: Vec<u8>,
}

impl Seen {
    pub fn header(&self, wanted: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(name, _)| name.eq_ignore_ascii_case(wanted))
            .map(|(_, value)| value.as_str())
    }

    pub fn names(&self) -> Vec<&str> {
        self.headers.iter().map(|(name, _)| name.as_str()).collect()
    }

    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }
}

pub struct Server {
    pub address: SocketAddr,
    seen: Arc<Mutex<Vec<Seen>>>,
}

pub trait Stream: Read + Write {}

impl<T: Read + Write> Stream for T {}

pub fn listen(serve: impl Fn(TcpStream, usize) + Send + Sync + 'static) -> SocketAddr {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let serve = Arc::new(serve);
    thread::spawn(move || {
        for (index, stream) in listener.incoming().enumerate() {
            let Ok(stream) = stream else { return };
            let serve = Arc::clone(&serve);
            thread::spawn(move || serve(stream, index));
        }
    });
    address
}

impl Server {
    pub fn start(reply: impl Fn(&Seen) -> Vec<u8> + Send + Sync + 'static) -> Self {
        Self::build(None, reply)
    }

    pub fn tls(
        acceptor: SslAcceptor,
        reply: impl Fn(&Seen) -> Vec<u8> + Send + Sync + 'static,
    ) -> Self {
        Self::build(Some(acceptor), reply)
    }

    fn build(
        acceptor: Option<SslAcceptor>,
        reply: impl Fn(&Seen) -> Vec<u8> + Send + Sync + 'static,
    ) -> Self {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let kept = Arc::clone(&seen);
        let address = listen(move |stream, index| match &acceptor {
            None => talk(stream, index, &kept, &reply),
            Some(acceptor) => {
                if let Ok(stream) = acceptor.accept(stream) {
                    talk(stream, index, &kept, &reply);
                }
            }
        });
        Self { address, seen }
    }

    pub fn url(&self, path: &str) -> String {
        format!("http://{}{path}", self.address)
    }

    pub fn tls_url(&self, path: &str) -> String {
        format!("https://localhost:{}{path}", self.address.port())
    }

    pub fn seen(&self) -> Vec<Seen> {
        self.seen.lock().unwrap().clone()
    }

    pub fn only(&self) -> Seen {
        let seen = self.seen();
        assert_eq!(seen.len(), 1, "{seen:?}");
        seen[0].clone()
    }
}

fn talk(
    mut stream: impl Stream,
    index: usize,
    kept: &Mutex<Vec<Seen>>,
    reply: &impl Fn(&Seen) -> Vec<u8>,
) {
    let mut buffer = Vec::new();
    while let Some(seen) = read_request(&mut stream, &mut buffer, index) {
        kept.lock().unwrap().push(seen.clone());
        let answer = reply(&seen);
        if answer.is_empty() || stream.write_all(&answer).is_err() {
            return;
        }
        let _ = stream.flush();
        let text = String::from_utf8_lossy(&answer).to_ascii_lowercase();
        if text.contains("connection: close") {
            return;
        }
    }
}

fn read_until(
    stream: &mut impl Read,
    buffer: &mut Vec<u8>,
    mut is_enough: impl FnMut(&[u8]) -> Option<usize>,
) -> Option<Vec<u8>> {
    loop {
        if let Some(size) = is_enough(buffer) {
            return Some(buffer.drain(..size).collect());
        }
        let mut block = [0; 65536];
        match stream.read(&mut block) {
            Ok(0) | Err(_) => return None,
            Ok(read) => buffer.extend_from_slice(&block[..read]),
        }
    }
}

fn after(buffer: &[u8], mark: &[u8]) -> Option<usize> {
    buffer
        .windows(mark.len())
        .position(|window| window == mark)
        .map(|start| start + mark.len())
}

pub fn read_request(stream: &mut impl Read, buffer: &mut Vec<u8>, index: usize) -> Option<Seen> {
    let seen = read_request_head(stream, buffer, index)?;
    read_request_body(stream, buffer, seen)
}

pub fn read_request_head(
    stream: &mut impl Read,
    buffer: &mut Vec<u8>,
    index: usize,
) -> Option<Seen> {
    let head = read_until(stream, buffer, |bytes| after(bytes, b"\r\n\r\n"))?;
    let head = String::from_utf8(head).unwrap();
    let mut lines = head.trim_end().split("\r\n");
    let line = lines.next().unwrap_or_default().to_owned();
    let headers = lines
        .map(|line| {
            let (name, value) = line.split_once(": ").unwrap_or((line, ""));
            (name.to_owned(), value.to_owned())
        })
        .collect();
    Some(Seen {
        connection: index,
        line,
        headers,
        head: head.clone(),
        body: Vec::new(),
        wire_body: Vec::new(),
    })
}

pub fn read_request_body(
    stream: &mut impl Read,
    buffer: &mut Vec<u8>,
    mut seen: Seen,
) -> Option<Seen> {
    if seen.header("Transfer-Encoding") == Some("chunked") {
        loop {
            let line = read_until(stream, buffer, |bytes| after(bytes, b"\r\n"))?;
            let digits = std::str::from_utf8(&line).unwrap().trim();
            let size = usize::from_str_radix(digits, 16).unwrap();
            let chunk = read_until(stream, buffer, |bytes| {
                (bytes.len() >= size + 2).then_some(size + 2)
            })?;
            seen.body.extend_from_slice(&chunk[..size]);
            seen.wire_body.extend(line);
            seen.wire_body.extend(chunk);
            if size == 0 {
                break;
            }
        }
    } else if let Some(size) = seen.header("Content-Length") {
        let size: usize = size.parse().unwrap();
        seen.body = read_until(stream, buffer, |bytes| {
            (bytes.len() >= size).then_some(size)
        })?;
        seen.wire_body.clone_from(&seen.body);
    }
    Some(seen)
}

pub fn answer(status: &str, headers: &[(&str, &str)], body: impl AsRef<[u8]>) -> Vec<u8> {
    let body = body.as_ref();
    let mut head = format!("HTTP/1.1 {status}\r\nContent-Length: {}\r\n", body.len());
    for (name, value) in headers {
        head.push_str(&format!("{name}: {value}\r\n"));
    }
    head.push_str("\r\n");
    [head.as_bytes(), body].concat()
}

pub fn ok(body: impl AsRef<[u8]>) -> Vec<u8> {
    answer("200 OK", &[], body)
}

pub static NOTHING_LISTENS: LazyLock<SocketAddr> = LazyLock::new(|| {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.local_addr().unwrap()
});
