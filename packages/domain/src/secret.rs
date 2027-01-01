use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

use crate::address::{Address, AddressError};
use crate::document::CertificateId;
use crate::name::VarName;
use crate::script_value::ScriptValue;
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
    const SCRIPT_JSON: &'static str = "script_json";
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

    pub fn pfx_passphrase() -> Self {
        Self(format!("{}/pfx_passphrase", Self::CERTIFICATE))
    }

    pub fn certificate_of_a_row(id: &CertificateId) -> Self {
        Self(format!("{}/{id}", Self::CERTIFICATE))
    }

    pub fn oauth2(name: TokenSlot) -> Self {
        Self(format!("{}/{}", Self::OAUTH2, name.key()))
    }

    pub fn set_by_a_script(name: &VarName) -> Self {
        Self(format!("{}/{name}", Self::SCRIPT))
    }

    fn json_set_by_a_script(name: &VarName) -> Self {
        Self(format!("{}/{name}", Self::SCRIPT_JSON))
    }

    pub fn for_a_script_value(name: &VarName, value: &ScriptValue) -> Self {
        match value {
            ScriptValue::Text(_) => Self::set_by_a_script(name),
            ScriptValue::Json(_) => Self::json_set_by_a_script(name),
        }
    }

    pub fn all_set_by_a_script(name: &VarName) -> [Self; 2] {
        [
            Self::set_by_a_script(name),
            Self::json_set_by_a_script(name),
        ]
    }

    pub fn is_json(&self) -> bool {
        self.area() == Self::SCRIPT_JSON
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
            .or_else(|| self.name_in(Self::SCRIPT_JSON))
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

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ServerOrigin {
    is_tls: bool,
    host: String,
    port: u16,
}

impl ServerOrigin {
    pub fn of(address: &Address) -> Self {
        Self {
            is_tls: address.is_tls,
            host: address.host.clone(),
            port: address.port,
        }
    }
}

impl fmt::Display for ServerOrigin {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let scheme = if self.is_tls { "https" } else { "http" };
        write!(f, "{scheme}://{}:{}", self.host, self.port)
    }
}

impl FromStr for ServerOrigin {
    type Err = AddressError;

    fn from_str(text: &str) -> Result<Self, AddressError> {
        Address::of(text).map(|address| Self::of(&address))
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Reach {
    Private,
    From(BTreeSet<ServerOrigin>),
    NothingPrivate,
    #[default]
    Unknown,
}

impl Reach {
    pub fn is_as_strict_as(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Private, _) | (_, Self::NothingPrivate) | (Self::Unknown, Self::Unknown) => true,
            (Self::From(ours), Self::From(theirs)) => ours.is_superset(theirs),
            (
                Self::From(_) | Self::NothingPrivate | Self::Unknown,
                Self::Private | Self::From(_) | Self::Unknown,
            ) => false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LocalValue {
    pub value: ScriptValue,
    pub reach: Reach,
}

impl LocalValue {
    pub fn text(&self) -> &str {
        self.value.text()
    }

    #[must_use]
    pub fn with_text(&self, text: String) -> Self {
        Self {
            value: self.value.with_text(text),
            reach: self.reach.clone(),
        }
    }
}

impl<T: Into<ScriptValue>> From<T> for LocalValue {
    fn from(value: T) -> Self {
        Self {
            value: value.into(),
            reach: Reach::Unknown,
        }
    }
}

pub type LocalMap = BTreeMap<VarName, LocalValue>;

pub fn secret_set_by_a_script<'a>(
    secrets: &'a SecretMap,
    name: &VarName,
) -> Option<(&'a SecretSlot, &'a SecretValue)> {
    let slots = SecretSlot::all_set_by_a_script(name);
    slots.iter().find_map(|slot| secrets.get_key_value(slot))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_mark_takes_the_place_of_another_only_when_it_asks_as_often() {
        let from =
            |urls: &[&str]| Reach::From(urls.iter().map(|url| url.parse().unwrap()).collect());
        let one = || from(&["https://api.test/orders"]);
        let two = || from(&["https://api.test", "http://api.test"]);
        for (ours, theirs) in [
            (Reach::Private, two()),
            (Reach::Private, Reach::Unknown),
            (two(), one()),
            (Reach::Unknown, Reach::Unknown),
            (one(), Reach::NothingPrivate),
        ] {
            assert!(ours.is_as_strict_as(&theirs), "{ours:?} {theirs:?}");
        }
        for (ours, theirs) in [
            (two(), Reach::Private),
            (one(), two()),
            (one(), Reach::Unknown),
            (Reach::Unknown, one()),
            (Reach::NothingPrivate, one()),
            (Reach::NothingPrivate, Reach::Private),
        ] {
            assert!(!ours.is_as_strict_as(&theirs), "{ours:?} {theirs:?}");
        }
    }

    #[test]
    fn an_origin_is_read_as_it_was_written_and_has_no_path() {
        for (url, written) in [
            ("https://API.test/orders?a=1", "https://api.test:443"),
            ("http://127.0.0.1:9200/", "http://127.0.0.1:9200"),
            ("http://[::1]:80", "http://[::1]:80"),
        ] {
            let origin: ServerOrigin = url.parse().unwrap();
            assert_eq!(origin.to_string(), written);
            assert_eq!(written.parse(), Ok(origin));
        }
        assert!("api.test".parse::<ServerOrigin>().is_err());
    }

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
    fn a_secret_that_a_script_set_says_in_its_slot_if_it_is_json() {
        let name = VarName::parse("team/token").unwrap();
        let five = |value: ScriptValue| SecretSlot::for_a_script_value(&name, &value);
        let text = five(ScriptValue::Text("5".to_owned()));
        let json = five(ScriptValue::Json("5".to_owned()));
        assert_eq!(json.as_str(), "script_json/team/token");
        assert_eq!([text.is_json(), json.is_json()], [false, true]);
        for slot in [&text, &json] {
            assert_eq!(slot.as_set_by_a_script(), Some(name.clone()));
            assert!(slot.holds_a_secret() && !slot.is_of_a_field());
            let secrets = SecretMap::from([(slot.clone(), SecretValue::new("5"))]);
            let found = secret_set_by_a_script(&secrets, &name);
            assert_eq!(found, Some((slot, &SecretValue::new("5"))));
        }
        assert_eq!(SecretSlot::all_set_by_a_script(&name), [text, json]);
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
