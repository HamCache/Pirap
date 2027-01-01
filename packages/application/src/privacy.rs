use std::sync::Arc;

use pirap_domain::{RedactedText, Redactor, VarName};

use crate::secret_finder::SecretFinder;
use crate::variables::SeenValue;

#[derive(Clone)]
pub struct Privacy {
    pub finder: Arc<SecretFinder>,
    pub known: Arc<Redactor>,
    pub knows_every_secret: bool,
}

impl Privacy {
    pub fn hide(&self, name: Option<&str>, text: &str) -> RedactedText {
        if !self.knows_every_secret && !text.is_empty() {
            return RedactedText::hidden();
        }
        self.known.redact_with(text, self.finder.parts(name, text))
    }

    pub fn finds_a_secret_in(&self, name: Option<&str>, text: &str) -> bool {
        let may_hold_one = !self.knows_every_secret && !text.is_empty();
        may_hold_one || self.finder.looks_secret(name, text) || self.known.finds_a_secret_in(text)
    }

    pub fn hide_name(&self, name: &VarName) -> VarName {
        VarName::parse(self.hide(None, name.as_str()).as_str())
            .or_else(|_| VarName::parse(RedactedText::hidden().as_str()))
            .expect("three stars are a variable name")
    }

    pub fn hide_value(&self, name: &str, value: SeenValue<'_>) -> RedactedText {
        match value {
            SeenValue::Plain(text) => self.hide(Some(name), text),
            SeenValue::Secret(_) => RedactedText::hidden(),
        }
    }
}

#[cfg(test)]
mod tests {
    use pirap_domain::SecretValue;

    use super::*;

    #[test]
    fn a_guess_that_covers_a_piece_of_a_known_secret_leaves_no_tail() {
        let known = [SecretValue::new("abc def"), SecretValue::new("zz;yy")];
        let privacy = Privacy {
            finder: Arc::default(),
            known: Arc::new(Redactor::new(&known)),
            knows_every_secret: true,
        };
        let hide = |text| privacy.hide(None, text).to_string();
        assert_eq!(hide("password=abc def end"), "password=*** end");
        assert_eq!(hide("password=xx-zz;yy end"), "password=*** end");
        assert_eq!(hide("password=other abc def"), "password=*** ***");
    }
}
