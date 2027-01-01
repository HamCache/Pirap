use openssl::hash::MessageDigest;

use super::{Received, Verdict, hashed, keyed, same, to_base64};

pub struct Client<'a> {
    pub access_token: &'a str,
    pub client_token: &'a str,
    pub client_secret: &'a str,
    pub headers_to_sign: &'a [&'a str],
    pub most_body_bytes: usize,
}

impl Client<'_> {
    pub fn check(&self, received: &Received) -> Verdict {
        let sha256 = MessageDigest::sha256();
        let sent = received.login("EG1-HMAC-SHA256")?;
        let parts: Vec<(&str, &str)> = sent
            .split(';')
            .filter_map(|part| part.split_once('='))
            .collect();
        let [
            ("client_token", client_token),
            ("access_token", access_token),
            ("timestamp", timestamp),
            ("nonce", nonce),
            ("signature", signature),
        ] = parts[..]
        else {
            return Err("the fields are not the usual five".to_owned());
        };
        same("client token", client_token, self.client_token)?;
        same("access token", access_token, self.access_token)?;
        if timestamp.len() != 22 || !timestamp.ends_with("+0000") || nonce.is_empty() {
            return Err(format!("timestamp {timestamp}, nonce {nonce}"));
        }
        let mut signed = Vec::new();
        for name in self.headers_to_sign {
            if let Some(value) = received.header(name) {
                let words: Vec<&str> = value.split_whitespace().collect();
                signed.push(format!("{}:{}", name.to_lowercase(), words.join(" ")));
            }
        }
        let body = &received.body[..received.body.len().min(self.most_body_bytes)];
        let content = if received.method == "POST" && !body.is_empty() {
            to_base64(&hashed(sha256, body)?)
        } else {
            String::new()
        };
        let unsigned = received
            .header("authorization")
            .and_then(|value| value.strip_suffix(signature)?.strip_suffix("signature="))
            .ok_or("no signature")?;
        let host = received.header("host").ok_or("no Host header")?;
        let text = format!(
            "{}\t{}\t{host}\t{}\t{}\t{content}\t{unsigned}",
            received.method,
            received.scheme(),
            received.target,
            signed.join("\t"),
        );
        let key = to_base64(&keyed(
            sha256,
            self.client_secret.as_bytes(),
            timestamp.as_bytes(),
        )?);
        let right = keyed(sha256, key.as_bytes(), text.as_bytes())?;
        same("signature", signature, &to_base64(&right))
    }
}
