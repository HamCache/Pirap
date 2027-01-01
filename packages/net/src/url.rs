use std::fmt::Write as _;
use std::net::Ipv6Addr;

use idna::AsciiDenyList;
use pirap_application::ports::SendError;

use crate::wire::Target;

const NEVER_IN_A_URL: &[u8] = b"\"<>\\^`{|}";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Address {
    pub target: Target,
    pub login: Option<Login>,
}

#[derive(Clone, PartialEq, Eq)]
pub struct Login {
    pub username: Vec<u8>,
    pub password: Vec<u8>,
}

impl std::fmt::Debug for Login {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Login")
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Spelling {
    Encode,
    AsTyped,
}

impl Spelling {
    pub fn of(encode_url: bool) -> Self {
        if encode_url {
            Self::Encode
        } else {
            Self::AsTyped
        }
    }

    pub fn apply(self, part: &str) -> Result<String, SendError> {
        match self {
            Self::Encode => Ok(encode(part)),
            Self::AsTyped if part.bytes().any(breaks_the_request_line) => Err(bad(
                "it holds a space, a line break or a control character, and encoding is off",
            )),
            Self::AsTyped => Ok(part.to_owned()),
        }
    }
}

fn bad(reason: &str) -> SendError {
    SendError::BadUrl(reason.to_owned())
}

fn breaks_the_request_line(byte: u8) -> bool {
    byte <= b' ' || byte == 0x7f
}

fn encode(part: &str) -> String {
    let bytes = part.as_bytes();
    let mut encoded = String::with_capacity(bytes.len());
    for (index, &byte) in bytes.iter().enumerate() {
        let is_escape = byte == b'%'
            && matches!(bytes.get(index + 1..index + 3), Some(hex) if hex.iter().all(u8::is_ascii_hexdigit));
        let is_allowed = byte.is_ascii_graphic() && !NEVER_IN_A_URL.contains(&byte);
        if is_escape || (is_allowed && byte != b'%') {
            encoded.push(char::from(byte));
        } else {
            let _ = write!(encoded, "%{byte:02X}");
        }
    }
    encoded
}

pub fn decode(part: &str) -> Vec<u8> {
    let bytes = part.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while let Some(&byte) = bytes.get(index) {
        let escaped = (byte == b'%')
            .then(|| part.get(index + 1..index + 3))
            .flatten()
            .filter(|hex| hex.bytes().all(|digit| digit.is_ascii_hexdigit()))
            .and_then(|hex| u8::from_str_radix(hex, 16).ok());
        decoded.push(escaped.unwrap_or(byte));
        index += if escaped.is_some() { 3 } else { 1 };
    }
    decoded
}

pub fn read(url: &str, spelling: Spelling) -> Result<Address, SendError> {
    let url = url.trim();
    let (is_tls, rest) = match url.split_once("://") {
        Some((scheme, rest)) if is_scheme(scheme) => (is_tls(scheme)?, rest),
        Some(_) | None => (false, url),
    };
    let rest = rest.split_once('#').map_or(rest, |(before, _)| before);
    let end = rest.find(['/', '?']).unwrap_or(rest.len());
    let (authority, tail) = rest.split_at(end);
    let (login, place) = match authority.rsplit_once('@') {
        Some((login, place)) => (Some(read_login(login)), place),
        None => (None, authority),
    };
    let (host, port) = split_port(place)?;
    let (path, query) = match tail.split_once('?') {
        Some((path, query)) => (path, Some(query)),
        None => (tail, None),
    };
    let path = if path.is_empty() { "/" } else { path };
    Ok(Address {
        target: Target {
            is_tls,
            host: read_host(host)?,
            port: port.unwrap_or(if is_tls { 443 } else { 80 }),
            path: spelling.apply(path)?,
            query: query.map(|query| spelling.apply(query)).transpose()?,
        },
        login,
    })
}

fn is_scheme(text: &str) -> bool {
    text.starts_with(|first: char| first.is_ascii_alphabetic())
        && text
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"+-.".contains(&byte))
}

