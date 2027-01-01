use openssl::hash::MessageDigest;
use pirap_application::ports::SendError;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
    pub is_tls: bool,
    pub host: String,
    pub port: u16,
    pub path: String,
    pub query: Option<String>,
}

impl Target {
    pub fn scheme(&self) -> &'static str {
        if self.is_tls { "https" } else { "http" }
    }

    pub fn authority(&self) -> String {
        let usual = if self.is_tls { 443 } else { 80 };
        if self.port == usual {
            self.host.clone()
        } else {
            format!("{}:{}", self.host, self.port)
        }
    }

    pub fn path_and_query(&self) -> String {
        match &self.query {
            Some(query) => format!("{}?{query}", self.path),
            None => self.path.clone(),
        }
    }

    pub fn origin(&self) -> String {
        format!("{}://{}", self.scheme(), self.authority())
    }

    pub fn url(&self) -> String {
        format!("{}{}", self.origin(), self.path_and_query())
    }

    pub fn has_the_origin_of(&self, other: &Self) -> bool {
        (self.is_tls, &self.host, self.port) == (other.is_tls, &other.host, other.port)
    }

    pub fn bare_host(&self) -> &str {
        self.host.trim_start_matches('[').trim_end_matches(']')
    }
}

pub fn without_the_final_dot(host: &str) -> &str {
    host.strip_suffix('.').unwrap_or(host)
}

pub trait Body {
    fn size(&self) -> u64;

    fn content_type(&self) -> Option<&str>;

    fn digest(&self, kind: MessageDigest) -> Result<Vec<u8>, SendError>;

    fn digest_between(
        &self,
        before: &[u8],
        after: &[u8],
        kind: MessageDigest,
    ) -> Result<Vec<u8>, SendError> {
        let size = usize::try_from(self.size()).unwrap_or(usize::MAX);
        let whole = [before, &self.first_bytes(size)?, after].concat();
        crate::auth::crypto::hash(kind, &whole)
    }

    fn first_bytes(&self, most: usize) -> Result<Vec<u8>, SendError>;

    fn form(&self) -> Option<&[(String, String)]>;
}

pub struct Unsigned<'a> {
    pub method: String,
    pub target: Target,
    pub headers: Vec<(String, String)>,
    pub typed: Vec<String>,
    pub body: &'a dyn Body,
}
