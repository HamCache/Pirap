use openssl::hash::MessageDigest;
use pirap_application::ports::SendError;
use pirap_domain::request::EdgeGrid;

use super::added::Added;
use super::crypto::{hash, hmac};
use super::encoding::{base64, hex, single_spaces};
use super::{Moment, authority, header_of, path_and_query, refused};
use crate::url::{Spelling, read};
use crate::wire::Unsigned;

pub fn sign(
    login: &EdgeGrid,
    request: &mut Unsigned<'_>,
    moment: &Moment,
    added: &mut Added,
) -> Result<(), SendError> {
    let timestamp = if login.timestamp.is_empty() {
        time_of(moment)?
    } else {
        login.timestamp.clone()
    };
    let nonce = if login.nonce.is_empty() {
        unique_id(moment)
    } else {
        login.nonce.clone()
    };
    let start = format!(
        "EG1-HMAC-SHA256 client_token={};access_token={};timestamp={timestamp};nonce={nonce};",
        login.client_token.expose(),
        login.access_token.expose(),
    );
    let (scheme, host) = signed_host(login, request)?;
    let headers: Vec<String> = login
        .headers_to_sign
        .iter()
        .filter_map(|name| {
            let value = header_of(request, name)?;
            Some(format!(
                "{}:{}",
                name.to_ascii_lowercase(),
                single_spaces(value)
            ))
        })
        .collect();
    let text = [
        request.method.to_uppercase(),
        scheme.to_owned(),
        host,
        path_and_query(request),
        headers.join("\t"),
        content_hash(login, request)?,
        start.clone(),
    ]
    .join("\t");

    let sha256 = MessageDigest::sha256();
    let secret = login.client_secret.expose().as_bytes();
    let key = base64(&hmac(sha256, secret, timestamp.as_bytes())?);
    let signature = base64(&hmac(sha256, key.as_bytes(), text.as_bytes())?);
    added.authorization(request, &format!("{start}signature={signature}"))
}

fn signed_host(
    login: &EdgeGrid,
    request: &Unsigned<'_>,
) -> Result<(&'static str, String), SendError> {
    let typed = login.base_url.trim();
    if typed.is_empty() {
        let host = authority(request).to_ascii_lowercase();
        return Ok((request.target.scheme(), host));
    }
    let url = if typed.contains("://") {
        typed.to_owned()
    } else {
        format!("https://{typed}")
    };
    let address = read(&url, Spelling::Encode)
        .map_err(|_| refused("the base URL of EdgeGrid cannot be read"))?;
    Ok((address.target.scheme(), address.target.authority()))
}

fn content_hash(login: &EdgeGrid, request: &Unsigned<'_>) -> Result<String, SendError> {
    if !request.method.eq_ignore_ascii_case("POST") || request.body.size() == 0 {
        return Ok(String::new());
    }
    let start = request.body.first_bytes(login.most_body_bytes)?;
    Ok(base64(&hash(MessageDigest::sha256(), &start)?))
}

fn time_of(moment: &Moment) -> Result<String, SendError> {
    let time = jiff::Timestamp::from_second(moment.seconds())
        .map_err(|_| refused("the clock of this Mac is out of range"))?;
    Ok(time.strftime("%Y%m%dT%H:%M:%S+0000").to_string())
}

fn unique_id(moment: &Moment) -> String {
    let mut bytes: [u8; 16] = std::array::from_fn(|at| moment.random[at]);
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    let groups = [
        &bytes[..4],
        &bytes[4..6],
        &bytes[6..8],
        &bytes[8..10],
        &bytes[10..],
    ];
    groups.map(hex).join("-")
}