fn is_tls(scheme: &str) -> Result<bool, SendError> {
    if scheme.eq_ignore_ascii_case("https") {
        Ok(true)
    } else if scheme.eq_ignore_ascii_case("http") {
        Ok(false)
    } else {
        Err(bad("only http and https can be sent"))
    }
}

fn read_login(login: &str) -> Login {
    let (username, password) = login.split_once(':').unwrap_or((login, ""));
    Login {
        username: decode(username),
        password: decode(password),
    }
}

fn split_port(place: &str) -> Result<(&str, Option<u16>), SendError> {
    let port_from = if place.starts_with('[') {
        place.rfind(']').map(|end| end + 1)
    } else {
        place.find(':')
    }
    .unwrap_or(place.len());
    let (host, port) = place.split_at(port_from);
    match port.strip_prefix(':') {
        None if port.is_empty() => Ok((host, None)),
        Some("") => Ok((host, None)),
        Some(digits) if digits.bytes().all(|digit| digit.is_ascii_digit()) => digits
            .parse()
            .ok()
            .filter(|&port| port != 0)
            .map(|port| (host, Some(port)))
            .ok_or_else(|| bad("the port is not between 1 and 65535")),
        Some(_) | None => Err(bad("the port is not a number")),
    }
}

fn read_host(host: &str) -> Result<String, SendError> {
    if let Some(inside) = host.strip_prefix('[') {
        return inside
            .strip_suffix(']')
            .and_then(|address| address.parse::<Ipv6Addr>().ok())
            .map(|address| format!("[{address}]"))
            .ok_or_else(|| bad("the IPv6 address is not valid"));
    }
    let name = idna::domain_to_ascii_cow(host.as_bytes(), AsciiDenyList::URL)
        .map_err(|_| bad("the host name is not valid"))?;
    if name.is_empty() {
        return Err(bad("it has no host"));
    }
    Ok(name.into_owned())
}

pub fn names_a_place(location: &str) -> bool {
    let location = location.trim();
    !location.is_empty() && !location.starts_with('#')
}

pub fn resolve(base: &Target, location: &str) -> Result<Option<Target>, SendError> {
    let location = location.trim();
    if let Some((scheme, rest)) = location.split_once(':')
        && is_scheme(scheme)
    {
        if is_tls(scheme).is_err() {
            return Ok(None);
        }
        if !rest.starts_with("//") {
            return Err(bad("the redirect has no host"));
        }
        return Ok(Some(read(location, Spelling::Encode)?.target));
    }
    if location.starts_with("//") {
        let scheme = base.scheme();
        let target = read(&format!("{scheme}:{location}"), Spelling::Encode)?.target;
        return Ok(Some(target));
    }
    let location = location.split_once('#').map_or(location, |(kept, _)| kept);
    let (path, query) = match location.split_once('?') {
        Some((path, query)) => (path, Some(encode(query))),
        None => (location, None),
    };
    let (path, query) = if path.is_empty() {
        (base.path.clone(), query.or_else(|| base.query.clone()))
    } else if path.starts_with('/') {
        (without_dots(&encode(path)), query)
    } else {
        let folder = base.path.rfind('/').map_or("/", |end| &base.path[..=end]);
        (without_dots(&format!("{folder}{}", encode(path))), query)
    };
    Ok(Some(Target {
        path,
        query,
        ..base.clone()
    }))
}

