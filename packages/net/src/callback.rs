use std::io::{self, ErrorKind, Read, Write};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, TcpListener, TcpStream};
use std::thread;
use std::time::{Duration, Instant};

use openssl::base64::encode_block;
use openssl::hash::{MessageDigest, hash};
use pirap_application::ports::{CallbackError, CallbackListener, StopSwitch, WaitingCallback};
use pirap_domain::Address;
use pirap_domain::url_text::pairs_in;

const BEAT: Duration = Duration::from_millis(10);
const TIME_FOR_THE_USER: Duration = Duration::from_secs(5 * 60);
const TIME_TO_WRITE: Duration = Duration::from_secs(1);
const MOST_VISITS_AT_ONCE: usize = 16;
const MOST_BYTES: usize = 128 * 1024;
const MOST_HEADERS: usize = 100;
const OF_ANOTHER_LOGIN: &str = "403 Forbidden";
const HAND_OVER: &str = "const found=location.hash.slice(1);\
const show=(id)=>{document.getElementById(id).hidden=false};\
if(found){history.replaceState(null,'',location.pathname);\
fetch(location.pathname,{method:'POST',body:found}).then((answer)=>show(answer.ok?'received':answer.status===403?'another':'nothing'),()=>show('nothing'))}\
else show('nothing');";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CallbackWords {
    pub language: String,
    pub received: String,
    pub nothing: String,
    pub another: String,
}

pub struct Callbacks {
    words: Vec<CallbackWords>,
    waits: Duration,
}

impl Callbacks {
    pub fn saying(words: Vec<CallbackWords>) -> Self {
        Self {
            words,
            waits: TIME_FOR_THE_USER,
        }
    }

    pub fn that_wait(self, waits: Duration) -> Self {
        Self { waits, ..self }
    }
}

impl CallbackListener for Callbacks {
    fn listen(
        &self,
        callback: &Address,
        state: &str,
    ) -> Result<Box<dyn WaitingCallback>, CallbackError> {
        let at = (address_of(&callback.host), callback.port);
        let listener = TcpListener::bind(at).map_err(|error| match error.kind() {
            ErrorKind::AddrInUse => CallbackError::PortTaken(callback.port),
            kind => CallbackError::Failed(kind),
        })?;
        listener.set_nonblocking(true).map_err(failed)?;
        Ok(Box::new(Waiting {
            listener,
            callback: callback.clone(),
            state: state.to_owned(),
            words: self.words.clone(),
            ends: Instant::now() + self.waits,
        }))
    }
}

fn address_of(host: &str) -> IpAddr {
    let inside = host.trim_start_matches('[').trim_end_matches(']');
    let written = inside.parse().ok();
    let written = written.filter(|address| match address {
        IpAddr::V4(address) => address.is_loopback(),
        IpAddr::V6(address) => *address == Ipv6Addr::LOCALHOST,
    });
    written.unwrap_or(IpAddr::V4(Ipv4Addr::LOCALHOST))
}

fn failed(error: io::Error) -> CallbackError {
    CallbackError::Failed(error.kind())
}

struct Waiting {
    listener: TcpListener,
    callback: Address,
    state: String,
    words: Vec<CallbackWords>,
    ends: Instant,
}

struct Visit {
    stream: TcpStream,
    bytes: Vec<u8>,
}

enum Heard {
    NotAllYet,
    Gone,
    All(Asked),
}

enum Asked {
    Answer(Vec<(String, String)>),
    Page,
    Refused(&'static str),
}

impl WaitingCallback for Waiting {
    fn wait(self: Box<Self>, stop: &StopSwitch) -> Result<Vec<(String, String)>, CallbackError> {
        let mut visits: Vec<Visit> = Vec::new();
        loop {
            if stop.is_stopped() {
                return Err(CallbackError::Stopped);
            }
            if Instant::now() >= self.ends {
                return Err(CallbackError::Failed(ErrorKind::TimedOut));
            }
            self.let_in(&mut visits)?;
            let mut waiting = Vec::new();
            for mut visit in visits.drain(..) {
                match self.hear(&mut visit) {
                    Heard::NotAllYet => waiting.push(visit),
                    Heard::Gone => {}
                    Heard::All(asked) => {
                        self.answer(visit.stream, &asked);
                        if let Asked::Answer(pairs) = asked {
                            return Ok(pairs);
                        }
                    }
                }
            }
            visits = waiting;
            thread::sleep(BEAT);
        }
    }
}

impl Waiting {
    fn let_in(&self, visits: &mut Vec<Visit>) -> Result<(), CallbackError> {
        loop {
            match self.listener.accept() {
                Ok((stream, _)) => {
                    if stream.set_nonblocking(true).is_err() {
                        continue;
                    }
                    if visits.len() >= MOST_VISITS_AT_ONCE {
                        visits.remove(0);
                    }
                    visits.push(Visit {
                        stream,
                        bytes: Vec::new(),
                    });
                }
                Err(error) => {
                    return match error.kind() {
                        ErrorKind::WouldBlock
                        | ErrorKind::Interrupted
                        | ErrorKind::ConnectionAborted => Ok(()),
                        _ => Err(failed(error)),
                    };
                }
            }
        }
    }

