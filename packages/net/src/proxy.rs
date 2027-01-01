use std::net::IpAddr;
use std::str::FromStr;

use openssl::base64::encode_block;
use pirap_application::ports::{Proxy, SendError};
use pirap_domain::SecretValue;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

use crate::h1::{AnyIo, Wire, request_head};
use crate::url::{Login, Spelling, read};
use crate::wire::{Target, without_the_final_dot};

const SOCKS_PORT: u16 = 1080;
const LONGEST_PATTERN: usize = 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Route {
    Direct,
    Through(ProxyServer),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProxyServer {
    pub kind: ProxyKind,
    pub host: String,
    pub port: u16,
    login: Option<(SecretValue, SecretValue)>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProxyKind {
    Http,
    Https,
    Socks5,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SystemProxies {
    pub http: Option<String>,
    pub https: Option<String>,
    pub socks: Option<String>,
    pub exceptions: Vec<String>,
    pub leaves_out_simple_names: bool,
}

impl SystemProxies {
    #[must_use]
    pub fn from_scutil(text: &str) -> Self {
        let mut facts: Vec<(&str, &str)> = Vec::new();
        let mut exceptions = Vec::new();
        let mut is_in_the_exceptions = false;
        for line in text.lines().map(str::trim) {
            if line == "}" {
                is_in_the_exceptions = false;
                continue;
            }
            let Some((key, value)) = line.split_once(" : ") else {
                continue;
            };
            if is_in_the_exceptions {
                exceptions.push(value.trim().to_owned());
            } else if key == "ExceptionsList" {
                is_in_the_exceptions = true;
            } else {
                facts.push((key, value.trim()));
            }
        }
        let fact = |wanted: &str| {
            facts
                .iter()
                .find(|(key, _)| *key == wanted)
                .map(|(_, value)| *value)
        };
        let server = |name: &str| {
            let is_on = fact(&format!("{name}Enable")) == Some("1");
            let host = fact(&format!("{name}Proxy")).filter(|host| is_on && !host.is_empty())?;
            let host = if host.contains(':') {
                format!("[{host}]")
            } else {
                host.to_owned()
            };
            Some(match fact(&format!("{name}Port")) {
                Some(port) => format!("{host}:{port}"),
                None => host,
            })
        };
        Self {
            http: server("HTTP"),
            https: server("HTTPS"),
            socks: server("SOCKS"),
            exceptions,
            leaves_out_simple_names: fact("ExcludeSimpleHostnames") == Some("1"),
        }
    }
}

pub fn route(
    target: &Target,
    proxy: &Proxy,
    system: impl FnOnce() -> SystemProxies,
) -> Result<Route, SendError> {
    match proxy {
        Proxy::Off => Ok(Route::Direct),
        Proxy::Custom {
            url,
            username,
            password,
            bypass,
        } => {
            if is_left_out(bypass, target) {
                return Ok(Route::Direct);
            }
            let mut server = ProxyServer::read(url)?;
            if !username.is_empty() {
                server.login = Some((SecretValue::new(username.clone()), password.clone()));
            }
            Ok(Route::Through(server))
        }
        Proxy::System => {
            if is_this_machine(target.bare_host()) {
                return Ok(Route::Direct);
            }
            let system = system();
            let is_simple = !without_the_final_dot(&target.host).contains(['.', ':']);
            if is_left_out(&system.exceptions, target)
                || (system.leaves_out_simple_names && is_simple)
            {
                return Ok(Route::Direct);
            }
            let of_the_scheme = if target.is_tls {
                &system.https
            } else {
                &system.http
            };
            let server = match (of_the_scheme, &system.socks) {
                (Some(server), _) => ProxyServer::read(server)?,
                (None, Some(server)) => ProxyServer::read(&format!("socks5://{server}"))?,
                (None, None) => return Ok(Route::Direct),
            };
            Ok(Route::Through(server))
        }
    }
}

pub fn is_this_machine(host: &str) -> bool {
    let host = without_the_final_dot(host);
    host == "localhost"
        || host.ends_with(".localhost")
        || host
            .parse::<IpAddr>()
            .is_ok_and(|address| address.is_loopback())
}

fn is_left_out(patterns: &[String], target: &Target) -> bool {
    patterns
        .iter()
        .flat_map(|line| line.split(','))
        .map(str::trim)
        .filter(|pattern| (1..=LONGEST_PATTERN).contains(&pattern.len()))
        .any(|pattern| matches(&pattern.to_ascii_lowercase(), target))
}

fn matches(pattern: &str, target: &Target) -> bool {
    let host = without_the_final_dot(target.bare_host());
    if let Some((network, bits)) = pattern.split_once('/')
        && let Ok(bits) = bits.parse()
    {
        return host
            .parse()
            .is_ok_and(|address| is_in_network(address, network, bits));
    }
    let (pattern, port) = match pattern.rsplit_once(':') {
        Some((name, port)) if !name.contains(':') || name.ends_with(']') => {
            (name, u16::from_str(port).ok())
        }
        Some(_) | None => (pattern, None),
    };
    if port.is_some_and(|port| port != target.port) {
        return false;
    }
    let pattern = without_the_final_dot(pattern.trim_start_matches('[').trim_end_matches(']'));
    if let Some(ending) = pattern.strip_prefix('.') {
        return host == ending || host.ends_with(pattern);
    }
    looks_like(pattern.as_bytes(), host.as_bytes())
}

fn looks_like(pattern: &[u8], host: &[u8]) -> bool {
    let (mut in_pattern, mut in_host) = (0, 0);
    let mut last_star = None;
    while in_host < host.len() {
        match pattern.get(in_pattern) {
            Some(b'*') => {
                in_pattern += 1;
                last_star = Some((in_pattern, in_host));
            }
            Some(letter) if *letter == host[in_host] => {
                in_pattern += 1;
                in_host += 1;
            }
            Some(_) | None => {
                let Some((after_star, taken)) = last_star else {
                    return false;
                };
                (in_pattern, in_host) = (after_star, taken + 1);
                last_star = Some((after_star, in_host));
            }
        }
    }
    pattern[in_pattern..].iter().all(|letter| *letter == b'*')
}

fn is_in_network(address: IpAddr, network: &str, bits: u32) -> bool {
    match address {
        IpAddr::V4(address) => {
            let missing = 3_usize.saturating_sub(network.matches('.').count());
            let whole = format!("{network}{}", ".0".repeat(missing));
            let mask = u32::MAX
                .checked_shl(32_u32.saturating_sub(bits))
                .unwrap_or(0);
            whole
                .parse::<std::net::Ipv4Addr>()
                .is_ok_and(|network| u32::from(network) & mask == u32::from(address) & mask)
        }
        IpAddr::V6(address) => {
            let mask = u128::MAX
                .checked_shl(128_u32.saturating_sub(bits))
                .unwrap_or(0);
            network
                .parse::<std::net::Ipv6Addr>()
                .is_ok_and(|network| u128::from(network) & mask == u128::from(address) & mask)
        }
    }
}

fn unusable(reason: &str) -> SendError {
    SendError::ProxyRefused {
        proxy: "in the settings".to_owned(),
        reason: reason.to_owned(),
    }
}

impl ProxyServer {
    fn read(url: &str) -> Result<Self, SendError> {
        let (scheme, rest) = url.trim().split_once("://").unwrap_or(("http", url.trim()));
        let kind = match scheme.to_ascii_lowercase().as_str() {
            "http" => ProxyKind::Http,
            "https" => ProxyKind::Https,
            "socks5" | "socks5h" | "socks" => ProxyKind::Socks5,
            _ => return Err(unusable("its URL is not http, https or socks5")),
        };
        let scheme = if kind == ProxyKind::Https {
            "https"
        } else {
            "http"
        };
        let address = read(&format!("{scheme}://{rest}"), Spelling::Encode)
            .map_err(|_| unusable("its URL is not valid"))?;
        let names_a_port = rest
            .split(['/', '?', '#'])
            .next()
            .and_then(|authority| authority.rsplit(['@', ']']).next())
            .is_some_and(|place| place.contains(':'));
        let port = if kind == ProxyKind::Socks5 && !names_a_port {
            SOCKS_PORT
        } else {
            address.target.port
        };
        Ok(Self {
            kind,
            host: address.target.host,
            port,
            login: address.login.map(|login| {
                let secret =
                    |bytes: &[u8]| SecretValue::new(String::from_utf8_lossy(bytes).into_owned());
                (secret(&login.username), secret(&login.password))
            }),
        })
    }

    pub fn place(&self) -> String {
        format!("{}:{}", self.host, self.port)
    }

    pub fn bare_host(&self) -> &str {
        self.host.trim_start_matches('[').trim_end_matches(']')
    }

    fn refused(&self, reason: impl Into<String>) -> SendError {
        SendError::ProxyRefused {
            proxy: self.place(),
            reason: reason.into(),
        }
    }

    pub fn login_header(&self) -> Option<(String, String)> {
        let (username, password) = self.login.as_ref()?;
        let value = basic(&Login {
            username: username.expose().as_bytes().to_vec(),
            password: password.expose().as_bytes().to_vec(),
        });
        Some(("Proxy-Authorization".to_owned(), value))
    }

    pub async fn open_tunnel(&self, io: AnyIo, target: &Target) -> Result<AnyIo, SendError> {
        match self.kind {
            ProxyKind::Http | ProxyKind::Https => self.connect(io, target).await,
            ProxyKind::Socks5 => self.greet(io, target).await,
        }
    }

    async fn connect(&self, io: AnyIo, target: &Target) -> Result<AnyIo, SendError> {
        let place = format!("{}:{}", target.host, target.port);
        let mut headers = vec![("Host".to_owned(), place.clone())];
        headers.extend(self.login_header());
        let mut wire = Wire::new(io);
        let closed = || self.refused("it closed the connection");
        wire.write(&request_head("CONNECT", &place, &headers))
            .await
            .map_err(|_| closed())?;
        let head = wire.read_head(false).await.map_err(|_| closed())?;
        if !(200..300).contains(&head.status) {
            let reason = format!("{} {}", head.status, head.reason);
            return Err(self.refused(reason.trim_end()));
        }
        wire.into_io()
            .ok_or_else(|| self.refused("it sent something before the server did"))
    }

    async fn greet(&self, mut io: AnyIo, target: &Target) -> Result<AnyIo, SendError> {
        let closed = |_: std::io::Error| self.refused("it closed the connection");
        let greeting: &[u8] = if self.login.is_some() {
            &[5, 2, 0, 2]
        } else {
            &[5, 1, 0]
        };
        io.write_all(greeting).await.map_err(closed)?;
        let mut choice = [0; 2];
        io.read_exact(&mut choice).await.map_err(closed)?;
        match (choice, &self.login) {
            ([5, 0], _) => {}
            ([5, 2], Some((username, password))) => {
                let mut login = vec![1];
                for word in [username, password] {
                    let size = u8::try_from(word.expose().len())
                        .map_err(|_| self.refused("the login is longer than 255 bytes"))?;
                    login.push(size);
                    login.extend_from_slice(word.expose().as_bytes());
                }
                io.write_all(&login).await.map_err(closed)?;
                let mut verdict = [0; 2];
                io.read_exact(&mut verdict).await.map_err(closed)?;
                if verdict[1] != 0 {
                    return Err(self.refused("the login is wrong"));
                }
            }
            ([5, _], _) => return Err(self.refused("it asks for a login")),
            _ => return Err(self.refused("it does not speak SOCKS5")),
        }
        let mut order = vec![5, 1, 0];
        match target.bare_host().parse() {
            Ok(IpAddr::V4(address)) => {
                order.push(1);
                order.extend_from_slice(&address.octets());
            }
            Ok(IpAddr::V6(address)) => {
                order.push(4);
                order.extend_from_slice(&address.octets());
            }
            Err(_) => {
                let size = u8::try_from(target.host.len())
                    .map_err(|_| SendError::HostNotFound(target.host.clone()))?;
                order.extend_from_slice(&[3, size]);
                order.extend_from_slice(target.host.as_bytes());
            }
        }
        order.extend_from_slice(&target.port.to_be_bytes());
        io.write_all(&order).await.map_err(closed)?;
        let mut answer = [0; 4];
        io.read_exact(&mut answer).await.map_err(closed)?;
        if answer[1] != 0 {
            return Err(self.refused(match answer[1] {
                2 => "its rules do not allow this server",
                3 => "it cannot reach the network",
                4 => "it cannot reach the host",
                5 => "the server refused the connection",
                _ => "it could not connect",
            }));
        }
        let size = match answer[3] {
            1 => 4,
            4 => 16,
            3 => usize::from(io.read_u8().await.map_err(closed)?),
            _ => return Err(self.refused("it does not speak SOCKS5")),
        };
        let mut bound = vec![0; size + 2];
        io.read_exact(&mut bound).await.map_err(closed)?;
        Ok(io)
    }
}

pub fn basic(login: &Login) -> String {
    let plain = [&login.username[..], b":", &login.password[..]].concat();
    format!("Basic {}", encode_block(&plain))
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCUTIL: &str = "<dictionary> {
  ExceptionsList : <array> {
    0 : *.local
    1 : 169.254/16
  }
  ExcludeSimpleHostnames : 1
  HTTPEnable : 1
  HTTPPort : 8080
  HTTPProxy : proxy.test
  HTTPSEnable : 0
  HTTPSPort : 8443
  HTTPSProxy : off.test
  SOCKSEnable : 1
  SOCKSPort : 1080
  SOCKSProxy : ::1
}";

    fn target(url: &str) -> Target {
        read(url, Spelling::Encode).unwrap().target
    }

    fn through(url: &str) -> Option<String> {
        let system = || SystemProxies::from_scutil(SCUTIL);
        match route(&target(url), &Proxy::System, system).unwrap() {
            Route::Direct => None,
            Route::Through(server) => Some(server.place()),
        }
    }

    #[test]
    fn the_settings_of_macos_choose_the_proxy_of_each_scheme() {
        assert_eq!(
            through("http://a.test/"),
            Some("proxy.test:8080".to_owned())
        );
        assert_eq!(through("https://a.test/"), Some("[::1]:1080".to_owned()));
    }

    #[test]
    fn exceptions_simple_names_and_this_machine_go_direct() {
        for url in [
            "http://printer.local/",
            "http://169.254.7.7/",
            "http://intranet/",
            "http://intranet./",
            "http://localhost:3000/",
            "http://localhost.:3000/",
            "http://printer.local./",
            "http://127.0.0.1/",
            "http://[::1]/",
        ] {
            assert_eq!(through(url), None, "{url}");
        }
    }

    #[test]
    fn a_bypass_line_names_a_host_a_family_a_port_or_a_network() {
        let is_out = |pattern: &str, url: &str| is_left_out(&[pattern.to_owned()], &target(url));
        assert!(is_out("a.test", "http://a.test/"));
        assert!(!is_out("a.test", "http://b.a.test/"));
        assert!(is_out("*.a.test", "http://b.a.test/"));
        assert!(is_out(".a.test", "http://b.a.test/"));
        assert!(is_out(".a.test", "http://a.test/"));
        assert!(is_out("*", "http://anything.test/"));
        assert!(is_out("a.test:81", "http://a.test:81/"));
        assert!(!is_out("a.test:81", "http://a.test:82/"));
        assert!(is_out("x.test, 10.0.0.0/8", "http://10.9.8.7/"));
        assert!(!is_out("10.0.0.0/8", "http://11.9.8.7/"));
        assert!(is_out("fd00::/8", "http://[fd12::1]/"));
        assert!(is_out("[::1]:80", "http://[::1]/"));
    }

    #[test]
    fn a_final_dot_changes_no_name_on_either_side() {
        let is_out = |pattern: &str, url: &str| is_left_out(&[pattern.to_owned()], &target(url));
        for pattern in [
            "a.test.",
            "a.test.:81",
            "A.Test.",
            "*.test.",
            ".test.",
            "*.",
        ] {
            for url in ["http://a.test:81/", "http://a.test.:81/"] {
                assert!(is_out(pattern, url), "{pattern} {url}");
            }
        }
        assert!(!is_out("a.test.", "http://b.a.test/"));
        assert!(!is_out(".", "http://a.test/"));
        for url in ["http://localhost/", "http://localhost./"] {
            assert!(is_out("localhost.", url), "{url}");
        }
    }

    #[test]
    fn a_star_stands_for_any_part_of_a_name() {
        for (pattern, name, is_match) in [
            ("a*c", "abbc", true),
            ("a*c", "ac", true),
            ("a*c", "abcb", false),
            ("*b*", "abc", true),
            ("*.b.c", "a.b.b.c", true),
            ("**", "", true),
            ("*a", "", false),
            ("", "", true),
            ("", "a", false),
        ] {
            let is_found = looks_like(pattern.as_bytes(), name.as_bytes());
            assert_eq!(is_found, is_match, "{pattern} {name}");
        }
    }

    #[test]
    fn a_bypass_line_full_of_stars_is_read_quickly() {
        let started = std::time::Instant::now();
        let stars = "*".repeat(50_000);
        assert!(looks_like(stars.as_bytes(), b"a.test"));
        let host = "a".repeat(250);
        let slow = format!("{}b", "*a".repeat(20_000));
        assert!(!looks_like(slow.as_bytes(), host.as_bytes()));
        let slow = format!("{}b", "*a".repeat(100));
        assert!(!looks_like(slow.as_bytes(), host.as_bytes()));
        assert!(started.elapsed() < std::time::Duration::from_secs(1));
    }

    #[test]
    fn a_bypass_line_longer_than_any_name_matches_nothing() {
        let target = target("http://a.test/");
        assert!(is_left_out(&["*".repeat(LONGEST_PATTERN)], &target));
        assert!(!is_left_out(&["*".repeat(LONGEST_PATTERN + 1)], &target));
        assert!(is_left_out(
            &[format!("{},a.test", "*".repeat(5000))],
            &target
        ));
    }

    #[test]
    fn a_proxy_url_gives_its_login_and_never_shows_it() {
        let server = ProxyServer::read("http://ann:hunter2@proxy.test:3128").unwrap();
        assert_eq!(server.place(), "proxy.test:3128");
        assert_eq!(
            server.login_header().unwrap().1,
            format!("Basic {}", encode_block(b"ann:hunter2"))
        );
        assert!(!format!("{server:?}").contains("hunter2"));
        assert_eq!(ProxyServer::read("socks5://p.test").unwrap().port, 1080);
        assert_eq!(ProxyServer::read("p.test").unwrap().port, 80);
    }
}
