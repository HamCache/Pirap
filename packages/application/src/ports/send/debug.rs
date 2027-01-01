use std::fmt::{Debug, Formatter, Result};

use super::{Answer, Credentials, Hop, PartContent, Payload, Proxy, SendOrder, Sent};

struct Names<'a>(&'a [(String, String)]);

impl Debug for Names<'_> {
    fn fmt(&self, f: &mut Formatter<'_>) -> Result {
        f.debug_list()
            .entries(self.0.iter().map(|(name, _)| name))
            .finish()
    }
}

struct Size(u64);

impl Size {
    fn of(bytes: &[u8]) -> Self {
        Self(bytes.len() as u64)
    }
}

impl Debug for Size {
    fn fmt(&self, f: &mut Formatter<'_>) -> Result {
        write!(f, "{} bytes", self.0)
    }
}

struct Origin<'a>(&'a str);

impl Origin<'_> {
    fn parts(&self) -> Option<(&str, &str)> {
        let (scheme, rest) = self.0.split_once("://")?;
        let end = rest.find(['/', '\\', '?', '#']).unwrap_or(rest.len());
        let (authority, after) = rest.split_at(end);
        let host = authority.rsplit('@').next()?;
        let is_a_scheme = scheme.bytes().all(|byte| byte.is_ascii_alphanumeric());
        let may_be_a_login = !authority.contains('@') && after.contains('@');
        (is_a_scheme && !may_be_a_login).then_some((scheme, host))
    }
}

impl Debug for Origin<'_> {
    fn fmt(&self, f: &mut Formatter<'_>) -> Result {
        match self.parts() {
            Some((scheme, host)) => write!(f, "{scheme}://{host}"),
            None => f.write_str("unknown"),
        }
    }
}

fn kind(credentials: &Credentials) -> &'static str {
    match credentials {
        Credentials::None => "None",
        Credentials::Text { .. } => "Text",
        Credentials::Basic { .. } => "Basic",
        Credentials::Jwt(_) => "Jwt",
        Credentials::Digest(_) => "Digest",
        Credentials::OAuth1(_) => "OAuth1",
        Credentials::AwsSignature(_) => "AwsSignature",
        Credentials::Ntlm(_) => "Ntlm",
        Credentials::Hawk(_) => "Hawk",
        Credentials::EdgeGrid(_) => "EdgeGrid",
    }
}

impl Debug for SendOrder {
    fn fmt(&self, f: &mut Formatter<'_>) -> Result {
        let Self {
            method,
            url,
            headers,
            private_headers,
            added_headers_off,
            credentials,
            payload,
            is_payload_private,
            settings,
            cookies,
        } = self;
        f.debug_struct("SendOrder")
            .field("method", method)
            .field("host", &Origin(url))
            .field("headers", &Names(headers))
            .field("private_headers", private_headers)
            .field("added_headers_off", added_headers_off)
            .field("credentials", &format_args!("{}", kind(credentials)))
            .field("payload", payload)
            .field("is_payload_private", is_payload_private)
            .field("settings", settings)
            .field("has_cookies", &cookies.is_some())
            .finish()
    }
}

impl Debug for Payload {
    fn fmt(&self, f: &mut Formatter<'_>) -> Result {
        match self {
            Self::Empty => f.write_str("Empty"),
            Self::Bytes {
                content_type,
                bytes,
            } => f
                .debug_struct("Bytes")
                .field("content_type", content_type)
                .field("size", &Size::of(bytes))
                .finish(),
            Self::Form(rows) => f
                .debug_map()
                .entries(
                    rows.iter()
                        .map(|(name, value)| (name, Size::of(value.as_bytes()))),
                )
                .finish(),
            Self::Multipart(parts) => f.debug_tuple("Multipart").field(parts).finish(),
            Self::Attached(path) => f.debug_tuple("Attached").field(path).finish(),
        }
    }
}

impl Debug for PartContent {
    fn fmt(&self, f: &mut Formatter<'_>) -> Result {
        match self {
            Self::Text(text) => f
                .debug_tuple("Text")
                .field(&Size::of(text.as_bytes()))
                .finish(),
            Self::Attached(path) => f.debug_tuple("Attached").field(path).finish(),
        }
    }
}

impl Debug for Proxy {
    fn fmt(&self, f: &mut Formatter<'_>) -> Result {
        match self {
            Self::System => f.write_str("System"),
            Self::Off => f.write_str("Off"),
            Self::Custom {
                url,
                username,
                password: _,
                bypass,
            } => f
                .debug_struct("Custom")
                .field("host", &Origin(url))
                .field("has_a_login", &!username.is_empty())
                .field("bypass", bypass)
                .finish(),
        }
    }
}

impl Debug for Sent {
    fn fmt(&self, f: &mut Formatter<'_>) -> Result {
        let Self {
            method,
            url,
            headers,
            body_size,
        } = self;
        f.debug_struct("Sent")
            .field("method", method)
            .field("host", &Origin(url))
            .field("headers", &Names(headers))
            .field("body_size", &Size(*body_size))
            .finish()
    }
}

impl Debug for Hop {
    fn fmt(&self, f: &mut Formatter<'_>) -> Result {
        let Self { status, sent } = self;
        f.debug_struct("Hop")
            .field("status", status)
            .field("sent", sent)
            .finish()
    }
}

impl Debug for Answer {
    fn fmt(&self, f: &mut Formatter<'_>) -> Result {
        let Self {
            status,
            reason,
            http,
            headers,
            body,
            body_size,
            is_body_cut,
            is_maybe_incomplete,
            timings,
            hops,
            sent,
            remote,
            tls,
        } = self;
        f.debug_struct("Answer")
            .field("status", status)
            .field("reason", reason)
            .field("http", http)
            .field("headers", &Names(headers))
            .field("body", &Size::of(body))
            .field("body_size", &Size(*body_size))
            .field("is_body_cut", is_body_cut)
            .field("is_maybe_incomplete", is_maybe_incomplete)
            .field("timings", timings)
            .field("hops", hops)
            .field("sent", sent)
            .field("remote", remote)
            .field("tls", tls)
            .finish()
    }
}
