mod aws;
mod digest;
mod edgegrid;
mod hawk;
mod jwt;
mod ntlm;
mod oauth1;
mod simple;
#[path = "../../../tests/support/auth/mod.rs"]
mod support;

use openssl::hash::MessageDigest;
use pirap_application::ports::{Credentials, SendError};
use pirap_domain::SecretValue;

use super::{Moment, Next, Signer};
use crate::wire::{Body, Target, Unsigned};
use support::{Received, Verdict};

const NOON: Moment = Moment {
    unix_millis: 1_440_938_160_000,
    random: [0xab; 32],
};
const FORM: &str = "application/x-www-form-urlencoded";

#[derive(Default)]
struct Memory {
    bytes: Vec<u8>,
    content_type: Option<&'static str>,
    form: Option<Vec<(String, String)>>,
}

impl Memory {
    fn text(content_type: &'static str, text: &str) -> Self {
        Self {
            bytes: text.as_bytes().to_vec(),
            content_type: Some(content_type),
            form: None,
        }
    }

    fn form(encoded: &str, pairs: &[(&str, &str)]) -> Self {
        Self {
            form: Some(owned(pairs)),
            ..Self::text(FORM, encoded)
        }
    }
}

impl Body for Memory {
    fn size(&self) -> u64 {
        self.bytes.len() as u64
    }

    fn content_type(&self) -> Option<&str> {
        self.content_type
    }

    fn digest(&self, kind: MessageDigest) -> Result<Vec<u8>, SendError> {
        Ok(openssl::hash::hash(kind, &self.bytes).unwrap().to_vec())
    }

    fn first_bytes(&self, most: usize) -> Result<Vec<u8>, SendError> {
        Ok(self.bytes[..self.bytes.len().min(most)].to_vec())
    }

    fn form(&self) -> Option<&[(String, String)]> {
        self.form.as_deref()
    }
}

fn owned(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
    let owned = |(name, value): &(&str, &str)| ((*name).to_owned(), (*value).to_owned());
    pairs.iter().map(owned).collect()
}

fn secret(text: &str) -> SecretValue {
    SecretValue::new(text)
}

fn target(url: &str) -> Target {
    let (scheme, rest) = url.split_once("://").unwrap();
    let is_tls = scheme == "https";
    let (authority, path) = rest.split_at(rest.find('/').unwrap_or(rest.len()));
    let (host, port) = match authority.split_once(':') {
        Some((host, port)) => (host, port.parse().unwrap()),
        None => (authority, if is_tls { 443 } else { 80 }),
    };
    let (path, query) = match path.split_once('?') {
        Some((path, query)) => (path, Some(query.to_owned())),
        None => (path, None),
    };
    Target {
        is_tls,
        host: host.to_owned(),
        port,
        path: path.to_owned(),
        query,
    }
}

fn request<'a>(
    method: &str,
    url: &str,
    headers: &[(&str, &str)],
    body: &'a Memory,
) -> Unsigned<'a> {
    Unsigned {
        method: method.to_owned(),
        target: target(url),
        headers: owned(headers),
        typed: headers.iter().map(|(name, _)| (*name).to_owned()).collect(),
        body,
    }
}

fn on_the_wire(request: &Unsigned<'_>, body: &Memory) -> Received {
    let mut headers = request.headers.clone();
    let has = |headers: &[(String, String)], name: &str| {
        headers
            .iter()
            .any(|(known, _)| known.eq_ignore_ascii_case(name))
    };
    let target = &request.target;
    if !has(&headers, "host") {
        let is_usual = target.port == if target.is_tls { 443 } else { 80 };
        let host = if is_usual {
            target.host.clone()
        } else {
            format!("{}:{}", target.host, target.port)
        };
        headers.push(("Host".to_owned(), host));
    }
    if let Some(kind) = body.content_type
        && !has(&headers, "content-type")
    {
        headers.push(("Content-Type".to_owned(), kind.to_owned()));
    }
    let path = if target.path.is_empty() {
        "/"
    } else {
        &target.path
    };
    let query = target.query.as_ref().map(|query| format!("?{query}"));
    Received {
        is_tls: target.is_tls,
        method: request.method.clone(),
        target: format!("{path}{}", query.unwrap_or_default()),
        headers,
        body: body.bytes.clone(),
    }
}

fn signed(credentials: Credentials, mut request: Unsigned<'_>, body: &Memory) -> Received {
    let mut signer = Signer::new(credentials);
    signer.sign(&mut request, &NOON).unwrap();
    on_the_wire(&request, body)
}

fn header(credentials: Credentials, request: Unsigned<'_>) -> String {
    let received = signed(credentials, request, &Memory::default());
    received.header("authorization").unwrap().to_owned()
}

fn refusal(credentials: Credentials) -> String {
    let body = Memory::default();
    let mut request = request("GET", "https://api.test/", &[], &body);
    match Signer::new(credentials).sign(&mut request, &NOON) {
        Err(SendError::BadCredentials(reason)) => reason,
        other => panic!("{other:?}"),
    }
}

fn refuses_another_path(received: &Received, check: impl Fn(&Received) -> Verdict) {
    assert_eq!(check(received), Ok(()));
    let mut changed = received.clone();
    changed.target = changed.target.replacen('/', "/x", 1);
    assert!(check(&changed).is_err(), "another path was accepted");
    let mut changed = received.clone();
    changed.method = "DELETE".to_owned();
    assert!(check(&changed).is_err(), "another method was accepted");
}

fn refuses_another_body(received: &Received, check: impl Fn(&Received) -> Verdict) {
    assert_eq!(check(received), Ok(()));
    let mut changed = received.clone();
    changed.body.push(b'!');
    assert!(check(&changed).is_err(), "another body was accepted");
}

fn unauthorized(signer: &mut Signer, challenge: &(String, String)) -> Next {
    signer.answer(401, std::slice::from_ref(challenge)).unwrap()
}
