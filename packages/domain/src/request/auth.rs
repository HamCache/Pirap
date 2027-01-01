use std::fmt;

use crate::document::AuthData;
use crate::secret::SecretValue;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum AuthError {
    #[error("this version does not know the authentication {0}")]
    UnknownKind(String),
    #[error("{value} is not a choice of {field}")]
    UnknownChoice { field: &'static str, value: String },
    #[error("{field} is not a number")]
    NotANumber { field: &'static str },
}

macro_rules! choices {
    ($name:ident { $($variant:ident = $key:literal),+ $(,)? }) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
        pub enum $name {
            $($variant),+
        }

        impl $name {
            pub const ALL: &[Self] = &[$(Self::$variant),+];

            pub fn key(self) -> &'static str {
                match self {
                    $(Self::$variant => $key),+
                }
            }

            pub fn from_key(key: &str) -> Option<Self> {
                Self::ALL.iter().copied().find(|choice| choice.key() == key)
            }
        }
    };
}

choices!(AuthKind {
    None = "none",
    Bearer = "bearer",
    Basic = "basic",
    ApiKey = "api_key",
    Jwt = "jwt",
    OAuth2 = "oauth2",
    OpenIdConnect = "openid_connect",
    Digest = "digest",
    OAuth1 = "oauth1",
    AwsSignature = "aws_signature",
    Ntlm = "ntlm",
    Hawk = "hawk",
    EdgeGrid = "akamai_edgegrid",
});

choices!(Place {
    Header = "header",
    Query = "query",
    Cookie = "cookie",
});

choices!(JwtAlgorithm {
    Hs256 = "HS256",
    Hs384 = "HS384",
    Hs512 = "HS512",
    Rs256 = "RS256",
    Rs384 = "RS384",
    Rs512 = "RS512",
    Es256 = "ES256",
    Es384 = "ES384",
    Es512 = "ES512",
    Ps256 = "PS256",
    Ps384 = "PS384",
    Ps512 = "PS512",
});

choices!(OAuth2Grant {
    AuthorizationCodeWithPkce = "authorization_code_pkce",
    AuthorizationCode = "authorization_code",
    ClientCredentials = "client_credentials",
    Password = "password",
    Implicit = "implicit",
});

choices!(TokenChoice {
    Access = "access_token",
    Id = "id_token",
});

choices!(DigestAlgorithm {
    Md5 = "MD5",
    Md5Session = "MD5-sess",
    Sha256 = "SHA-256",
    Sha256Session = "SHA-256-sess",
    Sha512Half = "SHA-512-256",
    Sha512HalfSession = "SHA-512-256-sess",
});

choices!(OAuth1Method {
    HmacSha1 = "HMAC-SHA1",
    HmacSha256 = "HMAC-SHA256",
    HmacSha512 = "HMAC-SHA512",
    RsaSha1 = "RSA-SHA1",
    RsaSha256 = "RSA-SHA256",
    RsaSha512 = "RSA-SHA512",
    Plaintext = "PLAINTEXT",
});

choices!(HawkAlgorithm {
    Sha256 = "sha256",
    Sha1 = "sha1",
});

impl AuthKind {
    pub const FIELD: &str = "type";

    pub fn of(data: &AuthData) -> Result<Self, AuthError> {
        let written = data.0.get(Self::FIELD).and_then(|kind| kind.as_str());
        let key = written.unwrap_or_default();
        Self::from_key(key).ok_or_else(|| AuthError::UnknownKind(key.to_owned()))
    }

