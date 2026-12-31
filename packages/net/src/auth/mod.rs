mod added;
mod aws;
mod aws_host;
mod basic;
mod challenge;
pub(crate) mod crypto;
mod digest;
mod edgegrid;
mod encoding;
mod hawk;
mod jwt;
mod ntlm;
mod oauth1;
#[cfg(test)]
mod tests;
mod text;

use pirap_application::ports::{Credentials, SendError};
use pirap_domain::request::Place;

use crate::wire::Unsigned;
use added::Added;

pub struct Moment {
    pub unix_millis: i64,
    pub random: [u8; 32],
}

impl Moment {
    fn seconds(&self) -> i64 {
        self.unix_millis.div_euclid(1000)
    }

    fn nonce(&self) -> String {
        encoding::hex(&self.random[..16])
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Next {
    Done,
    SendAgain { on_the_same_connection: bool },
}

pub struct Signer {
    credentials: Credentials,
    added: Added,
    leaves_it_to_the_user: bool,
    digest: digest::Talk,
    ntlm: ntlm::Talk,
}

impl Signer {
    pub fn new(credentials: Credentials) -> Self {
        Self {
            credentials,
            added: Added::default(),
            leaves_it_to_the_user: false,
            digest: digest::Talk::default(),
            ntlm: ntlm::Talk::default(),
        }
    }

    pub fn sign(&mut self, request: &mut Unsigned<'_>, moment: &Moment) -> Result<(), SendError> {
        let added = &mut self.added;
        added.take_back(request);
        self.leaves_it_to_the_user = writes_authorization(&self.credentials)
            && header_of(request, added::AUTHORIZATION).is_some();
        if self.leaves_it_to_the_user {
            return Ok(());
        }
        match &self.credentials {
            Credentials::None => Ok(()),
            Credentials::Text { place, name, value } => {
                text::sign(*place, name, value, request, added)
            }
            Credentials::Basic { username, password } => {
                basic::sign(username, password, request, added)
            }
            Credentials::Jwt(login) => jwt::sign(login, request, added),
            Credentials::Digest(login) => self.digest.sign(login, request, moment, added),
            Credentials::OAuth1(login) => oauth1::sign(login, request, moment, added),
            Credentials::AwsSignature(login) => aws::sign(login, request, moment, added),
            Credentials::Ntlm(login) => self.ntlm.sign(login, request, moment, added),
            Credentials::Hawk(login) => hawk::sign(login, request, moment, added),
            Credentials::EdgeGrid(login) => edgegrid::sign(login, request, moment, added),
        }
    }

    pub fn answer(&mut self, status: u16, headers: &[(String, String)]) -> Result<Next, SendError> {
        if self.leaves_it_to_the_user {
            return Ok(Next::Done);
        }
        match &self.credentials {
            Credentials::Digest(login) => self.digest.answer(login, status, headers),
            Credentials::Ntlm(login) => self.ntlm.answer(login, status, headers),
            Credentials::None
            | Credentials::Text { .. }
            | Credentials::Basic { .. }
            | Credentials::Jwt(_)
            | Credentials::OAuth1(_)
            | Credentials::AwsSignature(_)
            | Credentials::Hawk(_)
            | Credentials::EdgeGrid(_) => Ok(Next::Done),
        }
    }
}

pub fn writes_authorization(credentials: &Credentials) -> bool {
    match credentials {
        Credentials::None => false,
        Credentials::Text { place, name, .. } => {
            *place == Place::Header && name.eq_ignore_ascii_case(added::AUTHORIZATION)
        }
        Credentials::Jwt(login) => login.place == Place::Header,
        Credentials::OAuth1(login) => login.place != Place::Query,
        Credentials::AwsSignature(login) => login.place != Place::Query,
        Credentials::Basic { .. }
        | Credentials::Digest(_)
        | Credentials::Ntlm(_)
        | Credentials::Hawk(_)
        | Credentials::EdgeGrid(_) => true,
    }
}

fn refused(reason: impl Into<String>) -> SendError {
    SendError::BadCredentials(reason.into())
}

fn header_of<'a>(request: &'a Unsigned<'_>, name: &str) -> Option<&'a str> {
    let mut headers = request.headers.iter();
    headers
        .find(|(known, _)| known.eq_ignore_ascii_case(name))
        .map(|(_, value)| value.as_str())
}

fn content_type(request: &Unsigned<'_>) -> String {
    let written = header_of(request, "content-type").or_else(|| request.body.content_type());
    let kind = written.and_then(|text| text.split(';').next());
    kind.unwrap_or_default().trim().to_ascii_lowercase()
}

fn usual_port(is_tls: bool) -> u16 {
    if is_tls { 443 } else { 80 }
}

fn authority(request: &Unsigned<'_>) -> String {
    if let Some(host) = header_of(request, "host") {
        return host.trim().to_owned();
    }
    let target = &request.target;
    let host = if target.host.contains(':') && !target.host.starts_with('[') {
        format!("[{}]", target.host)
    } else {
        target.host.clone()
    };
    if target.port == usual_port(target.is_tls) {
        host
    } else {
        format!("{host}:{}", target.port)
    }
}

fn host_and_port(request: &Unsigned<'_>) -> (String, u16) {
    let authority = authority(request).to_ascii_lowercase();
    let usual = usual_port(request.target.is_tls);
    let split = authority.rsplit_once(':').and_then(|(host, port)| {
        let port = port.parse().ok()?;
        Some((host.to_owned(), port))
    });
    split.unwrap_or((authority, usual))
}

fn path_and_query(request: &Unsigned<'_>) -> String {
    let target = &request.target;
    let path = if target.path.is_empty() {
        "/"
    } else {
        &target.path
    };
    match &target.query {
        Some(query) => format!("{path}?{query}"),
        None => path.to_owned(),
    }
}
