use std::fmt;

use idna::AsciiDenyList;

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Address {
    pub is_tls: bool,
    pub host: String,
    pub port: u16,
    pub path: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum AddressError {
    #[error("the URL is empty")]
    Empty,
    #[error("the URL starts with neither http nor https")]
    Scheme,
    #[error("the URL has no host that can be used")]
    Host,
    #[error("the port of the URL is not a number up to 65535")]
    Port,
}

pub(crate) const LONGEST_HOST: usize = 1024;

pub(crate) fn names_a_port(rest: &str) -> bool {
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let place = authority.rsplit(['@', ']']).next().unwrap_or_default();
    place.contains(':')
}

impl Address {
    pub fn of(url: &str) -> Result<Self, AddressError> {
        let url = url.trim();
        if url.is_empty() {
            return Err(AddressError::Empty);
        }
        let (scheme, rest) = url.split_once("://").ok_or(AddressError::Scheme)?;
        let is_tls = match scheme.to_ascii_lowercase().as_str() {
            "http" => false,
            "https" => true,
            _ => return Err(AddressError::Scheme),
        };
        let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
        let (authority, target) = rest.split_at(end);
        let place = match authority.split_once('@') {
            Some((_, place)) => place,
            None => authority,
        };
        let (host, port) = match place.strip_prefix('[') {
            Some(inside) => {
                let (host, after) = inside.split_once(']').ok_or(AddressError::Host)?;
                (format!("[{host}]"), after)
            }
            None => {
                let end = place.find(':').unwrap_or(place.len());
                (place[..end].to_owned(), &place[end..])
            }
        };
        let is_usable = |c: char| !matches!(c, '@' | '%' | '<' | '>' | '^' | '|' | '"');
        let is_plain = |c: char| is_usable(c) && !c.is_whitespace() && !c.is_control();
        if host.is_empty() || authority.contains('\\') || !host.chars().all(is_plain) {
            return Err(AddressError::Host);
        }
        let host = ascii_name(&host).ok_or(AddressError::Host)?;
        let host = host.trim_end_matches('.').to_owned();
        if host.is_empty() {
            return Err(AddressError::Host);
        }
        let port = match port {
            "" | ":" if is_tls => 443,
            "" | ":" => 80,
            written => {
                let digits = written.strip_prefix(':').ok_or(AddressError::Port)?;
                let is_a_number = digits.bytes().all(|byte| byte.is_ascii_digit());
                let number = digits.parse().ok().filter(|_| is_a_number);
                number.ok_or(AddressError::Port)?
            }
        };
        let path = target.split(['?', '#']).next().unwrap_or_default();
        Ok(Self {
            is_tls,
            host,
            port,
            path: if path.is_empty() { "/" } else { path }.to_owned(),
        })
    }

    pub fn is_on_this_computer(&self) -> bool {
        self.host == "localhost"
            || self.host.ends_with(".localhost")
            || self.host == "[::1]"
            || ip_v4(&self.host).is_some_and(|[first, ..]| first == 127)
    }

    pub fn has_a_number_as_host(&self) -> bool {
        self.host.starts_with('[') || ip_v4(&self.host).is_some()
    }
}

pub(crate) fn ascii_name(host: &str) -> Option<String> {
    if host.len() > LONGEST_HOST {
        return None;
    }
    if let Some(inside) = host.strip_prefix('[') {
        let groups = groups_of_an_ip_v6(inside.strip_suffix(']')?)?;
        return Some(format!("[{}]", shortest_ip_v6(groups)));
    }
    let name = idna::domain_to_ascii_cow(host.as_bytes(), AsciiDenyList::URL).ok()?;
    Some(name.into_owned())
}

pub(crate) fn name_in_its_script(host: &str) -> Option<String> {
    let (name, problems) = idna::domain_to_unicode(host);
    (problems.is_ok() && name != host).then_some(name)
}

pub(crate) fn ip_v4(host: &str) -> Option<[u8; 4]> {
    let parts: Vec<u8> = host
        .split('.')
        .map(|part| part.parse().ok())
        .collect::<Option<_>>()?;
    parts.try_into().ok()
}

fn groups_in(part: &str) -> Option<Vec<u16>> {
    if part.is_empty() {
        return Some(Vec::new());
    }
    let count = part.split(':').count();
    let mut groups = Vec::new();
    for (index, written) in part.split(':').enumerate() {
        let is_last = index + 1 == count;
        if let Some([a, b, c, d]) = ip_v4(written).filter(|_| is_last) {
            groups.extend([u16::from_be_bytes([a, b]), u16::from_be_bytes([c, d])]);
            continue;
        }
        let is_a_group = written.len() <= 4 && written.bytes().all(|byte| byte.is_ascii_hexdigit());
        groups.push(
            u16::from_str_radix(written, 16)
                .ok()
                .filter(|_| is_a_group)?,
        );
    }
    Some(groups)
}

fn groups_of_an_ip_v6(written: &str) -> Option<[u16; 8]> {
    let Some((start, end)) = written.split_once("::") else {
        return groups_in(written)?.try_into().ok();
    };
    let (mut groups, end) = (groups_in(start)?, groups_in(end)?);
    let zeros = 8_usize.checked_sub(groups.len() + end.len())?;
    groups.extend(std::iter::repeat_n(0, zeros));
    groups.extend(end);
    groups.try_into().ok()
}

fn shortest_ip_v6(groups: [u16; 8]) -> String {
    if let [0, 0, 0, 0, 0, 0xffff, first, last] = groups {
        let ([a, b], [c, d]) = (first.to_be_bytes(), last.to_be_bytes());
        return format!("::ffff:{a}.{b}.{c}.{d}");
    }
    let written = |groups: &[u16]| {
        let groups: Vec<String> = groups.iter().map(|group| format!("{group:x}")).collect();
        groups.join(":")
    };
    let zeros_from = |start: usize| {
        groups[start..]
            .iter()
            .take_while(|&&group| group == 0)
            .count()
    };
    let (length, start) = (0..8)
        .map(|start| (zeros_from(start), start))
        .max_by_key(|&(length, start)| (length, 8 - start))
        .unwrap_or_default();
    if length < 2 {
        return written(&groups);
    }
    let (before, after) = (&groups[..start], &groups[start + length..]);
    format!("{}::{}", written(before), written(after))
}

impl fmt::Display for Address {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{}", self.host, self.port)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_host_and_the_port_are_the_ones_a_client_goes_to() {
        for (url, is_tls, place, path) in [
            (
                "http://localhost:3000/a/b?c=/d#e",
                false,
                "localhost:3000",
                "/a/b",
            ),
            ("HTTPS://API.Example.com", true, "api.example.com:443", "/"),
            ("http://a.test?x=1", false, "a.test:80", "/"),
            ("https://ann:p%40ss@a.test:8443/", true, "a.test:8443", "/"),
            ("http://[::1]:81/x", false, "[::1]:81", "/x"),
            ("http://[2001:DB8::0:1]/", false, "[2001:db8::1]:80", "/"),
            (
                "http://[::FFFF:127.0.0.1]/",
                false,
                "[::ffff:127.0.0.1]:80",
                "/",
            ),
            ("http://a.test./", false, "a.test:80", "/"),
            ("http://a.test:/x", false, "a.test:80", "/x"),
            ("https://ร้าน.ไทย/", true, "xn--q3ct9b5e.xn--o3cw4h:443", "/"),
        ] {
            let address = Address::of(url).unwrap();
            assert_eq!(address.is_tls, is_tls, "{url}");
            assert_eq!(address.to_string(), place, "{url}");
            assert_eq!(address.path, path, "{url}");
        }
    }

    #[test]
    fn a_host_in_another_script_is_the_same_place_in_every_spelling() {
        for url in [
            "https://bücher.test/",
            "https://BÜCHER.test/",
            "https://bu\u{308}cher.test/",
            "https://bücher。test/",
            "https://xn--bcher-kva.test/",
            "https://XN--BCHER-KVA.TEST/",
        ] {
            let address = Address::of(url).unwrap();
            assert_eq!(address.host, "xn--bcher-kva.test", "{url}");
        }
        assert_eq!(
            name_in_its_script("xn--bcher-kva.test").as_deref(),
            Some("bücher.test")
        );
        for plain in ["a.test", "[::1]", "127.0.0.1", "xn--zz.test"] {
            assert_eq!(name_in_its_script(plain), None, "{plain}");
        }
        let digits = Address::of("http://１２７.0.0.1/").unwrap();
        assert_eq!(digits.host, "127.0.0.1");
        for url in ["http://good.test\u{ff0f}evil.test/", "http://\u{ad}/"] {
            assert_eq!(Address::of(url), Err(AddressError::Host), "{url}");
        }
    }

    #[test]
    fn a_url_that_two_clients_read_in_two_ways_is_refused() {
        for (url, error) in [
            ("", AddressError::Empty),
            ("localhost:3000", AddressError::Scheme),
            ("ftp://a.test", AddressError::Scheme),
            ("http://", AddressError::Host),
            ("http://good.test\\@evil.test/", AddressError::Host),
            ("http://a@b@c.test/", AddressError::Host),
            ("http://good%2etest/", AddressError::Host),
            ("http://a b.test/", AddressError::Host),
            ("http://a.test\n/", AddressError::Host),
            ("http://[::1/", AddressError::Host),
            ("http://a.test:70000/", AddressError::Port),
            ("http://a.test:80x/", AddressError::Port),
            ("http://a.test:+80/", AddressError::Port),
            ("http://[::1]80/", AddressError::Port),
            ("http://[::1]8/", AddressError::Port),
        ] {
            assert_eq!(Address::of(url), Err(error), "{url:?}");
        }
    }

    #[test]
    fn this_computer_has_several_names() {
        let is_here = |host: &str| {
            let address = Address::of(&format!("http://{host}/")).unwrap();
            address.is_on_this_computer()
        };
        for host in [
            "localhost",
            "api.localhost",
            "127.0.0.1",
            "127.9.9.9",
            "[::1]",
        ] {
            assert!(is_here(host), "{host}");
        }
        for host in ["localhost.test", "128.0.0.1", "127.0.0.1.test", "[::2]"] {
            assert!(!is_here(host), "{host}");
        }
    }
}
