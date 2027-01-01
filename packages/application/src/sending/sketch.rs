use std::borrow::Cow;
use std::sync::Arc;

use pirap_domain::json_text::without_comments;
use pirap_domain::request::{Auth, AuthKind, Body, FormValue, RawLanguage, Request};
use pirap_domain::template::placeholders;
use pirap_domain::{AuthData, HeaderEntry, SecretValue};

use crate::ports::{
    CookieJar, Credentials, Part, PartContent, Payload, Proxy, SendOrder, SendSettings,
};

#[derive(Debug)]
struct NoCookies;

impl CookieJar for NoCookies {
    fn header_for(&self, _: &str) -> Option<SecretValue> {
        None
    }

    fn take(&self, _: &str, _: &[String]) {}
}

pub(crate) struct Sketch {
    pub order: SendOrder,
    pub is_size_known: bool,
}

fn goes_out(row: &HeaderEntry) -> bool {
    row.enabled && !row.name.trim().is_empty()
}

fn credentials(auth: Option<&AuthData>) -> Credentials {
    let read = auth.and_then(|data| {
        let kind = AuthKind::of(data).ok()?;
        let field = |field: &str| Some(data.0.get(field)?.as_str()?.to_owned());
        Auth::read(kind, &field).ok()
    });
    match read {
        Some(Auth::ApiKey { name, place, .. }) => Credentials::Text {
            place,
            name,
            value: SecretValue::new(""),
        },
        _ => Credentials::None,
    }
}

fn text_to_send(language: RawLanguage, text: &str) -> Cow<'_, str> {
    match language {
        RawLanguage::Json => without_comments(text).into(),
        RawLanguage::Text | RawLanguage::Javascript | RawLanguage::Html | RawLanguage::Xml => {
            text.into()
        }
    }
}

fn payload(body: &Body) -> Payload {
    let bytes = |content_type: &str, text: &str| Payload::Bytes {
        content_type: Some(content_type.to_owned()),
        bytes: text.as_bytes().to_vec(),
    };
    match body {
        Body::None { .. } => Payload::Empty,
        Body::Raw { text, .. } if text.is_empty() => Payload::Empty,
        Body::Raw { language, text, .. } => {
            bytes(language.content_type(), &text_to_send(*language, text))
        }
        Body::GraphQl(_) => bytes("application/json", "{}"),
        Body::Urlencoded { rows, .. } => {
            let sent = rows.iter().filter(|row| goes_out(row));
            Payload::Form(
                sent.map(|row| (row.name.trim().to_owned(), row.value.clone()))
                    .collect(),
            )
        }
        Body::Binary { file, .. } if file.is_empty() => Payload::Empty,
        Body::Binary { file, .. } => Payload::Attached(file.into()),
        Body::FormData { rows, .. } => {
            let sent = rows.iter().filter(|row| row.is_sent());
            let parts = sent.map(|row| Part {
                name: row.name.trim().to_owned(),
                content_type: None,
                content: match &row.value {
                    FormValue::Value(text) => PartContent::Text(text.clone()),
                    FormValue::Attached(file) => PartContent::Attached(file.into()),
                },
            });
            Payload::Multipart(parts.collect())
        }
    }
}

impl Sketch {
    pub fn of(request: &Request, auth: Option<&AuthData>) -> Self {
        let sent = request.headers.iter().filter(|header| goes_out(header));
        let is_size_known = match &request.body {
            Body::Raw { language, text, .. } => {
                placeholders(&text_to_send(*language, text)).is_empty()
            }
            Body::Urlencoded { rows, .. } => {
                let mut sent = rows.iter().filter(|row| goes_out(row));
                sent.all(|row| {
                    placeholders(&row.name).is_empty() && placeholders(&row.value).is_empty()
                })
            }
            Body::GraphQl(_) => false,
            Body::None { .. } | Body::Binary { .. } | Body::FormData { .. } => true,
        };
        let order = SendOrder {
            method: request.method.trim().to_owned(),
            url: request.url.trim().to_owned(),
            headers: sent
                .map(|header| (header.name.trim().to_owned(), header.value.clone()))
                .collect(),
            private_headers: Vec::new(),
            added_headers_off: request.added_headers_off.clone(),
            credentials: credentials(auth),
            payload: payload(&request.body),
            is_payload_private: false,
            settings: SendSettings {
                http: request.settings.http,
                timeout: None,
                proxy: Proxy::System,
                follow_redirects: request.settings.follow_redirects,
                most_redirects: request.settings.most_redirects,
                keep_method: request.settings.keep_method,
                send_auth_to_other_hosts: request.settings.send_auth_to_other_hosts,
                drop_referer: request.settings.drop_referer,
                encode_url: request.settings.encode_url,
                strict_http: request.settings.strict_http,
                verify_tls: request.settings.verify_tls,
                client_certificate: None,
                server_cipher_order: request.settings.server_cipher_order,
                tls_versions_off: request.settings.tls_versions_off.iter().copied().collect(),
                ciphers: request.settings.ciphers.clone(),
            },
            cookies: request
                .settings
                .use_cookies
                .then(|| Arc::new(NoCookies) as Arc<dyn CookieJar>),
        };
        Self {
            order,
            is_size_known,
        }
    }
}
