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

pub trait Body {
    fn size(&self) -> u64;

    fn content_type(&self) -> Option<&str>;

    fn digest(&self, kind: MessageDigest) -> Result<Vec<u8>, SendError>;

    fn first_bytes(&self, most: usize) -> Result<Vec<u8>, SendError>;

    fn form(&self) -> Option<&[(String, String)]>;
}

pub struct Unsigned<'a> {
    pub method: String,
    pub target: Target,
    pub headers: Vec<(String, String)>,
    pub body: &'a dyn Body,
}
