use std::fmt;

#[derive(Clone, PartialEq, Eq)]
pub enum ScriptValue {
    Text(String),
    Json(String),
}

impl ScriptValue {
    pub fn text(&self) -> &str {
        match self {
            Self::Text(text) | Self::Json(text) => text,
        }
    }

    #[must_use]
    pub fn with_text(&self, text: String) -> Self {
        match self {
            Self::Text(_) => Self::Text(text),
            Self::Json(_) => Self::Json(text),
        }
    }

    pub fn into_text(self) -> String {
        match self {
            Self::Text(text) | Self::Json(text) => text,
        }
    }
}

impl From<String> for ScriptValue {
    fn from(text: String) -> Self {
        Self::Text(text)
    }
}

impl From<&str> for ScriptValue {
    fn from(text: &str) -> Self {
        Self::Text(text.to_owned())
    }
}

impl fmt::Debug for ScriptValue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let kind = match self {
            Self::Text(_) => "Text",
            Self::Json(_) => "Json",
        };
        write!(f, "{kind}({} bytes)", self.text().len())
    }
}
