use std::collections::BTreeSet;

use pirap_domain::request::{Auth, AuthError, AuthKind, OAuth2, OpenIdConnect, Place, TokenChoice};
use pirap_domain::{
    AuthData, Carried, ContentHash, DocPath, Redactor, SecretMap, SecretSlot, SecretValue,
    TokenSlot,
};

use super::fill::{Filled, Filling};
use super::{Level, Missing, SendProblem};
use crate::ports::Credentials;

#[derive(Clone)]
pub(crate) struct LoginSecrets {
    pub carried: BTreeSet<Carried>,
    pub secrets: Vec<SecretValue>,
}

#[derive(Clone)]
pub(crate) struct Login {
    pub holder: DocPath,
    pub oauth2: OAuth2,
    pub discovery_url: Option<String>,
    pub token: TokenChoice,
    pub made_for: ContentHash,
    pub kept: SecretMap,
    pub known: LoginSecrets,
}

impl Login {
    pub fn token_slot(&self) -> TokenSlot {
        match self.token {
            TokenChoice::Access => TokenSlot::Access,
            TokenChoice::Id => TokenSlot::Id,
        }
    }

    pub fn carried(&self) -> Carried {
        Carried::Secret {
            document: self.holder.clone(),
            slot: SecretSlot::oauth2(self.token_slot()),
        }
    }
}

pub(super) type ReadAuth = (Credentials, Option<Box<Login>>);

fn required(kind: AuthKind) -> &'static [&'static str] {
    match kind {
        AuthKind::Bearer => &["token"],
        AuthKind::ApiKey => &["value"],
        AuthKind::Jwt => &["secret"],
        AuthKind::AwsSignature => &["secret_key"],
        AuthKind::Hawk => &["key"],
        AuthKind::EdgeGrid => &["client_secret", "client_token", "access_token"],
        AuthKind::None
        | AuthKind::Basic
        | AuthKind::OAuth2
        | AuthKind::OpenIdConnect
        | AuthKind::Digest
        | AuthKind::OAuth1
        | AuthKind::Ntlm => &[],
    }
}

pub(super) fn read(
    holder: &Level,
    data: &AuthData,
    environment: Option<&DocPath>,
    filling: &mut Filling<'_>,
    into: &mut Filled,
) -> Result<ReadAuth, SendProblem> {
    let kind = AuthKind::of(data)?;
    let is_a_login = matches!(kind, AuthKind::OAuth2 | AuthKind::OpenIdConnect);
    let mut of_the_login = Filled::default();
    let known = if is_a_login {
        &mut of_the_login
    } else {
        &mut *into
    };
    let slots = kind
        .secret_fields()
        .iter()
        .map(|field| (*field, SecretSlot::auth_field(field)));
    let slots: Vec<(&str, SecretSlot)> = slots.collect();
    let mut read = {
        let shared = std::cell::RefCell::new((filling, known));
        let field = |name: &str| {
            let (filling, known) = &mut *shared.borrow_mut();
            let written = data.text(name);
            match slots.iter().find(|(field, _)| *field == name) {
                Some((_, slot)) => {
                    let text = filling.secret_field(holder, slot, written.as_deref(), known);
                    if text.is_empty() && required(kind).contains(&name) {
                        filling.missing.insert(Missing::SecretField(slot.clone()));
                    }
                    Some(text)
                }
                None => written.map(|text| filling.fill(&text, known)),
            }
        };
        Auth::read(kind, &field)
    };
    if let Err(AuthError::UnknownChoice { value, .. }) = &mut read {
        let secrets = of_the_login.secrets.iter().chain(&into.secrets);
        *value = Redactor::new(secrets).redact(value).to_string();
    }
    let auth = read?;
    let login = |oauth2: OAuth2, discovery_url: Option<String>, token| {
        let login = Box::new(Login {
            holder: holder.path.clone(),
            made_for: made_for(&oauth2, discovery_url.as_deref(), environment),
            oauth2,
            discovery_url,
            token,
            kept: holder.token.clone(),
            known: LoginSecrets {
                carried: of_the_login.carried.clone(),
                secrets: of_the_login.secrets.clone(),
            },
        });
        (Credentials::None, Some(login))
    };
    let ready = match auth {
        Auth::None => Credentials::None,
        Auth::Bearer { prefix, token } => in_a_header(&prefix, &token),
        Auth::Basic { username, password } => Credentials::Basic { username, password },
        Auth::ApiKey { name, value, place } => Credentials::Text { place, name, value },
        Auth::Jwt(jwt) => Credentials::Jwt(jwt),
        Auth::Digest(login) => Credentials::Digest(login),
        Auth::OAuth1(auth) => Credentials::OAuth1(auth),
        Auth::AwsSignature(auth) => Credentials::AwsSignature(auth),
        Auth::Ntlm(login) => Credentials::Ntlm(login),
        Auth::Hawk(auth) => Credentials::Hawk(auth),
        Auth::EdgeGrid(auth) => Credentials::EdgeGrid(auth),
        Auth::OAuth2(oauth2) => return Ok(login(oauth2, None, TokenChoice::Access)),
        Auth::OpenIdConnect(OpenIdConnect {
            discovery_url,
            token,
            login: oauth2,
        }) => return Ok(login(oauth2, Some(discovery_url), token)),
    };
    Ok((ready, None))
}

fn made_for(
    login: &OAuth2,
    discovery_url: Option<&str>,
    environment: Option<&DocPath>,
) -> ContentHash {
    let parts = [
        environment.map_or("", DocPath::as_str),
        discovery_url.unwrap_or_default(),
        login.grant.key(),
        &login.auth_url,
        &login.token_url,
        &login.client_id,
        &login.username,
        &login.scope,
    ];
    let text = serde_json::to_vec(&parts).expect("a list of texts is JSON");
    ContentHash::of(&text)
}

fn in_a_header(prefix: &str, token: &SecretValue) -> Credentials {
    let prefix = prefix.trim();
    let space = if prefix.is_empty() { "" } else { " " };
    Credentials::Text {
        place: Place::Header,
        name: "Authorization".to_owned(),
        value: SecretValue::new(format!("{prefix}{space}{}", token.expose())),
    }
}

pub(crate) fn with_token(login: &OAuth2, token: &SecretValue) -> Credentials {
    match login.place {
        Place::Header => in_a_header(&login.prefix, token),
        place @ (Place::Query | Place::Cookie) => Credentials::Text {
            place,
            name: "access_token".to_owned(),
            value: token.clone(),
        },
    }
}
