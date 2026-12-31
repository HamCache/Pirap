use std::collections::BTreeMap;

use openssl::hash::MessageDigest;
use pirap_application::ports::SendError;
use pirap_domain::request::{AwsSignature, Place};

use super::added::Added;
use super::crypto::{hash, hmac};
use super::encoding::{
    encoded_pairs, form_pairs, from_percent, hex, percent, percent_except, single_spaces,
};
use super::{Moment, authority, header_of, host_and_port, refused};
use crate::wire::Unsigned;

const ALGORITHM: &str = "AWS4-HMAC-SHA256";
const DATE: &str = "X-Amz-Date";
const TOKEN: &str = "X-Amz-Security-Token";
const CONTENT_HASH: &str = "x-amz-content-sha256";
const EXPIRES: &str = "X-Amz-Expires";
const SECONDS_OF_A_SIGNED_URL: &str = "86400";
const SERVICES_LIKE_S3: [&str; 4] = ["s3", "s3-object-lambda", "s3-outposts", "s3express"];
const CHANGED_ON_THE_WAY: [&str; 13] = [
    "accept-encoding",
    "authorization",
    "connection",
    "content-length",
    "cookie",
    "expect",
    "keep-alive",
    "proxy-connection",
    "te",
    "transfer-encoding",
    "upgrade",
    "user-agent",
    "x-amzn-trace-id",
];

pub fn sign(
    login: &AwsSignature,
    request: &mut Unsigned<'_>,
    moment: &Moment,
    added: &mut Added,
) -> Result<(), SendError> {
    let service = service_of(login, request)?;
    let is_s3 = SERVICES_LIKE_S3.contains(&service.as_str());
    let is_query = login.place == Place::Query;
    let time = match header_of(request, DATE) {
        Some(typed) => typed.trim().to_owned(),
        None => time_of(moment)?,
    };
    let day = time.get(..8).ok_or_else(|| {
        refused(format!(
            "the header {DATE} is not a time like 20150830T123600Z"
        ))
    })?;
    let content_hash = match header_of(request, CONTENT_HASH) {
        Some(typed) => typed.trim().to_owned(),
        None if is_s3 && is_query => "UNSIGNED-PAYLOAD".to_owned(),
        None => hex(&request.body.digest(MessageDigest::sha256())?),
    };
    let token = login.session_token.expose();
    let scope = format!("{day}/{}/{service}/aws4_request", login.region);
    let credential = format!("{}/{scope}", login.access_key);

    if !is_query {
        added.header(request, DATE, &time)?;
        if is_s3 {
            added.header(request, CONTENT_HASH, &content_hash)?;
        }
        if !token.is_empty() {
            added.header(request, TOKEN, token)?;
        }
    }
    let headers = signed_headers(request);
    let names = headers.keys().cloned().collect::<Vec<_>>().join(";");
    if is_query {
        let query = form_pairs(request.target.query.as_deref().unwrap_or_default());
        let has_typed_expires = query.iter().any(|(name, _)| name == EXPIRES.as_bytes());
        let expires = (!has_typed_expires).then_some((EXPIRES, SECONDS_OF_A_SIGNED_URL));
        let start = [
            ("X-Amz-Algorithm", ALGORITHM),
            ("X-Amz-Credential", &credential),
            (DATE, &time),
        ];
        let pairs: Vec<(&str, &str)> = start
            .into_iter()
            .chain(expires)
            .chain([("X-Amz-SignedHeaders", names.as_str())])
            .collect();
        added.query(request, &pairs);
        if !token.is_empty() {
            added.query(request, &[(TOKEN, token)]);
        }
    }

    let headers: String = headers
        .iter()
        .map(|(name, value)| format!("{name}:{value}\n"))
        .collect();
    let canonical = format!(
        "{}\n{}\n{}\n{headers}\n{names}\n{content_hash}",
        request.method,
        canonical_path(&request.target.path, is_s3),
        encoded_pairs(&form_pairs(
            request.target.query.as_deref().unwrap_or_default()
        )),
    );
    let sha256 = MessageDigest::sha256();
    let text = format!(
        "{ALGORITHM}\n{time}\n{scope}\n{}",
        hex(&hash(sha256, canonical.as_bytes())?)
    );
    let mut key = format!("AWS4{}", login.secret_key.expose()).into_bytes();
    for part in [day, &login.region, &service, "aws4_request"] {
        key = hmac(sha256, &key, part.as_bytes())?;
    }
    let signature = hex(&hmac(sha256, &key, text.as_bytes())?);

    if is_query {
        added.query(request, &[("X-Amz-Signature", &signature)]);
        return Ok(());
    }
    let value = format!(
        "{ALGORITHM} Credential={credential}, SignedHeaders={names}, Signature={signature}"
    );
    added.authorization(request, &value)
}

fn time_of(moment: &Moment) -> Result<String, SendError> {
    let time = jiff::Timestamp::from_second(moment.seconds())
        .map_err(|_| refused("the clock of this Mac is out of range"))?;
    Ok(time.strftime("%Y%m%dT%H%M%SZ").to_string())
}

fn service_of(login: &AwsSignature, request: &Unsigned<'_>) -> Result<String, SendError> {
    if !login.service.trim().is_empty() {
        return Ok(login.service.trim().to_owned());
    }
    let (host, _) = host_and_port(request);
    let labels: Option<Vec<&str>> = [".amazonaws.com", ".amazonaws.com.cn"]
        .iter()
        .find_map(|domain| host.strip_suffix(domain))
        .map(|name| name.split('.').collect());
    let is_region = |label: &str| {
        label.split('-').count() >= 3 && label.ends_with(|last: char| last.is_ascii_digit())
    };
    let service = match labels.as_deref() {
        Some([.., service, region]) if is_region(region) && !is_region(service) => *service,
        Some([.., service]) if !is_region(service) => *service,
        Some([.., old]) if old.strip_prefix("s3-").is_some_and(is_region) => "s3",
        _ => return Err(refused("AWS Signature needs the name of the service")),
    };
    Ok(match service {
        "email" => "ses".to_owned(),
        other => other.to_owned(),
    })
}

fn signed_headers(request: &Unsigned<'_>) -> BTreeMap<String, String> {
    let mut signed: BTreeMap<String, String> = BTreeMap::new();
    for (name, value) in &request.headers {
        let name = name.to_ascii_lowercase();
        if CHANGED_ON_THE_WAY.contains(&name.as_str()) {
            continue;
        }
        let value = single_spaces(value);
        signed
            .entry(name)
            .and_modify(|known| {
                known.push(',');
                known.push_str(&value);
            })
            .or_insert(value);
    }
    signed.insert("host".to_owned(), authority(request));
    signed
}

fn canonical_path(path: &str, is_s3: bool) -> String {
    if path.is_empty() {
        return "/".to_owned();
    }
    if is_s3 {
        let parts: Vec<String> = path
            .split('/')
            .map(|part| percent(from_percent(part)))
            .collect();
        return parts.join("/");
    }
    let mut parts: Vec<&str> = Vec::new();
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            other => parts.push(other),
        }
    }
    let ends_in_a_folder = ["/", "/.", "/.."].iter().any(|end| path.ends_with(end));
    let end = if ends_in_a_folder && !parts.is_empty() {
        "/"
    } else {
        ""
    };
    percent_except(format!("/{}{end}", parts.join("/")), "/")
}
