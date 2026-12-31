use openssl::hash::MessageDigest;
use pirap_application::ports::SendError;
use pirap_domain::request::{Hawk, HawkAlgorithm};

use super::added::Added;
use super::crypto::hmac;
use super::encoding::{base64, quoted};
use super::{Moment, content_type, host_and_port, path_and_query, refused};
use crate::wire::Unsigned;

pub fn sign(
    login: &Hawk,
    request: &mut Unsigned<'_>,
    moment: &Moment,
    added: &mut Added,
) -> Result<(), SendError> {
    let kind = match login.algorithm {
        HawkAlgorithm::Sha256 => MessageDigest::sha256(),
        HawkAlgorithm::Sha1 => MessageDigest::sha1(),
    };
    let timestamp = login.timestamp.unwrap_or_else(|| moment.seconds());
    let nonce = if login.nonce.is_empty() {
        moment.nonce()
    } else {
        login.nonce.clone()
    };
    let hash = if login.adds_payload_hash {
        let start = format!("hawk.1.payload\n{}\n", content_type(request));
        base64(&request.body.digest_between(start.as_bytes(), b"\n", kind)?)
    } else {
        String::new()
    };

    let (host, port) = host_and_port(request);
    let ext = login.ext.replace('\\', "\\\\").replace('\n', "\\n");
    let mut text = format!(
        "hawk.1.header\n{timestamp}\n{nonce}\n{}\n{}\n{host}\n{port}\n{hash}\n{ext}\n",
        request.method.to_uppercase(),
        path_and_query(request),
    );
    if !login.app.is_empty() {
        text.push_str(&format!("{}\n{}\n", login.app, login.dlg));
    }
    let mac = base64(&hmac(kind, login.key.expose().as_bytes(), text.as_bytes())?);

    let timestamp = timestamp.to_string();
    let dlg = if login.app.is_empty() { "" } else { &login.dlg };
    let mut parts = Vec::new();
    for (name, value) in [
        ("id", login.id.as_str()),
        ("ts", &timestamp),
        ("nonce", &nonce),
        ("hash", &hash),
        ("ext", &login.ext),
        ("mac", &mac),
        ("app", &login.app),
        ("dlg", dlg),
    ] {
        if !value.chars().all(|letter| matches!(letter, ' '..='~')) {
            return Err(refused(format!(
                "Hawk takes only plain English letters, digits and signs in {name}"
            )));
        }
        if !value.is_empty() {
            parts.push(format!("{name}={}", quoted(value)));
        }
    }
    added.authorization(request, &format!("Hawk {}", parts.join(", ")))
}
