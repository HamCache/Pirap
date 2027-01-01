use std::collections::BTreeSet;
use std::ops::Range;

use pirap_domain::ContentHash;
use pirap_domain::secret_guess::{
    SecretPart, guess, guess_in_a_body, guess_in_file, guess_in_text,
};

#[derive(Clone, Default)]
pub struct SecretFinder {
    not_secret: BTreeSet<ContentHash>,
}

impl SecretFinder {
    pub fn new(not_secret: BTreeSet<ContentHash>) -> Self {
        Self { not_secret }
    }

    pub fn with_not_secret(&self, values: impl IntoIterator<Item = ContentHash>) -> Self {
        let mut finder = self.clone();
        finder.not_secret.extend(values);
        finder
    }

    pub fn looks_secret(&self, name: Option<&str>, text: &str) -> bool {
        !self.parts(name, text).is_empty()
    }

    pub fn was_marked_not_secret(&self, name: &str, text: &str) -> bool {
        !guess(name, text).is_empty() && !self.looks_secret(Some(name), text)
    }

    pub fn parts(&self, name: Option<&str>, text: &str) -> Vec<Range<usize>> {
        let guessed = name.map_or_else(|| guess_in_text(text), |name| guess(name, text));
        self.not_marked(guessed, text)
    }

    pub fn parts_in_a_file(&self, text: &str) -> Vec<Range<usize>> {
        self.not_marked(guess_in_file(text), text)
    }

    pub fn parts_in_a_body(&self, text: &str) -> Vec<Range<usize>> {
        self.not_marked(guess_in_a_body(text), text)
    }

    fn not_marked(&self, guessed: Vec<SecretPart>, text: &str) -> Vec<Range<usize>> {
        guessed
            .into_iter()
            .map(|part| part.range)
            .filter(|part| !self.is_not_secret(&text[part.clone()]))
            .collect()
    }

    pub fn is_not_secret(&self, part: &str) -> bool {
        !self.not_secret.is_empty() && self.not_secret.contains(&ContentHash::of(part.as_bytes()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_value_marked_as_not_secret_is_left_out_until_it_changes() {
        let finder = SecretFinder::default();
        let name = Some("authorization");
        assert_eq!(finder.parts(name, "Bearer abc-123").first(), Some(&(7..14)));
        let marked = finder.with_not_secret([ContentHash::of(b"abc-123")]);
        assert!(!marked.looks_secret(name, "Bearer abc-123"));
        assert!(marked.looks_secret(name, "Bearer abd-123"));
        let is_marked = |text| marked.was_marked_not_secret("authorization", text);
        assert_eq!(
            ["Bearer abc-123", "Bearer abd-123", "true"].map(is_marked),
            [true, false, false]
        );
    }
}
