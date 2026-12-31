use std::collections::BTreeMap;
use std::fmt;

use serde::{Deserialize, Serialize};

use crate::name::VarName;
use crate::text::text_value;

pub const HIDDEN: &str = "***";

#[derive(Clone, PartialEq, Eq)]
pub struct SecretValue(String);

impl SecretValue {
    pub fn new(value: impl Into<String>) -> Self {
        Self(value.into())
    }

    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for SecretValue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(HIDDEN)
    }
}

impl fmt::Display for SecretValue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(HIDDEN)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("a secret slot looks like variables/api_token")]
pub struct SlotError;

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct SecretSlot(String);

text_value!(SecretSlot, SlotError);

impl SecretSlot {
    const VARIABLES: &'static str = "variables";
    const AUTH: &'static str = "auth";
    const PROXY: &'static str = "proxy";
    const CERTIFICATE: &'static str = "certificate";
    const OAUTH2: &'static str = "oauth2";
    const SCRIPT: &'static str = "script";
    const FACTS_ABOUT_A_TOKEN: [&'static str; 2] = ["oauth2/expires_at", "oauth2/made_for"];

    pub fn parse(raw: &str) -> Result<Self, SlotError> {
        match raw.split_once('/') {
            Some((area, name))
                if !area.is_empty() && !name.is_empty() && !raw.contains(char::is_control) =>
            {
                Ok(Self(raw.to_owned()))
            }
            Some(_) | None => Err(SlotError),
        }
    }

    pub fn variable(name: &VarName) -> Self {
        Self(format!("{}/{name}", Self::VARIABLES))
    }

    pub fn auth(field: &VarName) -> Self {
        Self(format!("{}/{field}", Self::AUTH))
    }

    pub fn auth_field(field: &str) -> Self {
        Self(format!("{}/{field}", Self::AUTH))
    }

    pub fn proxy_password() -> Self {
        Self(format!("{}/password", Self::PROXY))
    }

    pub fn certificate_passphrase() -> Self {
        Self(format!("{}/passphrase", Self::CERTIFICATE))
    }

    pub fn oauth2(name: TokenSlot) -> Self {
        Self(format!("{}/{}", Self::OAUTH2, name.key()))
    }

    pub fn set_by_a_script(name: &VarName) -> Self {
        Self(format!("{}/{name}", Self::SCRIPT))
    }

    fn area(&self) -> &str {
        self.0.split_once('/').map_or("", |(area, _)| area)
    }

    pub fn is_of_a_field(&self) -> bool {
        [Self::AUTH, Self::PROXY, Self::CERTIFICATE].contains(&self.area())
    }

    pub fn is_of_a_token(&self) -> bool {
        self.area() == Self::OAUTH2
    }

    pub fn holds_a_secret(&self) -> bool {
        !Self::FACTS_ABOUT_A_TOKEN.contains(&self.as_str())
    }

    pub fn as_variable(&self) -> Option<VarName> {
        self.name_in(Self::VARIABLES)
    }

    pub fn as_set_by_a_script(&self) -> Option<VarName> {
        self.name_in(Self::SCRIPT)
    }

    fn name_in(&self, wanted: &str) -> Option<VarName> {
        let (area, name) = self.0.split_once('/')?;
        (area == wanted)
            .then(|| VarName::parse(name).ok())
            .flatten()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TokenSlot {
    Access,
    Refresh,
    Id,
    ExpiresAt,
    MadeFor,
}

impl TokenSlot {
    pub const ALL: [Self; 5] = [
        Self::Access,
        Self::Refresh,
        Self::Id,
        Self::ExpiresAt,
        Self::MadeFor,
    ];

    fn key(self) -> &'static str {
        match self {
            Self::Access => "access_token",
            Self::Refresh => "refresh_token",
            Self::Id => "id_token",
            Self::ExpiresAt => "expires_at",
            Self::MadeFor => "made_for",
        }
    }
}

pub type SecretMap = BTreeMap<SecretSlot, SecretValue>;

pub type LocalMap = BTreeMap<VarName, String>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_secret_never_prints() {
        let map = SecretMap::from([(
            SecretSlot::parse("variables/api_token").unwrap(),
            SecretValue::new("hunter2"),
        )]);
        let printed = format!("{map:?} {map:#?} {}", SecretValue::new("hunter2"));
        assert!(!printed.contains("hunter2"));
        assert!(printed.contains("api_token"));
        assert!(printed.ends_with(HIDDEN));
    }

    #[test]
    fn a_slot_knows_its_variable() {
        let name = VarName::parse("team/token").unwrap();
        let slot = SecretSlot::variable(&name);
        assert_eq!(slot.as_str(), "variables/team/token");
        assert_eq!(slot.as_variable(), Some(name));
        let password = VarName::parse("password").unwrap();
        assert_eq!(SecretSlot::auth(&password).as_str(), "auth/password");
        assert_eq!(SecretSlot::auth(&password).as_variable(), None);
        let from_a_script = SecretSlot::set_by_a_script(&password);
        assert_eq!(from_a_script.as_str(), "script/password");
        assert_eq!(from_a_script.as_variable(), None);
        assert_eq!(from_a_script.as_set_by_a_script(), Some(password));
        assert!(from_a_script.holds_a_secret());
    }

    #[test]
    fn the_time_a_token_ends_is_no_secret_and_every_other_value_is() {
        let hidden = |slot: TokenSlot| SecretSlot::oauth2(slot).holds_a_secret();
        assert_eq!(TokenSlot::ALL.map(hidden), [true, true, true, false, false]);
        assert!(SecretSlot::proxy_password().holds_a_secret());
        assert!(SecretSlot::proxy_password().is_of_a_field());
        assert!(!SecretSlot::oauth2(TokenSlot::Access).is_of_a_field());
        assert!(SecretSlot::oauth2(TokenSlot::Access).is_of_a_token());
    }

    #[test]
    fn a_slot_of_a_newer_app_is_kept_and_a_broken_one_is_not() {
        assert!(SecretSlot::parse("proxy/password").is_ok());
        for raw in ["", "token", "/token", "variables/", "a/b\n"] {
            assert_eq!(SecretSlot::parse(raw), Err(SlotError), "{raw:?}");
        }
    }
}