fn without_dots(path: &str) -> String {
    let mut kept: Vec<&str> = Vec::new();
    let mut ends_in_a_folder = false;
    for segment in path.split('/').skip(1) {
        ends_in_a_folder = matches!(segment, "." | "..");
        match segment {
            "." => {}
            ".." => {
                kept.pop();
            }
            _ => kept.push(segment),
        }
    }
    if ends_in_a_folder {
        kept.push("");
    }
    format!("/{}", kept.join("/"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn target(url: &str) -> Target {
        read(url, Spelling::Encode).unwrap().target
    }

    fn joined(base: &str, location: &str) -> String {
        resolve(&target(base), location).unwrap().unwrap().url()
    }

    #[test]
    fn a_host_is_written_as_the_questions_and_the_secrets_know_it() {
        for host in [
            "[::1]",
            "[2001:DB8::0:1]",
            "[2001:db8:0:0:1:0:0:1]",
            "[1:0:0:2:0:0:0:3]",
            "[1:2:3:4:5:6:7:0]",
            "[::]",
            "[::FFFF:1.2.3.4]",
            "[::ffff:102:304]",
            "[::1.2.3.4]",
            "[64:ff9b::1.2.3.4]",
            "Shop.Example.com",
            "Bücher.test",
        ] {
            let known = pirap_domain::Address::of(&format!("http://{host}/")).unwrap();
            assert_eq!(read_host(host).unwrap(), known.host, "{host}");
        }
        for wrong in [
            "[1:2:3]",
            "[1::2::3]",
            "[:::]",
            "[12345::]",
            "[::1",
            "[1:2:3:4:5:6:7:8:9]",
        ] {
            assert!(read_host(wrong).is_err(), "{wrong}");
            let url = format!("http://{wrong}/");
            assert!(pirap_domain::Address::of(&url).is_err(), "{wrong}");
        }
    }

    #[test]
    fn a_url_without_a_scheme_is_http() {
        assert_eq!(target("localhost:3000/a").url(), "http://localhost:3000/a");
        assert_eq!(target("api.test").url(), "http://api.test/");
    }

    #[test]
    fn encoding_leaves_what_is_encoded_already() {
        assert_eq!(
            target("http://a.test/ก b%20c%zz?q=\"x y\"&f[a]=1&u=http://b/?").url(),
            "http://a.test/%E0%B8%81%20b%20c%25zz?q=%22x%20y%22&f[a]=1&u=http://b/?"
        );
    }

    #[test]
    fn a_host_in_another_script_becomes_punycode() {
        assert_eq!(target("http://พิราบ.test/").host, "xn--r3chp4di.test");
        assert_eq!(target("http://BÜCHER.test/").host, "xn--bcher-kva.test");
    }

    #[test]
    fn an_ipv6_host_keeps_its_brackets_and_its_port() {
        let target = target("http://[::1]:8080/x");
        assert_eq!((target.host.as_str(), target.port), ("[::1]", 8080));
    }

    #[test]
    fn a_url_that_cannot_be_sent_says_why_without_repeating_it() {
        for url in [
            "",
            "http://",
            "ftp://a.test/",
            "http://a.test:99999/",
            "http://a.test:x/",
            "http://a b/",
            "http://[::1/",
            "http://hidden:hunter2@a%b/",
        ] {
            let error = read(url, Spelling::Encode).unwrap_err();
            assert!(matches!(&error, SendError::BadUrl(_)), "{url}: {error:?}");
            assert!(!error.to_string().contains("hunter2"));
        }
    }

    #[test]
    fn a_login_in_the_url_leaves_the_target() {
        let address = read("http://ann:p%40ss@a.test/x", Spelling::Encode).unwrap();
        assert_eq!(address.target.url(), "http://a.test/x");
        let login = address.login.unwrap();
        assert_eq!(
            (login.username, login.password),
            (b"ann".to_vec(), b"p@ss".to_vec())
        );
    }

    #[test]
    fn a_redirect_is_read_from_where_it_came() {
        let base = "http://a.test:81/one/two?x=1";
        assert_eq!(joined(base, "three"), "http://a.test:81/one/three");
        assert_eq!(joined(base, "../up/./x y"), "http://a.test:81/up/x%20y");
        assert_eq!(joined(base, "/root#part"), "http://a.test:81/root");
        assert_eq!(joined(base, "?y=2"), "http://a.test:81/one/two?y=2");
        assert_eq!(joined(base, "//b.test/z"), "http://b.test/z");
        assert_eq!(joined(base, "https://b.test"), "https://b.test/");
        assert_eq!(joined(base, "../../.."), "http://a.test:81/");
        assert_eq!(resolve(&target(base), "myapp://done").unwrap(), None);
    }
}
