mod debug;

use std::fmt;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use pirap_domain::SecretValue;
use pirap_domain::request::{
    AwsSignature, DigestLogin, EdgeGrid, Hawk, HttpChoice, JwtBearer, NtlmLogin, OAuth1, Place,
    TlsVersion,
};

use super::{StopSwitch, TripWatch};

#[derive(Clone)]
pub struct SendOrder {
    pub method: String,
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub private_headers: Vec<String>,
    pub added_headers_off: Vec<String>,
    pub credentials: Credentials,
    pub payload: Payload,
    pub is_payload_private: bool,
    pub settings: SendSettings,
    pub cookies: Option<Arc<dyn CookieJar>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Credentials {
    None,
    Text {
        place: Place,
        name: String,
        value: SecretValue,
    },
    Basic {
        username: String,
        password: SecretValue,
    },
    Jwt(JwtBearer),
    Digest(DigestLogin),
    OAuth1(OAuth1),
    AwsSignature(AwsSignature),
    Ntlm(NtlmLogin),
    Hawk(Hawk),
    EdgeGrid(EdgeGrid),
}

#[derive(Clone, PartialEq, Eq)]
pub enum Payload {
    Empty,
    Bytes {
        content_type: Option<String>,
        bytes: Vec<u8>,
    },
    Form(Vec<(String, String)>),
    Multipart(Vec<Part>),
    Attached(PathBuf),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Part {
    pub name: String,
    pub content_type: Option<String>,
    pub content: PartContent,
}

#[derive(Clone, PartialEq, Eq)]
pub enum PartContent {
    Text(String),
    Attached(PathBuf),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SendSettings {
    pub http: HttpChoice,
    pub timeout: Option<Duration>,
    pub proxy: Proxy,
    pub follow_redirects: bool,
    pub most_redirects: u32,
    pub keep_method: bool,
    pub send_auth_to_other_hosts: bool,
    pub drop_referer: bool,
    pub encode_url: bool,
    pub strict_http: bool,
    pub verify_tls: bool,
    pub client_certificate: Option<Certificate>,
    pub server_cipher_order: bool,
    pub tls_versions_off: Vec<TlsVersion>,
    pub ciphers: Vec<String>,
}

#[derive(Clone, PartialEq, Eq)]
pub enum Proxy {
    System,
    Off,
    Custom {
        url: String,
        username: String,
        password: SecretValue,
        bypass: Vec<String>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Certificate {
    Pem {
        certificate: PathBuf,
        key: PathBuf,
        passphrase: SecretValue,
    },
    Pfx {
        file: PathBuf,
        passphrase: SecretValue,
    },
}

impl Certificate {
    pub fn with_passphrase(self, passphrase: SecretValue) -> Self {
        match self {
            Self::Pem {
                certificate, key, ..
            } => Self::Pem {
                certificate,
                key,
                passphrase,
            },
            Self::Pfx { file, .. } => Self::Pfx { file, passphrase },
        }
    }
}

pub trait CookieJar: Send + Sync + std::fmt::Debug {
    fn header_for(&self, url: &str) -> Option<SecretValue>;

    fn take(&self, url: &str, set_cookie: &[String]);
}

#[derive(Clone, PartialEq, Eq)]
pub struct Answer {
    pub status: u16,
    pub reason: String,
    pub http: String,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
    pub body_size: u64,
    pub is_body_cut: bool,
    pub is_maybe_incomplete: bool,
    pub timings: Timings,
    pub hops: Vec<Hop>,
    pub sent: Sent,
    pub remote: Option<String>,
    pub tls: Option<TlsFacts>,
}

#[derive(Clone, PartialEq, Eq)]
pub struct Sent {
    pub method: String,
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub body_size: u64,
}

#[derive(Clone, PartialEq, Eq)]
pub struct Hop {
    pub status: u16,
    pub sent: Sent,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Timings {
    pub lookup: Option<Duration>,
    pub connect: Option<Duration>,
    pub tls: Option<Duration>,
    pub first_byte: Duration,
    pub total: Duration,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TlsFacts {
    pub version: String,
    pub cipher: String,
    pub is_trusted: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SendError {
    #[error("the user stopped the request")]
    Stopped,
    #[error("no answer within {0:?}")]
    TimedOut(Duration),
    #[error("the URL cannot be used: {0}")]
    BadUrl(String),
    #[error("{0} is not a usable method")]
    BadMethod(String),
    #[error("the header {0} cannot be sent")]
    BadHeader(String),
    #[error("no address for {0}")]
    HostNotFound(String),
    #[error("{address} did not accept the connection: {kind}")]
    NotConnected {
        address: String,
        kind: std::io::ErrorKind,
    },
    #[error("the proxy {proxy} refused: {reason}")]
    ProxyRefused { proxy: String, reason: String },
    #[error("the server's certificate is not trusted: {0}")]
    NotTrusted(String),
    #[error("no secure connection: {0}")]
    Tls(String),
    #[error("the client certificate cannot be used: {0}")]
    BadCertificate(String),
    #[error("the authentication cannot be used: {0}")]
    BadCredentials(String),
    #[error("more than {0} redirects")]
    TooManyRedirects(u32),
    #[error(
        "the redirect to {host} would take a private body to another host, \
         and send_auth_to_other_hosts is off"
    )]
    PrivatePayloadKept { host: String },
    #[error("the answer is not valid HTTP: {0}")]
    BadAnswer(String),
    #[error("the server closed the connection")]
    ConnectionLost,
    #[error("{path}: {kind}")]
    Unreadable {
        path: PathBuf,
        kind: std::io::ErrorKind,
    },
}

impl SendError {
    pub(crate) fn hidden_by(self, hide: impl Fn(&str) -> String) -> Self {
        match self {
            Self::BadUrl(why) => Self::BadUrl(hide(&why)),
            Self::HostNotFound(host) => Self::HostNotFound(hide(&host)),
            Self::NotConnected { address, kind } => Self::NotConnected {
                address: hide(&address),
                kind,
            },
            Self::ProxyRefused { proxy, reason } => Self::ProxyRefused {
                proxy: hide(&proxy),
                reason: hide(&reason),
            },
            Self::NotTrusted(why) => Self::NotTrusted(hide(&why)),
            Self::Tls(why) => Self::Tls(hide(&why)),
            Self::PrivatePayloadKept { host } => Self::PrivatePayloadKept { host: hide(&host) },
            Self::BadAnswer(why) => Self::BadAnswer(hide(&why)),
            Self::BadMethod(name) => Self::BadMethod(hide(&name)),
            Self::BadHeader(name) => Self::BadHeader(hide(&name)),
            Self::BadCertificate(why) => Self::BadCertificate(hide(&why)),
            Self::BadCredentials(why) => Self::BadCredentials(hide(&why)),
            error @ (Self::Stopped
            | Self::TimedOut(_)
            | Self::TooManyRedirects(_)
            | Self::ConnectionLost
            | Self::Unreadable { .. }) => error,
        }
    }
}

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

#[derive(Clone)]
pub struct Download {
    most: u64,
    arrived: Arc<AtomicU64>,
    tell: Arc<dyn Fn(u64) + Send + Sync>,
}

impl Download {
    pub fn new(most: u64, tell: impl Fn(u64) + Send + Sync + 'static) -> Self {
        Self {
            most,
            arrived: Arc::default(),
            tell: Arc::new(tell),
        }
    }

    pub fn add(&self, bytes: u64) -> Result<(), SendError> {
        let before = self.arrived.fetch_add(bytes, Ordering::Relaxed);
        if self.is_too_large() {
            return Err(SendError::BadAnswer(format!(
                "the answer is more than {} bytes",
                self.most
            )));
        }
        (self.tell)(before.saturating_add(bytes));
        Ok(())
    }

    pub fn is_too_large(&self) -> bool {
        self.arrived.load(Ordering::Relaxed) > self.most
    }
}

impl fmt::Debug for Download {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let arrived = self.arrived.load(Ordering::Relaxed);
        write!(f, "Download({arrived} of at most {})", self.most)
    }
}

pub trait Sender: Send + Sync {
    fn added_headers(&self, order: &SendOrder) -> Vec<AddedHeader>;

    fn send(&self, order: &SendOrder, stop: &StopSwitch) -> Result<Answer, SendError>;

    fn download(
        &self,
        order: &SendOrder,
        download: &Download,
        stop: &StopSwitch,
    ) -> Result<Answer, SendError> {
        let answer = self.send(order, stop)?;
        download.add(answer.body_size)?;
        Ok(answer)
    }

    fn send_watched(
        &self,
        order: &SendOrder,
        stop: &StopSwitch,
        watch: &dyn TripWatch,
    ) -> Result<Answer, SendError> {
        let _ = watch;
        self.send(order, stop)
    }
}
