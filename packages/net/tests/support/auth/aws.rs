use openssl::hash::MessageDigest;

use super::{Received, Verdict, attributes, decoded, encoded, hashed, keyed, needed, same, to_hex};

const EMPTY: &str = "UNSIGNED-PAYLOAD";

pub fn check(received: &Received, access_key: &str, secret_key: &str) -> Verdict {
    let sha256 = MessageDigest::sha256();
    let is_in_the_query = received.query_value("X-Amz-Signature").is_some();
    let (credential, names, signature, time) = if is_in_the_query {
        let sent = |name: &str| {
            received
                .query_value(name)
                .ok_or_else(|| format!("no {name}"))
        };
        same("algorithm", &sent("X-Amz-Algorithm")?, "AWS4-HMAC-SHA256")?;
        sent("X-Amz-Expires")?;
        (
            sent("X-Amz-Credential")?,
            sent("X-Amz-SignedHeaders")?,
            sent("X-Amz-Signature")?,
            sent("X-Amz-Date")?,
        )
    } else {
        let sent = attributes(received.login("AWS4-HMAC-SHA256")?);
        (
            needed(&sent, "Credential")?,
            needed(&sent, "SignedHeaders")?,
            needed(&sent, "Signature")?,
            received
                .header("x-amz-date")
                .ok_or("no X-Amz-Date")?
                .to_owned(),
        )
    };
    let (sent_key, scope) = credential.split_once('/').ok_or("no scope")?;
    same("access key", sent_key, access_key)?;
    let scope_parts: Vec<&str> = scope.split('/').collect();
    let [day, region, service, "aws4_request"] = scope_parts[..] else {
        return Err(format!("the scope is {scope}"));
    };
    same("day", day, time.split('T').next().unwrap_or_default())?;

    let mut canonical = vec![received.method.clone()];
    let is_s3 = service == "s3";
    canonical.push(if is_s3 {
        let parts: Vec<String> = received
            .path()
            .split('/')
            .map(|part| encoded(decoded(part.as_bytes())))
            .collect();
        parts.join("/")
    } else {
        encoded(resolved(received.path())).replace("%2F", "/")
    });
    let mut query: Vec<(String, String)> = received
        .query()
        .iter()
        .filter(|(name, _)| name != b"X-Amz-Signature")
        .map(|(name, value)| (encoded(name), encoded(value)))
        .collect();
    query.sort();
    let query: Vec<String> = query
        .iter()
        .map(|(name, value)| format!("{name}={value}"))
        .collect();
    canonical.push(query.join("&"));

    let mut is_host_signed = false;
    for name in names.split(';') {
        is_host_signed |= name == "host";
        let values: Vec<String> = received
            .all(name)
            .iter()
            .map(|value| {
                value
                    .split(' ')
                    .filter(|word| !word.is_empty())
                    .collect::<Vec<_>>()
                    .join(" ")
            })
            .collect();
        if values.is_empty() {
            return Err(format!("the signed header {name} did not arrive"));
        }
        canonical.push(format!("{name}:{}", values.join(",")));
    }
    let signed: Vec<&str> = names.split(';').collect();
    let forgotten = received.headers.iter().find(|(name, _)| {
        let name = name.to_lowercase();
        name.starts_with("x-amz-") && !signed.contains(&name.as_str())
    });
    if let Some((name, _)) = forgotten {
        return Err(format!("{name} is not signed"));
    }
    if !is_host_signed {
        return Err("the host is not signed".to_owned());
    }
    canonical.push(String::new());
    canonical.push(names.clone());
    let body = to_hex(&hashed(sha256, &received.body)?);
    canonical.push(match received.header("x-amz-content-sha256") {
        Some(sent) if sent == EMPTY => EMPTY.to_owned(),
        Some(sent) => {
            same("x-amz-content-sha256", sent, &body)?;
            body
        }
        None if is_s3 && is_in_the_query => EMPTY.to_owned(),
        None if is_s3 => return Err("S3 needs x-amz-content-sha256".to_owned()),
        None => body,
    });

    let canonical = to_hex(&hashed(sha256, canonical.join("\n").as_bytes())?);
    let text = ["AWS4-HMAC-SHA256", &time, scope, &canonical].join("\n");
    let first = keyed(
        sha256,
        format!("AWS4{secret_key}").as_bytes(),
        day.as_bytes(),
    )?;
    let second = keyed(sha256, &first, region.as_bytes())?;
    let third = keyed(sha256, &second, service.as_bytes())?;
    let key = keyed(sha256, &third, b"aws4_request")?;
    same(
        "signature",
        &signature,
        &to_hex(&keyed(sha256, &key, text.as_bytes())?),
    )
}

fn resolved(path: &str) -> String {
    let mut folders: Vec<&str> = Vec::new();
    for folder in path.split('/').filter(|folder| !folder.is_empty()) {
        if folder == ".." {
            folders.pop();
        } else if folder != "." {
            folders.push(folder);
        }
    }
    let slash = if path.ends_with('/') && !folders.is_empty() {
        "/"
    } else {
        ""
    };
    format!("/{}{slash}", folders.join("/"))
}
