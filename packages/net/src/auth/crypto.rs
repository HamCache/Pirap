use openssl::error::ErrorStack;
use openssl::hash::MessageDigest;
use openssl::pkey::{PKey, Private};
use openssl::sign::Signer;
use pirap_application::ports::SendError;

use super::refused;

const PADS_LIKE_NO_KEY: &[u8] = &[0];

pub fn hash(kind: MessageDigest, data: &[u8]) -> Result<Vec<u8>, SendError> {
    let digest = openssl::hash::hash(kind, data).map_err(not_calculated)?;
    Ok(digest.to_vec())
}

pub fn hmac(kind: MessageDigest, key: &[u8], data: &[u8]) -> Result<Vec<u8>, SendError> {
    let key = if key.is_empty() {
        PADS_LIKE_NO_KEY
    } else {
        key
    };
    let key = PKey::hmac(key).map_err(not_calculated)?;
    let mut signer = Signer::new(kind, &key).map_err(not_calculated)?;
    signer.update(data).map_err(not_calculated)?;
    signer.sign_to_vec().map_err(not_calculated)
}

pub fn private_key(pem: &str) -> Result<PKey<Private>, SendError> {
    let pem = pem.trim();
    if pem.is_empty() {
        return Err(refused("there is no private key"));
    }
    if pem.contains("ENCRYPTED") {
        return Err(refused(
            "the private key has a passphrase, use a key without one",
        ));
    }
    PKey::private_key_from_pem_passphrase(pem.as_bytes(), b"")
        .map_err(|_| refused("the private key is not a PEM key in PKCS#1, PKCS#8 or SEC1"))
}

fn not_calculated(_: ErrorStack) -> SendError {
    refused("OpenSSL cannot calculate the signature")
}
