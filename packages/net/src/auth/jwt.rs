use openssl::ecdsa::EcdsaSig;
use openssl::hash::MessageDigest;
use openssl::nid::Nid;
use openssl::pkey::{Id, PKey, Private};
use openssl::rsa::Padding;
use openssl::sign::{RsaPssSaltlen, Signer};
use pirap_application::ports::SendError;
use pirap_domain::request::{JwtAlgorithm, JwtBearer, Place};
use serde_json::{Map, Value};

use super::added::{AUTHORIZATION, Added};
use super::crypto::{hmac, private_key};
use super::encoding::{base64_url, from_base64};
use super::refused;
use crate::wire::Unsigned;

pub fn sign(
    login: &JwtBearer,
    request: &mut Unsigned<'_>,
    added: &mut Added,
) -> Result<(), SendError> {
    let token = token(login)?;
    match login.place {
        Place::Header => {
            let value = format!("{} {token}", login.prefix.trim());
            added.put(request, Place::Header, AUTHORIZATION, value.trim_start())
        }
        Place::Query | Place::Cookie => added.put(request, login.place, &login.query_name, &token),
    }
}

fn token(login: &JwtBearer) -> Result<String, SendError> {
    let mut header = Map::new();
    header.insert("alg".to_owned(), login.algorithm.key().into());
    header.insert("typ".to_owned(), "JWT".into());
    for (name, value) in json_object("headers", &login.headers)? {
        if name != "alg" {
            header.insert(name, value);
        }
    }
    json_object("payload", &login.payload)?;
    let payload = match login.payload.trim() {
        "" => "{}",
        payload => payload,
    };
    let header = Value::Object(header).to_string();
    let message = format!(
        "{}.{}",
        base64_url(header.as_bytes()),
        base64_url(payload.as_bytes())
    );
    let signature = signature(login, message.as_bytes())?;
    Ok(format!("{message}.{}", base64_url(&signature)))
}

fn json_object(field: &str, text: &str) -> Result<Map<String, Value>, SendError> {
    if text.trim().is_empty() {
        return Ok(Map::new());
    }
    match serde_json::from_str(text) {
        Ok(Value::Object(object)) => Ok(object),
        Ok(_) => Err(refused(format!("the JWT {field} is not a JSON object"))),
        Err(error) => Err(refused(format!(
            "the JWT {field} is not JSON at line {}, column {}",
            error.line(),
            error.column()
        ))),
    }
}

pub(super) fn signature(login: &JwtBearer, message: &[u8]) -> Result<Vec<u8>, SendError> {
    let algorithm = login.algorithm;
    match algorithm {
        JwtAlgorithm::Hs256 | JwtAlgorithm::Hs384 | JwtAlgorithm::Hs512 => {
            hmac(digest_of(algorithm), &shared_secret(login)?, message)
        }
        JwtAlgorithm::Rs256 | JwtAlgorithm::Rs384 | JwtAlgorithm::Rs512 => {
            rsa(login, Padding::PKCS1, message)
        }
        JwtAlgorithm::Ps256 | JwtAlgorithm::Ps384 | JwtAlgorithm::Ps512 => {
            rsa(login, Padding::PKCS1_PSS, message)
        }
        JwtAlgorithm::Es256 => ecdsa(login, Nid::X9_62_PRIME256V1, 32, message),
        JwtAlgorithm::Es384 => ecdsa(login, Nid::SECP384R1, 48, message),
        JwtAlgorithm::Es512 => ecdsa(login, Nid::SECP521R1, 66, message),
    }
}

fn digest_of(algorithm: JwtAlgorithm) -> MessageDigest {
    match algorithm {
        JwtAlgorithm::Hs256 | JwtAlgorithm::Rs256 | JwtAlgorithm::Es256 | JwtAlgorithm::Ps256 => {
            MessageDigest::sha256()
        }
        JwtAlgorithm::Hs384 | JwtAlgorithm::Rs384 | JwtAlgorithm::Es384 | JwtAlgorithm::Ps384 => {
            MessageDigest::sha384()
        }
        JwtAlgorithm::Hs512 | JwtAlgorithm::Rs512 | JwtAlgorithm::Es512 | JwtAlgorithm::Ps512 => {
            MessageDigest::sha512()
        }
    }
}

fn shared_secret(login: &JwtBearer) -> Result<Vec<u8>, SendError> {
    let text = login.secret.expose();
    let secret = if login.secret_is_base64 {
        from_base64(text).ok_or_else(|| refused("the JWT secret is not Base64"))?
    } else {
        text.as_bytes().to_vec()
    };
    if secret.is_empty() {
        return Err(refused("the JWT secret is empty"));
    }
    Ok(secret)
}

fn rsa(login: &JwtBearer, padding: Padding, message: &[u8]) -> Result<Vec<u8>, SendError> {
    let algorithm = login.algorithm;
    let key = private_key(login.secret.expose())?;
    let is_usable = key.id() == Id::RSA || (key.id() == Id::RSA_PSS && padding != Padding::PKCS1);
    if !is_usable {
        return Err(wrong_key(algorithm, "an RSA"));
    }
    let sign = || {
        let digest = digest_of(algorithm);
        let mut signer = Signer::new(digest, &key)?;
        signer.set_rsa_padding(padding)?;
        if padding == Padding::PKCS1_PSS {
            signer.set_rsa_mgf1_md(digest)?;
            signer.set_rsa_pss_saltlen(RsaPssSaltlen::DIGEST_LENGTH)?;
        }
        signer.sign_oneshot_to_vec(message)
    };
    sign().map_err(|_: openssl::error::ErrorStack| wrong_key(algorithm, "a longer RSA"))
}

fn ecdsa(login: &JwtBearer, curve: Nid, width: i32, message: &[u8]) -> Result<Vec<u8>, SendError> {
    let algorithm = login.algorithm;
    let key = private_key(login.secret.expose())?;
    if curve_of(&key) != Some(curve) {
        let name = match curve {
            Nid::X9_62_PRIME256V1 => "a P-256",
            Nid::SECP384R1 => "a P-384",
            _ => "a P-521",
        };
        return Err(wrong_key(algorithm, name));
    }
    let sign = || {
        let der = Signer::new(digest_of(algorithm), &key)?.sign_oneshot_to_vec(message)?;
        let pair = EcdsaSig::from_der(&der)?;
        let mut bytes = pair.r().to_vec_padded(width)?;
        bytes.extend(pair.s().to_vec_padded(width)?);
        Ok(bytes)
    };
    sign().map_err(|_: openssl::error::ErrorStack| wrong_key(algorithm, "another"))
}

fn curve_of(key: &PKey<Private>) -> Option<Nid> {
    key.ec_key().ok()?.group().curve_name()
}

fn wrong_key(algorithm: JwtAlgorithm, wanted: &str) -> SendError {
    refused(format!("{} needs {wanted} key", algorithm.key()))
}
