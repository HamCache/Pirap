use openssl::hash::MessageDigest;

use super::{Received, attribute, attributes, hashed, needed, same, to_hex};

pub struct Challenge<'a> {
    pub realm: &'a str,
    pub nonce: &'a str,
    pub algorithm: Option<&'a str>,
    pub qop: Option<&'a str>,
    pub opaque: Option<&'a str>,
    pub is_stale: bool,
}

pub struct Login {
    pub nonce_count: Option<String>,
    pub client_nonce: Option<String>,
    pub qop: Option<String>,
}

impl Challenge<'_> {
    pub fn header(&self) -> (String, String) {
        let realm = self.realm.replace('\\', "\\\\").replace('"', "\\\"");
        let mut text = format!("Digest realm=\"{realm}\", nonce=\"{}\"", self.nonce);
        if let Some(algorithm) = self.algorithm {
            text += &format!(", algorithm={algorithm}");
        }
        if let Some(qop) = self.qop {
            text += &format!(", qop=\"{qop}\"");
        }
        if let Some(opaque) = self.opaque {
            text += &format!(", opaque=\"{opaque}\"");
        }
        if self.is_stale {
            text += ", stale=true";
        }
        ("WWW-Authenticate".to_owned(), text)
    }

    pub fn check(
        &self,
        received: &Received,
        username: &str,
        password: &str,
    ) -> Result<Login, String> {
        let sent = attributes(received.login("Digest")?);
        let get = |name: &str| attribute(&sent, name);
        same("username", &needed(&sent, "username")?, username)?;
        same("realm", &needed(&sent, "realm")?, self.realm)?;
        same("nonce", &needed(&sent, "nonce")?, self.nonce)?;
        same("uri", &needed(&sent, "uri")?, &received.target)?;
        same(
            "opaque",
            &get("opaque").unwrap_or_default(),
            self.opaque.unwrap_or_default(),
        )?;
        same(
            "algorithm",
            &get("algorithm").unwrap_or_default(),
            self.algorithm.unwrap_or_default(),
        )?;
        let written = self.algorithm.unwrap_or("MD5");
        let plain = written.strip_suffix("-sess").unwrap_or(written);
        let kind = match plain {
            "MD5" => MessageDigest::md5(),
            "SHA-256" => MessageDigest::sha256(),
            "SHA-512-256" => MessageDigest::from_name("SHA512-256").ok_or("no SHA-512/256")?,
            _ => return Err(format!("{written} is unknown")),
        };
        let of =
            |parts: &[&str]| Ok::<_, String>(to_hex(&hashed(kind, parts.join(":").as_bytes())?));

        let mut a1 = of(&[username, self.realm, password])?;
        if plain != written {
            a1 = of(&[&a1, self.nonce, &needed(&sent, "cnonce")?])?;
        }
        let qop = get("qop");
        let a2 = if qop.as_deref() == Some("auth-int") {
            let body = to_hex(&hashed(kind, &received.body)?);
            of(&[&received.method, &received.target, &body])?
        } else {
            of(&[&received.method, &received.target])?
        };
        let right = match (&qop, self.qop) {
            (Some(qop), Some(offered)) if offered.split(',').any(|one| one == qop) => {
                let (count, mine) = (needed(&sent, "nc")?, needed(&sent, "cnonce")?);
                of(&[&a1, self.nonce, &count, &mine, qop, &a2])?
            }
            (None, None) => of(&[&a1, self.nonce, &a2])?,
            _ => return Err(format!("qop is {qop:?}, offered was {:?}", self.qop)),
        };
        same("response", &needed(&sent, "response")?, &right)?;
        Ok(Login {
            nonce_count: get("nc"),
            client_nonce: get("cnonce"),
            qop,
        })
    }
}
