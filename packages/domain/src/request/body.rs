use serde::{Deserialize, Serialize};

use crate::document::{Extra, HeaderEntry};

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Body {
    #[default]
    None,
    FormData {
        #[serde(default)]
        rows: Vec<FormRow>,
    },
    Urlencoded {
        #[serde(default)]
        rows: Vec<HeaderEntry>,
    },
    Raw {
        #[serde(default)]
        language: RawLanguage,
        #[serde(default)]
        text: String,
    },
    Binary {
        #[serde(default)]
        file: String,
    },
    #[serde(rename = "graphql")]
    GraphQl(GraphQl),
}

impl Body {
    pub fn is_none(&self) -> bool {
        matches!(self, Self::None)
    }
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct GraphQl {
    #[serde(default)]
    pub query: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub variables: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub operation: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FormRow {
    pub name: String,
    #[serde(flatten)]
    pub value: FormValue,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub content_type: String,
    #[serde(default = "enabled", skip_serializing_if = "Clone::clone")]
    pub enabled: bool,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    #[serde(flatten)]
    pub extra: Extra,
}

fn enabled() -> bool {
    true
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FormValue {
    Value(String),
    #[serde(rename = "file")]
    Attached(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RawLanguage {
    #[default]
    Json,
    Text,
    Javascript,
    Html,
    Xml,
}

impl RawLanguage {
    pub const ALL: [Self; 5] = [
        Self::Json,
        Self::Text,
        Self::Javascript,
        Self::Html,
        Self::Xml,
    ];

    pub fn content_type(self) -> &'static str {
        match self {
            Self::Json => "application/json",
            Self::Text => "text/plain",
            Self::Javascript => "application/javascript",
            Self::Html => "text/html",
            Self::Xml => "application/xml",
        }
    }
}