    fn hear(&self, visit: &mut Visit) -> Heard {
        let mut block = [0; 8 * 1024];
        loop {
            match visit.stream.read(&mut block) {
                Ok(0) => return Heard::Gone,
                Ok(count) => visit.bytes.extend_from_slice(&block[..count]),
                Err(error) => match error.kind() {
                    ErrorKind::WouldBlock => return self.read(&visit.bytes),
                    ErrorKind::Interrupted => {}
                    _ => return Heard::Gone,
                },
            }
            if visit.bytes.len() > MOST_BYTES {
                return Heard::All(Asked::Refused("431 Request Header Fields Too Large"));
            }
        }
    }

    fn read(&self, bytes: &[u8]) -> Heard {
        let mut headers = [httparse::EMPTY_HEADER; MOST_HEADERS];
        let mut request = httparse::Request::new(&mut headers);
        let start_of_the_body = match request.parse(bytes) {
            Ok(httparse::Status::Complete(at)) => at,
            Ok(httparse::Status::Partial) => return Heard::NotAllYet,
            Err(_) => return Heard::All(Asked::Refused("400 Bad Request")),
        };
        let header = |wanted: &str| {
            let mut found = request
                .headers
                .iter()
                .filter(|header| header.name.eq_ignore_ascii_case(wanted));
            let one = found.next().and_then(|one| str::from_utf8(one.value).ok());
            one.filter(|_| found.next().is_none())
        };
        if !header("host").is_some_and(|host| self.is_own_host(host)) {
            return Heard::All(Asked::Refused("421 Misdirected Request"));
        }
        let target = request.path.unwrap_or_default();
        let (path, query) = target.split_once('?').unwrap_or((target, ""));
        if path != self.callback.path {
            return Heard::All(Asked::Refused("404 Not Found"));
        }
        let text = match request.method {
            Some("GET") => query,
            Some("POST") if self.is_own_page(header("origin")) => {
                let length = header("content-length").and_then(|text| text.parse().ok());
                let body = &bytes[start_of_the_body..];
                match length {
                    Some(length) if body.len() < length => return Heard::NotAllYet,
                    Some(length) => str::from_utf8(&body[..length]).unwrap_or_default(),
                    None => return Heard::All(Asked::Refused("411 Length Required")),
                }
            }
            Some(_) | None => return Heard::All(Asked::Refused("405 Method Not Allowed")),
        };
        let pairs = pairs_in(text);
        Heard::All(if self.is_of_this_login(&pairs) {
            Asked::Answer(pairs)
        } else if request.method == Some("POST") {
            Asked::Refused(OF_ANOTHER_LOGIN)
        } else {
            Asked::Page
        })
    }

    fn is_of_this_login(&self, pairs: &[(String, String)]) -> bool {
        let mut states = pairs.iter().filter(|(name, _)| name == "state");
        let first = states.next().map(|(_, state)| state);
        first == Some(&self.state) && states.next().is_none()
    }

    fn is_own_host(&self, host: &str) -> bool {
        Address::of(&format!("http://{host}/")).is_ok_and(|asked| {
            (&asked.host, asked.port) == (&self.callback.host, self.callback.port)
        })
    }

    fn is_own_page(&self, origin: Option<&str>) -> bool {
        let host = origin.and_then(|origin| origin.strip_prefix("http://"));
        host.is_some_and(|host| self.is_own_host(host))
    }

    fn answer(&self, mut stream: TcpStream, asked: &Asked) {
        let (status, page) = match asked {
            Asked::Answer(_) => ("200 OK", self.page(false)),
            Asked::Page => ("200 OK", self.page(true)),
            Asked::Refused(status) => (*status, String::new()),
        };
        let script = hash(MessageDigest::sha256(), HAND_OVER.as_bytes())
            .map(|digest| encode_block(&digest))
            .unwrap_or_default();
        let head = format!(
            "HTTP/1.1 {status}\r\n\
             Content-Type: text/html; charset=utf-8\r\n\
             Content-Length: {}\r\n\
             Content-Security-Policy: default-src 'none'; connect-src 'self'; script-src 'sha256-{script}'; frame-ancestors 'none'; base-uri 'none'\r\n\
             Cache-Control: no-store\r\n\
             Referrer-Policy: no-referrer\r\n\
             X-Content-Type-Options: nosniff\r\n\
             Connection: close\r\n\r\n",
            page.len()
        );
        let is_ready = stream.set_nonblocking(false).is_ok()
            && stream.set_write_timeout(Some(TIME_TO_WRITE)).is_ok();
        if is_ready {
            let _ = stream.write_all(format!("{head}{page}").as_bytes());
        }
    }

    fn page(&self, hands_over: bool) -> String {
        let lines = |wanted: fn(&CallbackWords) -> &str| {
            let lines = self.words.iter().map(|words| {
                let (language, text) = (escaped(&words.language), escaped(wanted(words)));
                format!("<p lang=\"{language}\">{text}</p>")
            });
            lines.collect::<String>()
        };
        let received = lines(|words| &words.received);
        let start = "<!doctype html><meta charset=\"utf-8\"><meta name=\"color-scheme\" content=\"light dark\"><title>Pirap</title><main>";
        if hands_over {
            let nothing = lines(|words| &words.nothing);
            let another = lines(|words| &words.another);
            format!(
                "{start}<div id=\"received\" role=\"status\" hidden>{received}</div>\
                 <div id=\"nothing\" role=\"status\" hidden>{nothing}</div>\
                 <div id=\"another\" role=\"status\" hidden>{another}</div></main><script>{HAND_OVER}</script>"
            )
        } else {
            format!("{start}{received}</main>")
        }
    }
}

fn escaped(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('"', "&quot;")
}
