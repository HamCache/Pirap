use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use pirap_domain::{DocPath, RedactedText, Redactor, VarName};

use crate::secret_finder::SecretFinder;
use crate::variables::SeenValue;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SecretNames(BTreeMap<VarName, BTreeSet<DocPath>>);

impl SecretNames {
    pub fn has(&self, name: &VarName) -> bool {
        self.0.contains_key(name)
    }

    pub fn documents_with(&self, name: &VarName) -> BTreeSet<DocPath> {
        self.0.get(name).cloned().unwrap_or_default()
    }

    pub fn outside(&self, document: &DocPath) -> BTreeMap<VarName, DocPath> {
        let elsewhere = self.0.iter().filter_map(|(name, documents)| {
            let other = documents.iter().find(|other| *other != document)?;
            Some((name.clone(), other.clone()))
        });
        elsewhere.collect()
    }
}

impl FromIterator<(VarName, DocPath)> for SecretNames {
    fn from_iter<I: IntoIterator<Item = (VarName, DocPath)>>(places: I) -> Self {
        let mut names = Self::default();
        for (name, document) in places {
            names.0.entry(name).or_default().insert(document);
        }
        names
    }
}

#[derive(Clone)]
pub struct Privacy {
    pub finder: Arc<SecretFinder>,
    pub known: Arc<Redactor>,
    pub secret_names: Arc<SecretNames>,
    pub knows_every_secret: bool,
}

impl Privacy {
    pub fn hide(&self, name: Option<&str>, text: &str) -> RedactedText {
        if !self.knows_every_secret && !text.is_empty() {
            return RedactedText::hidden();
        }
        self.known.redact_with(text, self.finder.parts(name, text))
    }

    pub fn hide_body(&self, text: &str) -> RedactedText {
        if !self.knows_every_secret && !text.is_empty() {
            return RedactedText::hidden();
        }
        let mut parts = self.finder.parts(None, text);
        parts.append(&mut self.finder.parts_in_a_file(text));
        self.known.redact_with(text, parts)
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

    pub fn hide_value(&self, name: &VarName, value: SeenValue<'_>) -> RedactedText {
        match value {
            SeenValue::Plain(text) if !self.secret_names.has(name) => {
                self.hide(Some(name.as_str()), text)
            }
            SeenValue::Plain(_) | SeenValue::Secret(_) => RedactedText::hidden(),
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
            secret_names: Arc::default(),
            knows_every_secret: true,
        };
        let hide = |text| privacy.hide(None, text).to_string();
        assert_eq!(hide("password=abc def end"), "password=*** end");
        assert_eq!(hide("password=xx-zz;yy end"), "password=*** end");
        assert_eq!(hide("password=other abc def"), "password=*** ***");
    }
}
