use pirap_application::ports::{Payload, SendError, SendOrder};

use crate::body::{Outgoing, content_type_of, form_text};
use crate::url::{Spelling, read};
use crate::wire::{Body, Target};

pub type Headers = Vec<(String, String)>;

const USER_AGENT: &str = concat!("Pirap/", env!("CARGO_PKG_VERSION"));
const ACCEPT_ENCODING: &str = "gzip, br, zstd, deflate";
const KEEP_ALIVE: &str = "keep-alive";
const CHUNKED: &str = "chunked";
const METHODS_WITH_A_BODY: [&str; 3] = ["POST", "PUT", "PATCH"];
const ABOUT_THE_BODY: [&str; 6] = [
    "Content-Type",
    "Content-Length",
    "Content-Encoding",
    "Content-Language",
    "Content-Location",
    "Transfer-Encoding",
];
const ONLY_FOR_THIS_ORIGIN: [&str; 4] = ["Authorization", "Cookie", "Host", "Proxy-Authorization"];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AddedHeader {
    pub name: &'static str,
    pub value: AddedValue,
    pub state: AddedState,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AddedValue {
    Text(String),
    FoundWhenSent,
    FromTheCookies,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AddedState {
    Sent,
    TurnedOff,
    Replaced,
}

#[must_use]
pub fn added_headers(order: &SendOrder) -> Vec<AddedHeader> {
    let host = read(&order.url, Spelling::Encode).map_or(AddedValue::FoundWhenSent, |address| {
        AddedValue::Text(address.target.authority())
    });
    let text = |value: &str| Some(AddedValue::Text(value.to_owned()));
    let content_type = match &order.payload {
        Payload::Empty => None,
        Payload::Bytes { content_type, .. } => content_type.clone().map(AddedValue::Text),
        Payload::Form(_) => text("application/x-www-form-urlencoded"),
        Payload::Multipart(_) => text("multipart/form-data"),
        Payload::Attached(path) => text(content_type_of(path)),
    };
    let size = match &order.payload {
        Payload::Empty => Some(0),
        Payload::Bytes { bytes, .. } => Some(bytes.len()),
        Payload::Form(rows) => Some(form_text(rows).len()),
        Payload::Multipart(_) | Payload::Attached(_) => None,
    };
    let length = match size {
        Some(0) if !may_have_a_body(&order.method) => None,
        Some(size) => Some(AddedValue::Text(size.to_string())),
        None => Some(AddedValue::FoundWhenSent),
    };
    [
        ("Host", Some(host)),
        ("User-Agent", text(USER_AGENT)),
        ("Accept", text("*/*")),
        ("Accept-Encoding", text(ACCEPT_ENCODING)),
        ("Connection", text(KEEP_ALIVE)),
        ("Content-Type", content_type),
        ("Content-Length", length),
        (
            "Cookie",
            order.cookies.as_ref().map(|_| AddedValue::FromTheCookies),
        ),
    ]
    .into_iter()
    .filter_map(|(name, value)| {
        let state = if find(&order.headers, name).is_some() {
            AddedState::Replaced
        } else if is_named(&order.added_headers_off, name) {
            AddedState::TurnedOff
        } else {
            AddedState::Sent
        };
        Some(AddedHeader {
            name,
            value: value?,
            state,
        })
    })
    .collect()
}

fn may_have_a_body(method: &str) -> bool {
    METHODS_WITH_A_BODY.contains(&method)
}

fn is_named(names: &[String], wanted: &str) -> bool {
    names
        .iter()
        .any(|name| name.trim().eq_ignore_ascii_case(wanted))
}

pub fn find<'a>(headers: &'a [(String, String)], wanted: &str) -> Option<&'a str> {
    headers
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case(wanted))
        .map(|(_, value)| value.as_str())
}

pub fn all<'a>(headers: &'a [(String, String)], wanted: &'a str) -> impl Iterator<Item = &'a str> {
    headers
        .iter()
        .filter(move |(name, _)| name.eq_ignore_ascii_case(wanted))
        .map(|(_, value)| value.as_str())
}

pub fn has_word(headers: &[(String, String)], name: &str, word: &str) -> bool {
    all(headers, name)
        .flat_map(|value| value.split(','))
        .any(|value| value.trim().eq_ignore_ascii_case(word))
}

