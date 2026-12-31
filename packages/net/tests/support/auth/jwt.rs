use openssl::bn::BigNum;
use openssl::ecdsa::EcdsaSig;
use openssl::hash::MessageDigest;
use openssl::pkey::PKey;
use openssl::rsa::Padding;
use openssl::sign::{RsaPssSaltlen, Verifier};
use serde_json::Value;

use super::{Received, base64_bytes, keyed};

#[derive(Clone, Copy)]
pub enum Key<'a> {
    Shared(&'a [u8]),
    PublicPem(&'a [u8]),
}

pub struct Token {
    pub header: Value,
    pub payload: Value,
}

pub fn check(
    received: &Received,
    prefix: &str,
    algorithm: &str,
    key: Key<'_>,
) -> Result<Token, String> {
    check_token(received.login(prefix)?, algorithm, key)
}

pub fn check_query(
    received: &Received,
    name: &str,
    algorithm: &str,
    key: Key<'_>,
) -> Result<Token, String> {
    let token = received.query_value(name).ok_or("no token in the query")?;
    check_token(&token, algorithm, key)
}

pub fn check_token(token: &str, algorithm: &str, key: Key<'_>) -> Result<Token, String> {
    let (message, signature) = token.rsplit_once('.').ok_or("no signature")?;
    let (header, payload) = message.split_once('.').ok_or("no payload")?;
    let header: Value = json(header)?;
    if header["alg"] != algorithm {
        return Err(format!("alg is {}, not {algorithm}", header["alg"]));
    }
    let signature = url_bytes(signature)?;
    let is_right = verify(algorithm, key, message.as_bytes(), &signature)?;
    if !is_right {
        return Err("the signature is wrong".to_owned());
    }
    Ok(Token {
        header,
        payload: json(payload)?,
    })
}

fn verify(algorithm: &str, key: Key<'_>, message: &[u8], signature: &[u8]) -> Result<bool, String> {
    let (family, bits) = algorithm.split_at(2);
    let digest = match bits {
        "256" => MessageDigest::sha256(),
        "384" => MessageDigest::sha384(),
        "512" => MessageDigest::sha512(),
        _ => return Err(format!("{algorithm} is unknown")),
    };
    let pem = match (family, key) {
        ("HS", Key::Shared(secret)) => return Ok(keyed(digest, secret, message)? == signature),
        ("RS" | "PS" | "ES", Key::PublicPem(pem)) => pem,
        _ => return Err(format!("not a key for {algorithm}")),
    };
    let verify = || {
        let key = PKey::public_key_from_pem(pem)?;
        let mut verifier = Verifier::new(digest, &key)?;
        if family == "PS" {
            verifier.set_rsa_padding(Padding::PKCS1_PSS)?;
            verifier.set_rsa_mgf1_md(digest)?;
            verifier.set_rsa_pss_saltlen(RsaPssSaltlen::custom(digest.size() as i32))?;
        }
        if family == "ES" {
            let (r, s) = signature.split_at(signature.len() / 2);
            let pair =
                EcdsaSig::from_private_components(BigNum::from_slice(r)?, BigNum::from_slice(s)?)?;
            let width = match bits {
                "256" => 64,
                "384" => 96,
                _ => 132,
            };
            let is_right = verifier.verify_oneshot(&pair.to_der()?, message)?;
            return Ok(is_right && signature.len() == width);
        }
        verifier.verify_oneshot(signature, message)
    };
    verify().map_err(|error: openssl::error::ErrorStack| error.to_string())
}

fn json(part: &str) -> Result<Value, String> {
    serde_json::from_slice(&url_bytes(part)?).map_err(|error| error.to_string())
}

fn url_bytes(part: &str) -> Result<Vec<u8>, String> {
    if part.contains(['+', '/', '=']) {
        return Err("not the URL alphabet of Base64".to_owned());
    }
    let mut plain = part.replace('-', "+").replace('_', "/");
    plain.push_str(&"=".repeat((4 - part.len() % 4) % 4));
    base64_bytes(&plain)
}
