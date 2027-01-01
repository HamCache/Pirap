use crate::SecretSlot;
use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use crate::document::Extra;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct RequestSettings {
    pub http: HttpChoice,
    pub timeout_ms: u64,
    pub proxy: ProxyChoice,
    pub use_cookies: bool,
    pub follow_redirects: bool,
    pub most_redirects: u32,
    pub keep_method: bool,
    pub send_auth_to_other_hosts: bool,
    pub drop_referer: bool,
    pub encode_url: bool,
    pub strict_http: bool,
    pub verify_tls: bool,
    pub client_certificate: Option<ClientCertificate>,
    pub server_cipher_order: bool,
    pub tls_versions_off: BTreeSet<TlsVersion>,
    pub ciphers: Vec<String>,
    #[serde(skip_serializing_if = "is_on")]
    pub run_scripts: bool,
    #[serde(flatten)]
    pub extra: Extra,
}

fn is_on(switch: &bool) -> bool {
    *switch
}

impl Default for RequestSettings {
    fn default() -> Self {
        Self {
            http: HttpChoice::Automatic,
            timeout_ms: 0,
            proxy: ProxyChoice::Inherit,
            use_cookies: true,
            follow_redirects: true,
            most_redirects: 10,
            keep_method: false,
            send_auth_to_other_hosts: false,
            drop_referer: false,
            encode_url: true,
            strict_http: false,
            verify_tls: true,
            client_certificate: None,
            server_cipher_order: false,
            tls_versions_off: BTreeSet::from([TlsVersion::V1_0, TlsVersion::V1_1]),
            ciphers: Vec::new(),
            run_scripts: true,
            extra: Extra::new(),
        }
    }
}

impl RequestSettings {
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum HttpChoice {
    #[default]
    #[serde(rename = "automatic")]
    Automatic,
    #[serde(rename = "1.1")]
    Http1,
    #[serde(rename = "2")]
    Http2,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProxyChoice {
    #[default]
    Inherit,
    System,
    Off,
    Custom(ProxyServer),
}

impl ProxyChoice {
    pub fn is_inherited(&self) -> bool {
        *self == Self::Inherit
    }

    pub fn server(&self) -> Option<&ProxyServer> {
        match self {
            Self::Custom(server) => Some(server),
            Self::Inherit | Self::System | Self::Off => None,
        }
    }

    pub fn server_mut(&mut self) -> Option<&mut ProxyServer> {
        match self {
            Self::Custom(server) => Some(server),
            Self::Inherit | Self::System | Self::Off => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct ProxyServer {
    pub url: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub username: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub password: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub bypass: Vec<String>,
    #[serde(flatten)]
    pub extra: Extra,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ClientCertificate {
    Pem {
        certificate: String,
        key: String,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        passphrase: String,
        #[serde(flatten)]
        extra: Extra,
    },
    Pfx {
        file: String,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        passphrase: String,
        #[serde(flatten)]
        extra: Extra,
    },
}

impl ClientCertificate {
    pub fn passphrase(&self) -> &str {
        match self {
            Self::Pem { passphrase, .. } | Self::Pfx { passphrase, .. } => passphrase,
        }
    }

    pub fn passphrase_slot(&self) -> SecretSlot {
        match self {
            Self::Pem { .. } => SecretSlot::certificate_passphrase(),
            Self::Pfx { .. } => SecretSlot::pfx_passphrase(),
        }
    }

    pub fn passphrase_mut(&mut self) -> &mut String {
        match self {
            Self::Pem { passphrase, .. } | Self::Pfx { passphrase, .. } => passphrase,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum TlsVersion {
    #[serde(rename = "1.0")]
    V1_0,
    #[serde(rename = "1.1")]
    V1_1,
    #[serde(rename = "1.2")]
    V1_2,
    #[serde(rename = "1.3")]
    V1_3,
}

impl TlsVersion {
    pub const ALL: [Self; 4] = [Self::V1_0, Self::V1_1, Self::V1_2, Self::V1_3];
}