pub fn is_chunked(headers: &[(String, String)]) -> bool {
    has_word(headers, "Transfer-Encoding", CHUNKED)
}

pub fn drop_what_describes_the_body(headers: &mut Headers) {
    drop_named(headers, &ABOUT_THE_BODY);
}

pub fn drop_what_belongs_to_the_origin(headers: &mut Headers) {
    drop_named(headers, &ONLY_FOR_THIS_ORIGIN);
}

pub fn drop_named(headers: &mut Headers, names: &[impl AsRef<str>]) {
    headers.retain(|(name, _)| {
        !names
            .iter()
            .any(|dropped| name.eq_ignore_ascii_case(dropped.as_ref().trim()))
    });
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Version {
    One,
    Two,
}

pub struct Draft<'a> {
    pub method: &'a str,
    pub target: &'a Target,
    pub typed: &'a [(String, String)],
    pub off: &'a [String],
    pub body: &'a Outgoing,
    pub cookie: Option<String>,
    pub referer: Option<String>,
    pub version: Version,
}

impl Draft<'_> {
    pub fn headers(self) -> Headers {
        let is_added = |name: &str| find(self.typed, name).is_none() && !is_named(self.off, name);
        let mut headers = Headers::new();
        if is_added("Host") {
            headers.push(("Host".to_owned(), self.target.authority()));
        }
        headers.extend(self.typed.iter().cloned());
        complete_the_boundary(&mut headers, self.body);
        let mut add = |name: &str, value: Option<String>| {
            if let Some(value) = value.filter(|_| is_added(name)) {
                headers.push((name.to_owned(), value));
            }
        };
        add("User-Agent", Some(USER_AGENT.to_owned()));
        add("Accept", Some("*/*".to_owned()));
        add("Accept-Encoding", Some(ACCEPT_ENCODING.to_owned()));
        if self.version == Version::One {
            add("Connection", Some(KEEP_ALIVE.to_owned()));
        }
        add("Content-Type", self.body.content_type().map(str::to_owned));
        let has_length = !self.body.is_empty() || may_have_a_body(self.method);
        if find(self.typed, "Transfer-Encoding").is_none() {
            add(
                "Content-Length",
                has_length.then(|| self.body.size().to_string()),
            );
        }
        add("Cookie", self.cookie);
        add("Referer", self.referer);
        let is_framed = find(&headers, "Content-Length").is_some() || is_chunked(&headers);
        if self.version == Version::One && !self.body.is_empty() && !is_framed {
            headers.push(("Transfer-Encoding".to_owned(), CHUNKED.to_owned()));
        }
        headers
    }
}

fn complete_the_boundary(headers: &mut Headers, body: &Outgoing) {
    let made = body
        .content_type()
        .and_then(|made| made.split_once("boundary="));
    let Some((_, boundary)) = made else {
        return;
    };
    for (name, value) in headers {
        if name.eq_ignore_ascii_case("Content-Type")
            && value.to_ascii_lowercase().starts_with("multipart/")
            && boundary_in(value).is_none()
        {
            *value = format!("{value}; boundary={boundary}");
        }
    }
}

pub fn boundary_in(content_type: &str) -> Option<&str> {
    let (_, value) = content_type
        .split(';')
        .skip(1)
        .filter_map(|word| word.split_once('='))
        .find(|(name, _)| name.trim().eq_ignore_ascii_case("boundary"))?;
    let value = value.trim().trim_matches('"');
    let is_usable = !value.is_empty()
        && value
            .bytes()
            .all(|byte| byte.is_ascii_graphic() && byte != b'"');
    is_usable.then_some(value)
}

pub fn check(headers: &[(String, String)]) -> Result<(), SendError> {
    for (name, value) in headers {
        let breaks_the_line = |byte: u8| (byte < b' ' && byte != b'\t') || byte == 0x7f;
        if !is_token(name) || value.bytes().any(breaks_the_line) {
            return Err(SendError::BadHeader(name.clone()));
        }
    }
    Ok(())
}

pub fn is_token(text: &str) -> bool {
    !text.is_empty()
        && text
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&byte))
}

pub fn text_of(value: &[u8]) -> String {
    match std::str::from_utf8(value) {
        Ok(text) => text.to_owned(),
        Err(_) => value.iter().copied().map(char::from).collect(),
    }
}
