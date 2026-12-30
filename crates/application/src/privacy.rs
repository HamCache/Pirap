use std::sync::Arc;

use pirap_domain::{RedactedText, Redactor};

use crate::secret_finder::SecretFinder;
use crate::variables::SeenValue;

#[derive(Clone)]
pub struct Privacy {
    pub finder: Arc<SecretFinder>,
    pub known: Arc<Redactor>,
}

impl Privacy {
    pub fn hide(&self, name: Option<&str>, text: &str) -> RedactedText {
        let mut hidden = text.to_owned();
        for part in self.finder.parts(name, text).into_iter().rev() {
            hidden.replace_range(part, RedactedText::hidden().as_str());
        }
        self.known.redact(&hidden)
    }

    pub fn hide_value(&self, name: &str, value: SeenValue<'_>) -> RedactedText {
        match value {
            SeenValue::Plain(text) => self.hide(Some(name), text),
            SeenValue::Secret(_) => RedactedText::hidden(),
        }
    }
}
