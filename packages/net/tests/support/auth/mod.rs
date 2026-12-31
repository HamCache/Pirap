pub mod aws;
pub mod basic;
pub mod digest;
pub mod edgegrid;
pub mod hawk;
pub mod jwt;
pub mod ntlm;
pub mod oauth1;
pub mod text;

use openssl::hash::{MessageDigest, hash};

pub type Verdict = Result<(), String>;
type Pair = (Vec<u8>, Vec<u8>);

#[derive(Debug, Clone)]
pub struct Received {
    pub is_tls: bool,
    pub method: String,
    pub target: String,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl Received {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.all(name).into_iter().next()
    }

    pub fn all(&self, name: &str) -> Vec<&str> {
        self.headers
            .iter()
            .filter(|(known, _)| known.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
            .collect()
    }

    pub fn path(&self) -> &str {
        self.target.split('?').next().unwrap_or_default()
    }

    fn query(&self) -> Vec<Pair> {
        let query = self.target.split_once('?').map(|(_, query)| query);
        decoded_pairs(query.unwrap_or_default().as_bytes())
    }

    pub fn query_values(&self, name: &str) -> Vec<String> {
        self.query()
            .into_iter()
            .filter(|(known, _)| known == name.as_bytes())
            .map(|(_, value)| String::from_utf8(value).unwrap_or_else(|_| "not UTF-8".to_owned()))
            .collect()
    }

    pub fn query_value(&self, name: &str) -> Option<String> {
        self.query_values(name).into_iter().next()
    }

    fn login(&self, scheme: &str) -> Result<&str, String> {
        let all = self.all("authorization");
        let [value] = all.as_slice() else {
            return Err(format!("{} Authorization headers", all.len()));
        };
        let (written, rest) = value.split_once(' ').ok_or("no scheme")?;
        if written != scheme {
            return Err(format!("the scheme is {written}, not {scheme}"));
        }
        Ok(rest)
    }

    fn scheme(&self) -> &'static str {
        if self.is_tls { "https" } else { "http" }
    }

    fn media_type(&self) -> String {
        let written = self.header("content-type").unwrap_or_default();
        let end = written.find(';').unwrap_or(written.len());
        written[..end].trim().to_lowercase()
    }

    fn host_and_port(&self) -> Result<(String, u16), String> {
        let host = self.header("host").ok_or("no Host header")?.to_lowercase();
        let usual = if self.is_tls { 443 } else { 80 };
        let after_the_brackets = host.rfind(']').map_or(0, |at| at + 1);
        match host[after_the_brackets..].find(':') {
            None => Ok((host, usual)),
            Some(colon) => {
                let at = after_the_brackets + colon;
                let port = host[at + 1..].parse().map_err(|_| "a wrong port")?;
                Ok((host[..at].to_owned(), port))
            }
        }
    }
}

fn same(what: &str, sent: &str, right: &str) -> Verdict {
    if sent == right {
        Ok(())
    } else {
        Err(format!("the {what} is {sent}, not {right}"))
    }
}

fn hashed(kind: MessageDigest, data: &[u8]) -> Result<Vec<u8>, String> {
    let digest = hash(kind, data).map_err(|error| error.to_string())?;
    Ok(digest.to_vec())
}

fn keyed(kind: MessageDigest, key: &[u8], data: &[u8]) -> Result<Vec<u8>, String> {
    let mut block = if key.len() > kind.block_size() {
        hashed(kind, key)?
    } else {
        key.to_vec()
    };
    block.resize(kind.block_size(), 0);
    let mut inner: Vec<u8> = block.iter().map(|byte| byte ^ 0x36).collect();
    inner.extend(data);
    let mut outer: Vec<u8> = block.iter().map(|byte| byte ^ 0x5c).collect();
    outer.extend(hashed(kind, &inner)?);
    hashed(kind, &outer)
}

fn to_hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn to_base64(bytes: &[u8]) -> String {
    openssl::base64::encode_block(bytes)
}

fn base64_bytes(text: &str) -> Result<Vec<u8>, String> {
    openssl::base64::decode_block(text).map_err(|_| "not Base64".to_owned())
}

fn decoded(text: &[u8]) -> Vec<u8> {
    let mut bytes = Vec::new();
    let mut parts = text.split(|byte| *byte == b'%');
    bytes.extend(parts.next().unwrap_or_default());
    for part in parts {
        let code = part
            .get(..2)
            .and_then(|code| std::str::from_utf8(code).ok())
            .and_then(|code| u8::from_str_radix(code, 16).ok());
        match code {
            Some(byte) => {
                bytes.push(byte);
                bytes.extend(&part[2..]);
            }
            None => {
                bytes.push(b'%');
                bytes.extend(part);
            }
        }
    }
    bytes
}

fn decoded_pairs(text: &[u8]) -> Vec<Pair> {
    let mut pairs = Vec::new();
    for pair in text.split(|byte| *byte == b'&') {
        if pair.is_empty() {
            continue;
        }
        let equals = pair.iter().position(|byte| *byte == b'=');
        let (name, value) = match equals {
            Some(at) => (&pair[..at], &pair[at + 1..]),
            None => (pair, &[][..]),
        };
        let plain = |part: &[u8]| {
            let words: Vec<&[u8]> = part.split(|byte| *byte == b'+').collect();
            decoded(&words.join(&b"%20"[..]))
        };
        pairs.push((plain(name), plain(value)));
    }
    pairs
}

fn encoded(text: impl AsRef<[u8]>) -> String {
    text.as_ref()
        .iter()
        .map(|byte| match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                char::from(*byte).to_string()
            }
            other => format!("%{other:02X}"),
        })
        .collect()
}

fn attributes(text: &str) -> Vec<(String, String)> {
    let mut found = Vec::new();
    let mut letters = text.chars().peekable();
    loop {
        while letters
            .next_if(|letter| matches!(letter, ' ' | ','))
            .is_some()
        {}
        let mut name = String::new();
        while let Some(letter) = letters.next_if(|letter| *letter != '=') {
            name.push(letter);
        }
        if letters.next().is_none() {
            return found;
        }
        let mut value = String::new();
        if letters.next_if_eq(&'"').is_some() {
            while let Some(letter) = letters.next() {
                match letter {
                    '"' => break,
                    '\\' => value.extend(letters.next()),
                    other => value.push(other),
                }
            }
        } else {
            while let Some(letter) = letters.next_if(|letter| *letter != ',') {
                value.push(letter);
            }
        }
        found.push((name, value));
    }
}

fn attribute(found: &[(String, String)], name: &str) -> Option<String> {
    let found = found.iter().find(|(known, _)| known == name);
    found.map(|(_, value)| value.clone())
}

fn needed(found: &[(String, String)], name: &str) -> Result<String, String> {
    attribute(found, name).ok_or_else(|| format!("no {name}"))
}
