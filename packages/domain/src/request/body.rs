use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::document::{Extra, HeaderEntry};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "BodyFields", into = "BodyFields")]
pub enum Body {
    None {
        extra: Extra,
    },
    FormData {
        rows: Vec<FormRow>,
        extra: Extra,
    },
    Urlencoded {
        rows: Vec<HeaderEntry>,
        extra: Extra,
    },
    Raw {
        language: RawLanguage,
        text: String,
        extra: Extra,
    },
    Binary {
        file: String,
        extra: Extra,
    },
    GraphQl(GraphQl),
}

impl Default for Body {
    fn default() -> Self {
        Self::None {
            extra: Extra::new(),
        }
    }
}

impl Body {
    pub fn kind(&self) -> BodyKind {
        match self {
            Self::None { .. } => BodyKind::None,
            Self::FormData { .. } => BodyKind::FormData,
            Self::Urlencoded { .. } => BodyKind::Urlencoded,
            Self::Raw { .. } => BodyKind::Raw,
            Self::Binary { .. } => BodyKind::Binary,
            Self::GraphQl(_) => BodyKind::GraphQl,
        }
    }

    #[must_use]
    pub fn turned_into(&self, kind: BodyKind) -> Self {
        let mut fields = BodyFields::from(self.clone());
        fields.kind = kind;
        if kind == BodyKind::FormData {
            for row in fields.rows.iter_mut().flatten() {
                row.keep_a_value_or_a_file();
            }
        }
        let text = serde_json::to_value(fields);
        let turned = text.and_then(serde_json::from_value);
        turned.unwrap_or_else(|_| self.clone())
    }

    pub fn says_nothing(&self) -> bool {
        matches!(self, Self::None { extra } if extra.is_empty())
    }

