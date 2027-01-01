mod address;
mod auth;
mod body;
mod settings;

use serde::{Deserialize, Serialize};

pub use auth::{
    Auth, AuthError, AuthKind, AwsSignature, DigestAlgorithm, DigestLogin, EdgeGrid, Hawk,
    HawkAlgorithm, JwtAlgorithm, JwtBearer, NtlmLogin, OAuth1, OAuth1Method, OAuth2, OAuth2Grant,
    OpenIdConnect, Place, TokenChoice,
};
pub use body::{Body, BodyKind, FormRow, FormValue, GraphQl, RawLanguage};
pub use settings::{
    ClientCertificate, HttpChoice, ProxyChoice, ProxyServer, RequestSettings, TlsVersion,
};

use crate::document::{AuthData, Extra, HeaderEntry, Scripts};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Request {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub name: String,
    #[serde(default = "get")]
    pub method: String,
    #[serde(default)]
    pub url: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub params: Vec<HeaderEntry>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub path_variables: Vec<HeaderEntry>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub headers: Vec<HeaderEntry>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub added_headers_off: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auth: Option<AuthData>,
    #[serde(default, skip_serializing_if = "Body::says_nothing")]
    pub body: Body,
    #[serde(default, skip_serializing_if = "Scripts::is_empty")]
    pub scripts: Scripts,
    #[serde(default, skip_serializing_if = "RequestSettings::is_default")]
    pub settings: RequestSettings,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub docs: String,
    #[serde(flatten)]
    pub extra: Extra,
}

fn get() -> String {
    "GET".to_owned()
}

impl Default for Request {
    fn default() -> Self {
        Self {
            name: String::new(),
            method: get(),
            url: String::new(),
            params: Vec::new(),
            path_variables: Vec::new(),
            headers: Vec::new(),
            added_headers_off: Vec::new(),
            auth: None,
            body: Body::default(),
            scripts: Scripts::default(),
            settings: RequestSettings::default(),
            docs: String::new(),
            extra: Extra::new(),
        }
    }
}
