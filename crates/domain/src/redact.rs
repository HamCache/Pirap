use std::fmt;

use serde::{Deserialize, Serialize};

use crate::name::cut_to_bytes;
use crate::secret::{HIDDEN, SecretValue};

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize)]
#[serde(transparent)]
pub struct RedactedText(String);

impl RedactedText {
    pub fn hidden() -> Self {
        Self(HIDDEN.to_owned())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub fn cut_to_bytes(&self, limit: usize) -> Self {
        Self(cut_to_bytes(&self.0, limit).to_owned())
    }
}

impl fmt::Display for RedactedText {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

#[derive(Clone, PartialEq, Eq, Deserialize)]
#[serde(transparent)]
pub struct RawText(String);

impl RawText {
    pub fn new(text: impl Into<String>) -> Self {
        Self(text.into())
    }
}

impl fmt::Debug for RawText {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("RawText(not redacted yet)")
    }
}

#[derive(Clone, Default)]
pub struct Redactor {
    needles: Vec<String>,
}

impl fmt::Debug for Redactor {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Redactor({} values)", self.needles.len())
    }
}

impl Redactor {
    pub fn new<'a>(secrets: impl IntoIterator<Item = &'a SecretValue>) -> Self {
        let mut needles: Vec<String> = secrets
            .into_iter()
            .map(SecretValue::expose)
            .filter(|secret| !secret.is_empty())
            .flat_map(|secret| {
                [
                    secret.to_owned(),
                    percent_encoded(secret, true),
                    percent_encoded(secret, false),
                ]
            })
            .collect();
        needles.sort();
        needles.dedup();
        Self { needles }
    }

    pub fn redact(&self, text: &str) -> RedactedText {
        let mut spans: Vec<(usize, usize)> = self
            .needles
            .iter()
            .flat_map(|needle| occurrences(text, needle))
            .collect();
        spans.sort_unstable();
        let mut redacted = String::with_capacity(text.len());
        let mut done = 0;
        let mut spans = spans.into_iter().peekable();
        while let Some((start, mut end)) = spans.next() {
            while let Some((_, next_end)) = spans.next_if(|(next_start, _)| *next_start <= end) {
                end = end.max(next_end);
            }
            redacted.push_str(&text[done..start]);
            redacted.push_str(HIDDEN);
            done = end;
        }
        redacted.push_str(&text[done..]);
        RedactedText(redacted)
    }

    pub fn redact_raw(&self, text: RawText) -> RedactedText {
        self.redact(&text.0)
    }
}

fn occurrences(text: &str, needle: &str) -> Vec<(usize, usize)> {
    let step = needle.chars().next().map_or(1, char::len_utf8);
    let mut found = Vec::new();
    let mut from = 0;
    while let Some(offset) = text[from..].find(needle) {
        let start = from + offset;
        found.push((start, start + needle.len()));
        from = start + step;
    }
    found
}

fn percent_encoded(text: &str, uppercase: bool) -> String {
    text.bytes().fold(String::new(), |mut encoded, byte| {
        if byte.is_ascii_alphanumeric() || b"-._~".contains(&byte) {
            encoded.push(char::from(byte));
        } else if uppercase {
            encoded.push_str(&format!("%{byte:02X}"));
        } else {
            encoded.push_str(&format!("%{byte:02x}"));
        }
        encoded
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn redact(secrets: &[&str], text: &str) -> String {
        let secrets: Vec<SecretValue> = secrets.iter().map(|s| SecretValue::new(*s)).collect();
        Redactor::new(&secrets).redact(text).as_str().to_owned()
    }

    #[test]
    fn every_place_of_a_secret_is_hidden() {
        assert_eq!(redact(&["pw"], "pw a pw"), "*** a ***");
        assert_eq!(redact(&["รหัส"], "ใช้รหัสนี้"), "ใช้***นี้");
        assert_eq!(redact(&["pw"], "nothing here"), "nothing here");
        assert_eq!(redact(&[""], "text"), "text");
    }

    #[test]
    fn secrets_that_overlap_leave_no_tail() {
        assert_eq!(redact(&["abcd", "cdef"], "x abcdef y"), "x *** y");
        assert_eq!(redact(&["abc", "abcdef"], "abcdef"), "***");
        assert_eq!(redact(&["abcdef", "cd"], "abcdef"), "***");
        assert_eq!(redact(&["aba"], "ababa!"), "***!");
        assert_eq!(redact(&["ab", "cd"], "abcd"), "***");
    }

    #[test]
    fn a_secret_inside_a_url_is_hidden_too() {
        assert_eq!(
            redact(&["p@ss/1"], "db://u:p%40ss%2F1@h p%40ss%2f1"),
            "db://u:***@h ***"
        );
    }

    #[test]
    fn unread_text_does_not_print() {
        let raw = RawText::new("hunter2");
        assert!(!format!("{raw:?}").contains("hunter2"));
        let secret = SecretValue::new("hunter2");
        let redactor = Redactor::new([&secret]);
        assert!(!format!("{redactor:?}").contains("hunter2"));
        assert_eq!(redactor.redact_raw(raw), RedactedText::hidden());
    }

    #[test]
    fn long_text_is_cut_between_characters() {
        let text = Redactor::default().redact("กขค");
        assert_eq!(text.cut_to_bytes(7).as_str(), "กข");
        assert_eq!(text.cut_to_bytes(6).as_str(), "กข");
        assert_eq!(text.cut_to_bytes(9), text);
    }
}