    pub fn raw(language: RawLanguage, text: impl Into<String>) -> Self {
        Self::Raw {
            language,
            text: text.into(),
            extra: Extra::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct GraphQl {
    pub query: String,
    pub variables: String,
    pub operation: String,
    pub extra: Extra,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "RowFields", into = "RowFields")]
pub struct FormRow {
    pub name: String,
    pub value: FormValue,
    pub content_type: String,
    pub enabled: bool,
    pub description: String,
    pub extra: Extra,
}

impl FormRow {
    pub fn is_sent(&self) -> bool {
        self.enabled && !self.name.trim().is_empty()
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum FormValue {
    Value(String),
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BodyKind {
    #[default]
    None,
    FormData,
    Urlencoded,
    Raw,
    Binary,
    #[serde(rename = "graphql")]
    GraphQl,
}

#[derive(Clone, Default, Serialize, Deserialize)]
struct BodyFields {
    kind: BodyKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    rows: Option<Vec<RowFields>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    language: Option<RawLanguage>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    file: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    query: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    variables: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    operation: Option<String>,
    #[serde(flatten)]
    extra: Extra,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum BodyError {
    #[error("a row of a form has a value or a file, not both and not neither")]
    ValueAndFile,
    #[error("the body has the fields of another kind")]
    FieldsOfAnotherKind,
}

impl TryFrom<BodyFields> for Body {
    type Error = BodyError;

    fn try_from(mut fields: BodyFields) -> Result<Self, Self::Error> {
        let body = match fields.kind {
            BodyKind::None => Self::None {
                extra: fields.kept_for_another_kind()?,
            },
            BodyKind::FormData => {
                let rows = fields.rows.take().unwrap_or_default().into_iter();
                Self::FormData {
                    rows: rows.map(FormRow::try_from).collect::<Result<_, _>>()?,
                    extra: fields.kept_for_another_kind()?,
                }
            }
            BodyKind::Urlencoded => {
                let rows = fields.rows.take().unwrap_or_default().into_iter();
                Self::Urlencoded {
                    rows: rows.map(HeaderEntry::from).collect(),
                    extra: fields.kept_for_another_kind()?,
                }
            }
            BodyKind::Raw => Self::Raw {
                language: fields.language.take().unwrap_or_default(),
                text: fields.text.take().unwrap_or_default(),
                extra: fields.kept_for_another_kind()?,
            },
            BodyKind::Binary => Self::Binary {
                file: fields.file.take().unwrap_or_default(),
                extra: fields.kept_for_another_kind()?,
            },
            BodyKind::GraphQl => Self::GraphQl(GraphQl {
                query: fields.query.take().unwrap_or_default(),
                variables: fields.variables.take().unwrap_or_default(),
                operation: fields.operation.take().unwrap_or_default(),
                extra: fields.kept_for_another_kind()?,
            }),
        };
        Ok(body)
    }
}

impl BodyFields {
    fn kept_for_another_kind(self) -> Result<Extra, BodyError> {
        let Ok(Value::Object(mut fields)) = serde_json::to_value(self) else {
            return Err(BodyError::FieldsOfAnotherKind);
        };
        fields.shift_remove("kind");
        Ok(fields.into_iter().collect())
    }
}

impl From<Body> for BodyFields {
    fn from(body: Body) -> Self {
        let of = |kind, extra| Self {
            kind,
            extra,
            ..Self::default()
        };
        match body {
            Body::None { extra } => of(BodyKind::None, extra),
            Body::FormData { rows, extra } => Self {
                rows: Some(rows.into_iter().map(RowFields::from).collect()),
                ..of(BodyKind::FormData, extra)
            },
            Body::Urlencoded { rows, extra } => Self {
                rows: Some(rows.into_iter().map(RowFields::from).collect()),
                ..of(BodyKind::Urlencoded, extra)
            },
            Body::Raw {
                language,
                text,
                extra,
            } => Self {
                language: Some(language),
                text: Some(text),
                ..of(BodyKind::Raw, extra)
            },
            Body::Binary { file, extra } => Self {
                file: Some(file),
                ..of(BodyKind::Binary, extra)
            },
            Body::GraphQl(GraphQl {
                query,
                variables,
                operation,
                extra,
            }) => Self {
                query: Some(query),
                variables: (!variables.is_empty()).then_some(variables),
                operation: (!operation.is_empty()).then_some(operation),
                ..of(BodyKind::GraphQl, extra)
            },
        }
    }
}

#[derive(Clone, Serialize, Deserialize)]
struct RowFields {
    name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    value: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    file: Option<String>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    content_type: String,
    #[serde(default = "enabled", skip_serializing_if = "Clone::clone")]
    enabled: bool,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    description: String,
    #[serde(flatten)]
    extra: Extra,
}

impl RowFields {
    fn keep_a_value_or_a_file(&mut self) {
        let file = self.extra.get("file").and_then(Value::as_str);
        if self.file.is_none() && file.is_some() {
            if self.value.as_deref().is_some_and(|value| !value.is_empty()) {
                self.extra.shift_remove("file");
            } else {
                self.value = None;
            }
        }
    }
}

fn enabled() -> bool {
    true
}

impl TryFrom<RowFields> for FormRow {
    type Error = BodyError;

    fn try_from(fields: RowFields) -> Result<Self, Self::Error> {
        let value = match (fields.value, fields.file) {
            (Some(text), None) => FormValue::Value(text),
            (None, Some(file)) => FormValue::Attached(file),
            (Some(_), Some(_)) | (None, None) => return Err(BodyError::ValueAndFile),
        };
        Ok(Self {
            name: fields.name,
            value,
            content_type: fields.content_type,
            enabled: fields.enabled,
            description: fields.description,
            extra: fields.extra,
        })
    }
}

impl From<FormRow> for RowFields {
    fn from(row: FormRow) -> Self {
        let (value, file) = match row.value {
            FormValue::Value(text) => (Some(text), None),
            FormValue::Attached(file) => (None, Some(file)),
        };
        Self {
            name: row.name,
            value,
            file,
            content_type: row.content_type,
            enabled: row.enabled,
            description: row.description,
            extra: row.extra,
        }
    }
}

impl From<RowFields> for HeaderEntry {
    fn from(fields: RowFields) -> Self {
        let mut extra = fields.extra;
        if let Some(file) = fields.file {
            extra.insert("file".to_owned(), file.into());
        }
        if !fields.content_type.is_empty() {
            extra.insert("content_type".to_owned(), fields.content_type.into());
        }
        Self {
            name: fields.name,
            value: fields.value.unwrap_or_default(),
            enabled: fields.enabled,
            description: fields.description,
            extra,
        }
    }
}

impl From<HeaderEntry> for RowFields {
    fn from(mut row: HeaderEntry) -> Self {
        let file = match row.extra.get("file") {
            Some(Value::String(file)) => Some(file.clone()),
            _ => None,
        };
        if file.is_some() {
            row.extra.shift_remove("file");
        }
        let has_only_a_file = file.is_some() && row.value.is_empty();
        Self {
            name: row.name,
            value: (!has_only_a_file).then_some(row.value),
            file,
            content_type: String::new(),
            enabled: row.enabled,
            description: row.description,
            extra: row.extra,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_row_of_a_form_has_a_value_or_a_file() {
        let read = |row: &str| {
            let text = format!(r#"{{"kind":"form_data","rows":[{{"name":"a"{row}}}]}}"#);
            serde_json::from_str::<Body>(&text).map(|_| ())
        };
        assert!(read(r#","value":"1""#).is_ok());
        assert!(read(r#","file":"1""#).is_ok());
        assert!(read(r#","value":"1","file":"1""#).is_err());
        assert!(read("").is_err());
    }

    #[test]
    fn a_value_typed_over_a_file_of_a_form_is_kept() {
        let text = r#"{"kind":"form_data","rows":[{"name":"a","file":"r.pdf"}]}"#;
        let form: Body = serde_json::from_str(text).unwrap();
        let mut plain = form.turned_into(BodyKind::Urlencoded);
        assert_eq!(plain.turned_into(BodyKind::FormData), form);
        let Body::Urlencoded { rows, .. } = &mut plain else {
            panic!("{plain:?}");
        };
        rows[0].value = "typed".to_owned();
        let Body::FormData { rows, .. } = plain.turned_into(BodyKind::FormData) else {
            panic!("not a form");
        };
        assert_eq!(rows[0].value, FormValue::Value("typed".to_owned()));
    }

    fn turned_into(kind: &str, body: &Body) -> Body {
        let mut fields = serde_json::to_value(body).unwrap();
        fields["kind"] = kind.into();
        serde_json::from_value(fields).unwrap()
    }

    #[test]
    fn a_look_at_another_kind_of_body_loses_nothing() {
        let rows = r#"[{"name":"a","value":"1","new":1},{"name":"b","file":"r.pdf","content_type":"application/pdf"}]"#;
        let form = format!(r#"{{"kind":"form_data","rows":{rows},"new":2}}"#);
        for (text, others) in [
            (
                r#"{"kind":"raw","language":"xml","text":"<a/>","new":{"a":1}}"#,
                vec!["none", "form_data", "urlencoded", "binary", "graphql"],
            ),
            (
                r#"{"kind":"graphql","query":"{ a }","variables":"{}","operation":"A"}"#,
                vec!["none", "form_data", "urlencoded", "raw", "binary"],
            ),
            (
                r#"{"kind":"binary","file":"r.pdf"}"#,
                vec!["none", "raw", "graphql"],
            ),
            (&form, vec!["none", "urlencoded", "raw", "binary"]),
        ] {
            let body: Body = serde_json::from_str(text).unwrap();
            let fields = serde_json::to_value(&body).unwrap();
            for other in others {
                let there = turned_into(other, &body);
                let back = turned_into(fields["kind"].as_str().unwrap(), &there);
                let back = serde_json::to_value(back).unwrap();
                for (name, value) in fields.as_object().unwrap() {
                    assert_eq!(&back[name], value, "{name} of {text} as {other}");
                }
            }
        }
    }
}