    pub fn secret_fields(self) -> &'static [&'static str] {
        match self {
            Self::None => &[],
            Self::Bearer => &["token"],
            Self::ApiKey => &["value"],
            Self::Basic | Self::Digest | Self::Ntlm => &["password"],
            Self::Jwt => &["secret"],
            Self::OAuth2 | Self::OpenIdConnect => &["client_secret", "password"],
            Self::OAuth1 => &["consumer_secret", "token_secret", "private_key"],
            Self::AwsSignature => &["secret_key", "session_token"],
            Self::Hawk => &["key"],
            Self::EdgeGrid => &["client_secret", "client_token", "access_token"],
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Auth {
    None,
    Bearer {
        prefix: String,
        token: SecretValue,
    },
    Basic {
        username: String,
        password: SecretValue,
    },
    ApiKey {
        name: String,
        value: SecretValue,
        place: Place,
    },
    Jwt(JwtBearer),
    OAuth2(OAuth2),
    OpenIdConnect(OpenIdConnect),
    Digest(DigestLogin),
    OAuth1(OAuth1),
    AwsSignature(AwsSignature),
    Ntlm(NtlmLogin),
    Hawk(Hawk),
    EdgeGrid(EdgeGrid),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JwtBearer {
    pub algorithm: JwtAlgorithm,
    pub secret: SecretValue,
    pub secret_is_base64: bool,
    pub payload: String,
    pub headers: String,
    pub prefix: String,
    pub place: Place,
    pub query_name: String,
}

#[derive(Clone, PartialEq, Eq)]
pub struct OAuth2 {
    pub grant: OAuth2Grant,
    pub auth_url: String,
    pub token_url: String,
    pub refresh_url: String,
    pub callback_url: String,
    pub client_id: String,
    pub client_secret: SecretValue,
    pub username: String,
    pub password: SecretValue,
    pub scope: String,
    pub state: String,
    pub sends_client_in_body: bool,
    pub plain_challenge: bool,
    pub more_token_fields: Vec<(String, String)>,
    pub prefix: String,
    pub place: Place,
    pub refreshes_itself: bool,
}

impl fmt::Debug for OAuth2 {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OAuth2")
            .field("grant", &self.grant)
            .field("sends_client_in_body", &self.sends_client_in_body)
            .field("plain_challenge", &self.plain_challenge)
            .field("place", &self.place)
            .field("refreshes_itself", &self.refreshes_itself)
            .finish_non_exhaustive()
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct OpenIdConnect {
    pub discovery_url: String,
    pub token: TokenChoice,
    pub login: OAuth2,
}

impl fmt::Debug for OpenIdConnect {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OpenIdConnect")
            .field("token", &self.token)
            .field("login", &self.login)
            .finish_non_exhaustive()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DigestLogin {
    pub username: String,
    pub password: SecretValue,
    pub never_retries: bool,
    pub realm: String,
    pub nonce: String,
    pub algorithm: Option<DigestAlgorithm>,
    pub qop: String,
    pub nonce_count: String,
    pub client_nonce: String,
    pub opaque: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OAuth1 {
    pub method: OAuth1Method,
    pub consumer_key: String,
    pub consumer_secret: SecretValue,
    pub private_key: SecretValue,
    pub token: String,
    pub token_secret: SecretValue,
    pub place: Place,
    pub callback: String,
    pub verifier: String,
    pub timestamp: Option<i64>,
    pub nonce: String,
    pub version: String,
    pub realm: String,
    pub adds_body_hash: bool,
    pub signs_empty_values: bool,
    pub encodes_header: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AwsSignature {
    pub access_key: String,
    pub secret_key: SecretValue,
    pub region: String,
    pub service: String,
    pub session_token: SecretValue,
    pub place: Place,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NtlmLogin {
    pub username: String,
    pub password: SecretValue,
    pub never_retries: bool,
    pub domain: String,
    pub workstation: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hawk {
    pub id: String,
    pub key: SecretValue,
    pub algorithm: HawkAlgorithm,
    pub user: String,
    pub nonce: String,
    pub ext: String,
    pub app: String,
    pub dlg: String,
    pub timestamp: Option<i64>,
    pub adds_payload_hash: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EdgeGrid {
    pub access_token: SecretValue,
    pub client_token: SecretValue,
    pub client_secret: SecretValue,
    pub nonce: String,
    pub timestamp: String,
    pub base_url: String,
    pub headers_to_sign: Vec<String>,
    pub most_body_bytes: usize,
}

struct Fields<'a>(&'a dyn Fn(&str) -> Option<String>);

impl Fields<'_> {
    fn text(&self, field: &str) -> String {
        (self.0)(field).unwrap_or_default()
    }

    fn text_or(&self, field: &str, otherwise: &str) -> String {
        (self.0)(field).unwrap_or_else(|| otherwise.to_owned())
    }

    fn secret(&self, field: &str) -> SecretValue {
        SecretValue::new(self.text(field))
    }

    fn is_on(&self, field: &str, otherwise: bool) -> bool {
        (self.0)(field).map_or(otherwise, |text| text == "true")
    }

    fn choice<T>(
        &self,
        field: &'static str,
        otherwise: T,
        from_key: impl Fn(&str) -> Option<T>,
    ) -> Result<T, AuthError> {
        let value = self.text(field);
        if value.is_empty() {
            return Ok(otherwise);
        }
        from_key(&value).ok_or(AuthError::UnknownChoice { field, value })
    }

    fn place(&self) -> Result<Place, AuthError> {
        self.choice("place", Place::Header, Place::from_key)
    }

    fn seconds(&self, field: &'static str) -> Result<Option<i64>, AuthError> {
        let text = self.text(field);
        if text.is_empty() {
            return Ok(None);
        }
        let seconds = text.trim().parse();
        seconds
            .map(Some)
            .map_err(|_| AuthError::NotANumber { field })
    }
}

impl Auth {
    pub fn read(kind: AuthKind, field: &dyn Fn(&str) -> Option<String>) -> Result<Self, AuthError> {
        let fields = Fields(field);
        Ok(match kind {
            AuthKind::None => Self::None,
            AuthKind::Bearer => Self::Bearer {
                prefix: fields.text_or("prefix", "Bearer"),
                token: fields.secret("token"),
            },
            AuthKind::Basic => Self::Basic {
                username: fields.text("username"),
                password: fields.secret("password"),
            },
            AuthKind::ApiKey => Self::ApiKey {
                name: fields.text("key"),
                value: fields.secret("value"),
                place: fields.place()?,
            },
            AuthKind::Jwt => Self::Jwt(JwtBearer {
                algorithm: fields.choice(
                    "algorithm",
                    JwtAlgorithm::Hs256,
                    JwtAlgorithm::from_key,
                )?,
                secret: fields.secret("secret"),
                secret_is_base64: fields.is_on("secret_is_base64", false),
                payload: fields.text_or("payload", "{}"),
                headers: fields.text_or("headers", "{}"),
                prefix: fields.text_or("prefix", "Bearer"),
                place: fields.place()?,
                query_name: fields.text_or("query_name", "token"),
            }),
            AuthKind::OAuth2 => Self::OAuth2(read_oauth2(&fields)?),
            AuthKind::OpenIdConnect => Self::OpenIdConnect(OpenIdConnect {
                discovery_url: fields.text("discovery_url"),
                token: fields.choice("token", TokenChoice::Access, TokenChoice::from_key)?,
                login: read_oauth2(&fields)?,
            }),
            AuthKind::Digest => Self::Digest(DigestLogin {
                username: fields.text("username"),
                password: fields.secret("password"),
                never_retries: fields.is_on("never_retries", false),
                realm: fields.text("realm"),
                nonce: fields.text("nonce"),
                algorithm: fields.choice("algorithm", None, |key| {
                    DigestAlgorithm::from_key(key).map(Some)
                })?,
                qop: fields.text("qop"),
                nonce_count: fields.text("nonce_count"),
                client_nonce: fields.text("client_nonce"),
                opaque: fields.text("opaque"),
            }),
            AuthKind::OAuth1 => Self::OAuth1(OAuth1 {
                method: fields.choice("method", OAuth1Method::HmacSha1, OAuth1Method::from_key)?,
                consumer_key: fields.text("consumer_key"),
                consumer_secret: fields.secret("consumer_secret"),
                private_key: fields.secret("private_key"),
                token: fields.text("token"),
                token_secret: fields.secret("token_secret"),
                place: fields.place()?,
                callback: fields.text("callback"),
                verifier: fields.text("verifier"),
                timestamp: fields.seconds("timestamp")?,
                nonce: fields.text("nonce"),
                version: fields.text_or("version", "1.0"),
                realm: fields.text("realm"),
                adds_body_hash: fields.is_on("adds_body_hash", false),
                signs_empty_values: fields.is_on("signs_empty_values", false),
                encodes_header: fields.is_on("encodes_header", true),
            }),
            AuthKind::AwsSignature => Self::AwsSignature(AwsSignature {
                access_key: fields.text("access_key"),
                secret_key: fields.secret("secret_key"),
                region: fields.text_or("region", "us-east-1"),
                service: fields.text("service"),
                session_token: fields.secret("session_token"),
                place: fields.place()?,
            }),
            AuthKind::Ntlm => Self::Ntlm(NtlmLogin {
                username: fields.text("username"),
                password: fields.secret("password"),
                never_retries: fields.is_on("never_retries", false),
                domain: fields.text("domain"),
                workstation: fields.text("workstation"),
            }),
            AuthKind::Hawk => Self::Hawk(Hawk {
                id: fields.text("id"),
                key: fields.secret("key"),
                algorithm: fields.choice(
                    "algorithm",
                    HawkAlgorithm::Sha256,
                    HawkAlgorithm::from_key,
                )?,
                user: fields.text("user"),
                nonce: fields.text("nonce"),
                ext: fields.text("ext"),
                app: fields.text("app"),
                dlg: fields.text("dlg"),
                timestamp: fields.seconds("timestamp")?,
                adds_payload_hash: fields.is_on("adds_payload_hash", false),
            }),
            AuthKind::EdgeGrid => Self::EdgeGrid(EdgeGrid {
                access_token: fields.secret("access_token"),
                client_token: fields.secret("client_token"),
                client_secret: fields.secret("client_secret"),
                nonce: fields.text("nonce"),
                timestamp: fields.text("timestamp"),
                base_url: fields.text("base_url"),
                headers_to_sign: fields
                    .text("headers_to_sign")
                    .split(',')
                    .map(|name| name.trim().to_owned())
                    .filter(|name| !name.is_empty())
                    .collect(),
                most_body_bytes: fields
                    .seconds("most_body_bytes")?
                    .and_then(|bytes| usize::try_from(bytes).ok())
                    .unwrap_or(EdgeGrid::USUAL_BODY_BYTES),
            }),
        })
    }
}

impl EdgeGrid {
    pub const USUAL_BODY_BYTES: usize = 131_072;
}

fn read_oauth2(fields: &Fields<'_>) -> Result<OAuth2, AuthError> {
    Ok(OAuth2 {
        grant: fields.choice(
            "grant",
            OAuth2Grant::AuthorizationCodeWithPkce,
            OAuth2Grant::from_key,
        )?,
        auth_url: fields.text("auth_url"),
        token_url: fields.text("token_url"),
        refresh_url: fields.text("refresh_url"),
        callback_url: fields.text("callback_url"),
        client_id: fields.text("client_id"),
        client_secret: fields.secret("client_secret"),
        username: fields.text("username"),
        password: fields.secret("password"),
        scope: fields.text("scope"),
        state: fields.text("state"),
        sends_client_in_body: fields.is_on("sends_client_in_body", false),
        plain_challenge: fields.is_on("plain_challenge", false),
        more_token_fields: fields
            .text("more_token_fields")
            .lines()
            .filter_map(|line| line.split_once('='))
            .map(|(name, value)| (name.trim().to_owned(), value.trim().to_owned()))
            .collect(),
        prefix: fields.text_or("prefix", "Bearer"),
        place: fields.place()?,
        refreshes_itself: fields.is_on("refreshes_itself", true),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::Extra;

    #[test]
    fn a_login_never_prints_what_was_filled_into_it() {
        let field = |name: &str| match name {
            "grant" => Some("password".to_owned()),
            "more_token_fields" => Some("audience=blue-horse-7".to_owned()),
            "place" | "token" | "refreshes_itself" => None,
            _ => Some("blue-horse-7".to_owned()),
        };
        for kind in [AuthKind::OAuth2, AuthKind::OpenIdConnect] {
            let printed = format!("{:?}", Auth::read(kind, &field).unwrap());
            assert!(printed.contains("Password"), "{printed}");
            assert!(!printed.contains("blue-horse"), "{printed}");
        }
    }

    #[test]
    fn every_kind_is_read_from_no_fields_and_from_its_key() {
        for kind in AuthKind::ALL {
            let data = AuthData(Extra::from([("type".to_owned(), kind.key().into())]));
            assert_eq!(AuthKind::of(&data), Ok(*kind));
            assert!(Auth::read(*kind, &|_| None).is_ok(), "{}", kind.key());
        }
        assert!(matches!(
            AuthKind::of(&AuthData(Extra::new())),
            Err(AuthError::UnknownKind(_))
        ));
    }

    #[test]
    fn a_secret_field_never_prints() {
        for kind in AuthKind::ALL {
            let secrets = kind.secret_fields();
            let read = |field: &str| secrets.contains(&field).then(|| format!("hunter-{field}"));
            let auth = Auth::read(*kind, &read).unwrap();
            assert!(!format!("{auth:?}").contains("hunter"), "{auth:?}");
        }
    }

    #[test]
    fn a_choice_that_does_not_exist_is_named() {
        let read = |field: &str| (field == "algorithm").then(|| "HS1".to_owned());
        assert_eq!(
            Auth::read(AuthKind::Jwt, &read),
            Err(AuthError::UnknownChoice {
                field: "algorithm",
                value: "HS1".to_owned()
            })
        );
        let read = |field: &str| (field == "timestamp").then(|| "soon".to_owned());
        assert_eq!(
            Auth::read(AuthKind::Hawk, &read),
            Err(AuthError::NotANumber { field: "timestamp" })
        );
    }
}
