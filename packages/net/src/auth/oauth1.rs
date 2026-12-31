use openssl::hash::MessageDigest;
use openssl::pkey::Id;
use openssl::sign::Signer;
use pirap_application::ports::SendError;
use pirap_domain::request::{OAuth1, OAuth1Method, Place};

use super::added::Added;
use super::crypto::{hmac, private_key};
use super::encoding::{base64, form_pairs, percent, quoted};
use super::{Moment, content_type, host_and_port, refused, usual_port};
use crate::wire::Unsigned;

const FORM: &str = "application/x-www-form-urlencoded";

pub fn sign(
    login: &OAuth1,
    request: &mut Unsigned<'_>,
    moment: &Moment,
    added: &mut Added,
) -> Result<(), SendError> {
    let form = form_of(request)?;
    let mut values = protocol_values(login, moment);
    if login.adds_body_hash && form.is_none() {
        let hash = request.body.digest(digest_of(login.method))?;
        values.push(("oauth_body_hash", base64(&hash)));
    }
    let text = base_string(request, &values, form.unwrap_or_default());
    values.push(("oauth_signature", signature(login, &text)?));

    if login.place == Place::Query {
        let pairs: Vec<(&str, &str)> = values
            .iter()
            .map(|(name, value)| (*name, value.as_str()))
            .collect();
        added.query(request, &pairs);
        return Ok(());
    }
    let realm = (!login.realm.is_empty()).then(|| format!("realm={}", quoted(&login.realm)));
    let written = values.iter().map(|(name, value)| {
        if login.encodes_header {
            format!("{name}=\"{}\"", percent(value))
        } else {
            format!("{name}=\"{value}\"")
        }
    });
    let parts: Vec<String> = realm.into_iter().chain(written).collect();
    added.authorization(request, &format!("OAuth {}", parts.join(", ")))
}

fn protocol_values(login: &OAuth1, moment: &Moment) -> Vec<(&'static str, String)> {
    let nonce = if login.nonce.is_empty() {
        moment.nonce()
    } else {
        login.nonce.clone()
    };
    let timestamp = login.timestamp.unwrap_or_else(|| moment.seconds());
    let mut values = vec![
        ("oauth_consumer_key", login.consumer_key.clone()),
        ("oauth_token", login.token.clone()),
        ("oauth_signature_method", login.method.key().to_owned()),
        ("oauth_timestamp", timestamp.to_string()),
        ("oauth_nonce", nonce),
        ("oauth_version", login.version.clone()),
        ("oauth_callback", login.callback.clone()),
        ("oauth_verifier", login.verifier.clone()),
    ];
    values.retain(|(_, value)| login.signs_empty_values || !value.is_empty());
    values
}

fn form_of(request: &Unsigned<'_>) -> Result<Option<Vec<(String, String)>>, SendError> {
    if let Some(form) = request.body.form() {
        return Ok(Some(form.to_vec()));
    }
    if content_type(request) != FORM {
        return Ok(None);
    }
    let size = usize::try_from(request.body.size()).unwrap_or(usize::MAX);
    let text = String::from_utf8_lossy(&request.body.first_bytes(size)?).into_owned();
    Ok(Some(form_pairs(&text)))
}

pub(super) fn base_string(
    request: &Unsigned<'_>,
    values: &[(&'static str, String)],
    form: Vec<(String, String)>,
) -> String {
    let target = &request.target;
    let mut pairs = form_pairs(target.query.as_deref().unwrap_or_default());
    pairs.extend(form);
    pairs.extend(
        values
            .iter()
            .map(|(name, value)| ((*name).to_owned(), value.clone())),
    );
    let mut pairs: Vec<(String, String)> = pairs
        .iter()
        .map(|(name, value)| (percent(name), percent(value)))
        .collect();
    pairs.sort();
    let pairs: Vec<String> = pairs
        .into_iter()
        .map(|(name, value)| format!("{name}={value}"))
        .collect();

    let (host, port) = host_and_port(request);
    let scheme = if target.is_tls { "https" } else { "http" };
    let port = if port == usual_port(target.is_tls) {
        String::new()
    } else {
        format!(":{port}")
    };
    let path = if target.path.is_empty() {
        "/"
    } else {
        &target.path
    };
    format!(
        "{}&{}&{}",
        request.method.to_uppercase(),
        percent(&format!("{scheme}://{host}{port}{path}")),
        percent(&pairs.join("&"))
    )
}

fn signature(login: &OAuth1, text: &str) -> Result<String, SendError> {
    let kind = digest_of(login.method);
    let key = format!(
        "{}&{}",
        percent(login.consumer_secret.expose()),
        percent(login.token_secret.expose())
    );
    match login.method {
        OAuth1Method::Plaintext => Ok(key),
        OAuth1Method::HmacSha1 | OAuth1Method::HmacSha256 | OAuth1Method::HmacSha512 => {
            Ok(base64(&hmac(kind, key.as_bytes(), text.as_bytes())?))
        }
        OAuth1Method::RsaSha1 | OAuth1Method::RsaSha256 | OAuth1Method::RsaSha512 => {
            let needs = |what| refused(format!("{} needs {what} key", login.method.key()));
            let key = private_key(login.private_key.expose())?;
            if key.id() != Id::RSA {
                return Err(needs("an RSA"));
            }
            let signature = Signer::new(kind, &key)
                .and_then(|mut signer| signer.sign_oneshot_to_vec(text.as_bytes()))
                .map_err(|_| needs("a longer RSA"))?;
            Ok(base64(&signature))
        }
    }
}

fn digest_of(method: OAuth1Method) -> MessageDigest {
    match method {
        OAuth1Method::HmacSha1 | OAuth1Method::RsaSha1 | OAuth1Method::Plaintext => {
            MessageDigest::sha1()
        }
        OAuth1Method::HmacSha256 | OAuth1Method::RsaSha256 => MessageDigest::sha256(),
        OAuth1Method::HmacSha512 | OAuth1Method::RsaSha512 => MessageDigest::sha512(),
    }
}
