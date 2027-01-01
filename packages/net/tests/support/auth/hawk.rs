use openssl::hash::MessageDigest;

use super::{Received, attribute, attributes, hashed, keyed, needed, same, to_base64};

pub struct Login {
    pub id: String,
    pub timestamp: String,
    pub nonce: String,
    pub has_hash: bool,
}

pub fn check(received: &Received, key: &str, algorithm: &str) -> Result<Login, String> {
    let kind = match algorithm {
        "sha256" => MessageDigest::sha256(),
        "sha1" => MessageDigest::sha1(),
        _ => return Err(format!("{algorithm} is unknown")),
    };
    let sent = attributes(received.login("Hawk")?);
    let or_empty = |name: &str| attribute(&sent, name).unwrap_or_default();
    let hash = or_empty("hash");
    if !hash.is_empty() {
        let mut payload = format!("hawk.1.payload\n{}\n", received.media_type()).into_bytes();
        payload.extend(&received.body);
        payload.push(b'\n');
        same("hash", &hash, &to_base64(&hashed(kind, &payload)?))?;
    }
    let (host, port) = received.host_and_port()?;
    let login = Login {
        id: needed(&sent, "id")?,
        timestamp: needed(&sent, "ts")?,
        nonce: needed(&sent, "nonce")?,
        has_hash: !hash.is_empty(),
    };
    let mut lines = vec![
        "hawk.1.header".to_owned(),
        login.timestamp.clone(),
        login.nonce.clone(),
        received.method.clone(),
        received.target.clone(),
        host,
        port.to_string(),
        hash,
        or_empty("ext").replace('\\', "\\\\"),
    ];
    if let Some(app) = attribute(&sent, "app") {
        lines.extend([app, or_empty("dlg")]);
    }
    lines.push(String::new());
    let right = keyed(kind, key.as_bytes(), lines.join("\n").as_bytes())?;
    same("mac", &needed(&sent, "mac")?, &to_base64(&right))?;
    Ok(login)
}
