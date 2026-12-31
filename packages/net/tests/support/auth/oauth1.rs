use openssl::hash::MessageDigest;
use openssl::pkey::PKey;
use openssl::sign::Verifier;

use super::{
    Received, Verdict, attributes, base64_bytes, decoded, decoded_pairs, encoded, hashed, keyed,
    same, to_base64,
};

#[derive(Clone, Copy)]
pub struct Secrets<'a> {
    pub consumer: &'a str,
    pub token: &'a str,
    pub public_pem: &'a [u8],
}

pub fn check(received: &Received, secrets: Secrets<'_>) -> Verdict {
    let mut signed = received.query();
    if received.header("authorization").is_some() {
        let sent = attributes(received.login("OAuth")?);
        let sent = sent.iter().filter(|(name, _)| name != "realm");
        signed.extend(
            sent.map(|(name, value)| (decoded(name.as_bytes()), decoded(value.as_bytes()))),
        );
    }
    let is_form = received.media_type() == "application/x-www-form-urlencoded";
    if is_form {
        signed.extend(decoded_pairs(&received.body));
    }
    let sent = |name: &str| {
        let found = signed.iter().find(|(known, _)| known == name.as_bytes());
        let (_, value) = found.ok_or_else(|| format!("no {name}"))?;
        String::from_utf8(value.clone()).map_err(|_| format!("{name} is not UTF-8"))
    };
    let method = sent("oauth_signature_method")?;
    let signature = sent("oauth_signature")?;
    let kind = match method.rsplit_once("SHA").map(|(_, bits)| bits) {
        Some("1") | None => MessageDigest::sha1(),
        Some("256") => MessageDigest::sha256(),
        Some("512") => MessageDigest::sha512(),
        Some(_) => return Err(format!("{method} is unknown")),
    };
    if let Ok(sent) = sent("oauth_body_hash") {
        if is_form {
            return Err("a form has no body hash".to_owned());
        }
        same(
            "body hash",
            &sent,
            &to_base64(&hashed(kind, &received.body)?),
        )?;
    }

    signed.retain(|(name, _)| name != b"oauth_signature");
    let mut lines: Vec<[String; 2]> = signed
        .iter()
        .map(|(name, value)| [encoded(name), encoded(value)])
        .collect();
    lines.sort();
    let lines: Vec<String> = lines.iter().map(|pair| pair.join("=")).collect();
    let (host, port) = received.host_and_port()?;
    let place = match (received.is_tls, port) {
        (true, 443) | (false, 80) => host,
        _ => format!("{host}:{port}"),
    };
    let url = format!("{}://{place}{}", received.scheme(), received.path());
    let text = [
        received.method.clone(),
        encoded(url),
        encoded(lines.join("&")),
    ]
    .join("&");
    let key = [encoded(secrets.consumer), encoded(secrets.token)].join("&");

    if method == "PLAINTEXT" {
        return same("signature", &signature, &key);
    }
    if method.starts_with("HMAC") {
        let right = keyed(kind, key.as_bytes(), text.as_bytes())?;
        return same("signature", &signature, &to_base64(&right));
    }
    let signature = base64_bytes(&signature)?;
    let is_right = PKey::public_key_from_pem(secrets.public_pem)
        .and_then(|key| Verifier::new(kind, &key)?.verify_oneshot(&signature, text.as_bytes()))
        .map_err(|error| error.to_string())?;
    is_right
        .then_some(())
        .ok_or_else(|| "the signature is wrong".to_owned())
}
