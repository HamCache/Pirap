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

    pub fn as_variable(&self) -> Option<VarName> {
        let (area, name) = self.0.split_once('/')?;
        (area == Self::VARIABLES)
            .then(|| VarName::parse(name).ok())
            .flatten()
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
    }

    #[test]
    fn a_slot_of_a_newer_app_is_kept_and_a_broken_one_is_not() {
        assert!(SecretSlot::parse("proxy/password").is_ok());
        for raw in ["", "token", "/token", "variables/", "a/b\n"] {
            assert_eq!(SecretSlot::parse(raw), Err(SlotError), "{raw:?}");
        }
    }
}
