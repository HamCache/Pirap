use serde::{Deserialize, Serialize};

use crate::document::Extra;
use crate::name::VarName;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VariableValue {
    Plain(String),
    Secret,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "VariableFields", into = "VariableFields")]
pub struct Variable {
    pub name: VarName,
    pub value: VariableValue,
    pub enabled: bool,
    pub description: String,
    pub origin: Origin,
    pub source: Option<String>,
    pub extra: Extra,
}

impl Variable {
    pub fn plain(name: VarName, value: impl Into<String>) -> Self {
        Self::with_value(name, VariableValue::Plain(value.into()))
    }

    pub fn secret(name: VarName) -> Self {
        Self::with_value(name, VariableValue::Secret)
    }

    fn with_value(name: VarName, value: VariableValue) -> Self {
        Self {
            name,
            value,
            enabled: true,
            description: String::new(),
            origin: Origin::Typed,
            source: None,
            extra: Extra::new(),
        }
    }

    pub fn is_secret(&self) -> bool {
        self.value == VariableValue::Secret
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(from = "String", into = "String")]
pub enum Origin {
    #[default]
    Typed,
    Script,
    Imported(ImportKind),
}

impl From<String> for Origin {
    fn from(raw: String) -> Self {
        match raw.as_str() {
            "typed" => Self::Typed,
            "script" => Self::Script,
            _ => Self::Imported(ImportKind::from(raw)),
        }
    }
}

impl From<Origin> for String {
    fn from(origin: Origin) -> Self {
        match origin {
            Origin::Typed => "typed".to_owned(),
            Origin::Script => "script".to_owned(),
            Origin::Imported(kind) => kind.into(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(from = "String", into = "String")]
pub enum ImportKind {
    Dotenv,
    Envrc,
    Cargo,
    Compose,
    Json,
    Yaml,
    Postman,
    Insomnia,
    Bruno,
    Other(String),
}

impl From<String> for ImportKind {
    fn from(raw: String) -> Self {
        match raw.as_str() {
            "dotenv" => Self::Dotenv,
            "envrc" => Self::Envrc,
            "cargo" => Self::Cargo,
            "compose" => Self::Compose,
            "json" => Self::Json,
            "yaml" => Self::Yaml,
            "postman" => Self::Postman,
            "insomnia" => Self::Insomnia,
            "bruno" => Self::Bruno,
            _ => Self::Other(raw),
        }
    }
}

impl From<ImportKind> for String {
    fn from(kind: ImportKind) -> Self {
        match kind {
            ImportKind::Dotenv => "dotenv",
            ImportKind::Envrc => "envrc",
            ImportKind::Cargo => "cargo",
            ImportKind::Compose => "compose",
            ImportKind::Json => "json",
            ImportKind::Yaml => "yaml",
            ImportKind::Postman => "postman",
            ImportKind::Insomnia => "insomnia",
            ImportKind::Bruno => "bruno",
            ImportKind::Other(raw) => return raw,
        }
        .to_owned()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("a secret variable must not have its value in this file")]
pub struct SecretValueInFile;

#[derive(Clone, Serialize, Deserialize)]
struct VariableFields {
    name: VarName,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    value: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    secret: bool,
    #[serde(default = "enabled", skip_serializing_if = "Clone::clone")]
    enabled: bool,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    description: String,
    #[serde(default, skip_serializing_if = "is_typed")]
    origin: Origin,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    source: Option<String>,
    #[serde(flatten)]
    extra: Extra,
}

fn enabled() -> bool {
    true
}

fn is_typed(origin: &Origin) -> bool {
    *origin == Origin::Typed
}

impl TryFrom<VariableFields> for Variable {
    type Error = SecretValueInFile;

    fn try_from(fields: VariableFields) -> Result<Self, Self::Error> {
        let value = match (fields.secret, fields.value.unwrap_or_default()) {
            (true, value) if !value.is_empty() => return Err(SecretValueInFile),
            (true, _) => VariableValue::Secret,
            (false, value) => VariableValue::Plain(value),
        };
        Ok(Self {
            name: fields.name,
            value,
            enabled: fields.enabled,
            description: fields.description,
            origin: fields.origin,
            source: fields.source,
            extra: fields.extra,
        })
    }
}

impl From<Variable> for VariableFields {
    fn from(variable: Variable) -> Self {
        let (value, secret) = match variable.value {
            VariableValue::Plain(value) => (Some(value), false),
            VariableValue::Secret => (None, true),
        };
        Self {
            name: variable.name,
            value,
            secret,
            enabled: variable.enabled,
            description: variable.description,
            origin: variable.origin,
            source: variable.source,
            extra: variable.extra,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_plain_variable_writes_only_what_differs_from_the_default() {
        let variable = Variable::plain(VarName::parse("port").unwrap(), "3000");
        assert_eq!(
            serde_json::to_string(&variable).unwrap(),
            r#"{"name":"port","value":"3000"}"#
        );
    }

    #[test]
    fn a_secret_variable_is_written_without_a_value() {
        let variable = Variable {
            enabled: false,
            origin: Origin::Imported(ImportKind::Dotenv),
            source: Some(".env".to_owned()),
            ..Variable::secret(VarName::parse("api_token").unwrap())
        };
        let text = r#"{"name":"api_token","secret":true,"enabled":false,"origin":"dotenv","source":".env"}"#;
        assert_eq!(serde_json::to_string(&variable).unwrap(), text);
        assert_eq!(serde_json::from_str::<Variable>(text).unwrap(), variable);
    }

    #[test]
    fn a_secret_value_in_the_file_is_refused_without_being_repeated() {
        let error = serde_json::from_str::<Variable>(
            r#"{"name":"api_token","secret":true,"value":"hunter2"}"#,
        )
        .unwrap_err();
        assert!(!error.to_string().contains("hunter2"));
        assert!(error.to_string().contains("secret variable"));
    }

    #[test]
    fn an_origin_of_a_newer_app_survives() {
        let text = r#"{"name":"a","value":"1","origin":"vault","color":"red"}"#;
        let variable: Variable = serde_json::from_str(text).unwrap();
        assert_eq!(
            variable.origin,
            Origin::Imported(ImportKind::Other("vault".to_owned()))
        );
        assert_eq!(serde_json::to_string(&variable).unwrap(), text);
    }

    #[test]
    fn every_known_origin_reads_back() {
        for raw in [
            "typed", "script", "dotenv", "envrc", "cargo", "compose", "json", "yaml", "postman",
            "insomnia", "bruno",
        ] {
            let origin = Origin::from(raw.to_owned());
            assert!(!matches!(origin, Origin::Imported(ImportKind::Other(_))));
            assert_eq!(String::from(origin), raw);
        }
    }
}
