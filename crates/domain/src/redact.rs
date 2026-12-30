use std::collections::{BTreeMap, BTreeSet};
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
    written_forms: Needles,
    secrets: Needles,
}

impl fmt::Debug for Redactor {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Redactor({} values)", self.secrets.count)
    }
}

impl Redactor {
    const SHORTEST_FOUND_IN_BASE64: usize = 2;

    pub fn new<'a>(secrets: impl IntoIterator<Item = &'a SecretValue>) -> Self {
        let secrets: BTreeSet<&str> = secrets
            .into_iter()
            .map(SecretValue::expose)
            .filter(|secret| !secret.is_empty())
            .collect();
        let written_forms = secrets
            .iter()
            .flat_map(|secret| written_forms(secret))
            .collect::<BTreeSet<_>>();
        Self {
            written_forms: written_forms.into_iter().map(String::into_bytes).collect(),
            secrets: secrets
                .into_iter()
                .filter(|secret| secret.len() >= Self::SHORTEST_FOUND_IN_BASE64)
                .map(|secret| secret.as_bytes().to_vec())
                .collect(),
        }
    }

    pub fn redact(&self, text: &str) -> RedactedText {
        let mut redacted = String::with_capacity(text.len());
        let mut done = 0;
        let mut spans = self.secret_spans(text).into_iter().peekable();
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

    pub fn finds_a_secret_in(&self, text: &str) -> bool {
        !self.secret_spans(text).is_empty()
    }

    fn secret_spans(&self, text: &str) -> Vec<(usize, usize)> {
        let mut spans = self.written_forms.spans_in(text.as_bytes());
        spans.extend(base64_spans(text.as_bytes(), &self.secrets));
        spans.sort_unstable();
        spans
    }
}

#[derive(Clone, Default)]
struct Needles {
    by_first_byte: BTreeMap<u8, Vec<Vec<u8>>>,
    shortest: usize,
    count: usize,
}

impl FromIterator<Vec<u8>> for Needles {
    fn from_iter<I: IntoIterator<Item = Vec<u8>>>(needles: I) -> Self {
        let mut found = Self::default();
        for needle in needles {
            let Some(first) = needle.first().copied() else {
                continue;
            };
            found.shortest = match found.count {
                0 => needle.len(),
                _ => found.shortest.min(needle.len()),
            };
            found.count += 1;
            found.by_first_byte.entry(first).or_default().push(needle);
        }
        found
    }
}

impl Needles {
    fn spans_in(&self, haystack: &[u8]) -> Vec<(usize, usize)> {
        if self.count == 0 || haystack.len() < self.shortest {
            return Vec::new();
        }
        let mut table = [None; 256];
        for (first, needles) in &self.by_first_byte {
            table[usize::from(*first)] = Some(needles);
        }
        haystack
            .iter()
            .enumerate()
            .filter_map(|(start, byte)| table[usize::from(*byte)].map(|needles| (start, needles)))
            .flat_map(|(start, needles)| {
                needles
                    .iter()
                    .filter(move |needle| haystack[start..].starts_with(needle))
                    .map(move |needle| (start, start + needle.len()))
            })
            .collect()
    }
}

fn written_forms(secret: &str) -> Vec<String> {
    let percent_uppercase = percent_encoded(secret, true);
    let percent_lowercase = percent_encoded(secret, false);
    let hex: String = secret.bytes().map(|byte| format!("{byte:02x}")).collect();
    let json = serde_json::Value::from(secret).to_string();
    vec![
        secret.to_owned(),
        percent_uppercase.replace("%20", "+"),
        percent_lowercase.replace("%20", "+"),
        percent_uppercase,
        percent_lowercase,
        hex.to_uppercase(),
        hex,
        json[1..json.len() - 1].to_owned(),
    ]
}

fn base64_spans(text: &[u8], secrets: &Needles) -> Vec<(usize, usize)> {
    let mut spans = Vec::new();
    let mut from = 0;
    while from < text.len() {
        let digits: Vec<u8> = text[from..]
            .iter()
            .map_while(|b| base64_digit(*b))
            .collect();
        let after = from + digits.len();
        let padding = text[after..].iter().take_while(|b| **b == b'=').count();
        for offset in 0..digits.len().min(4) {
            let decoded = decode_base64(&digits[offset..]);
            for (start, end) in secrets.spans_in(&decoded) {
                let first = from + offset + start / 3 * 4;
                let last = from + offset + end.div_ceil(3) * 4;
                spans.push((first, last.min(after + padding)));
            }
        }
        from = after + padding.max(usize::from(digits.is_empty()));
    }
    spans
}

fn base64_digit(byte: u8) -> Option<u8> {
    match byte {
        b'A'..=b'Z' => Some(byte - b'A'),
        b'a'..=b'z' => Some(byte - b'a' + 26),
        b'0'..=b'9' => Some(byte - b'0' + 52),
        b'+' | b'-' => Some(62),
        b'/' | b'_' => Some(63),
        _ => None,
    }
}

fn decode_base64(digits: &[u8]) -> Vec<u8> {
    let mut decoded = Vec::with_capacity(digits.len() / 4 * 3 + 2);
    for group in digits.chunks(4) {
        let bits = group
            .iter()
            .chain(std::iter::repeat(&0))
            .take(4)
            .fold(0_u32, |bits, digit| bits << 6 | u32::from(*digit));
        let whole_bytes = group.len() * 6 / 8;
        decoded.extend_from_slice(&bits.to_be_bytes()[1..=whole_bytes]);
    }
    decoded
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
    fn a_secret_is_hidden_in_hex_json_and_form_text() {
        assert_eq!(redact(&["pw 1"], "a=pw+1&b=pw%201"), "a=***&b=***");
        assert_eq!(redact(&["Jz~k"], "4a7a7e6b 4A7A7E6B"), "*** ***");
        assert_eq!(
            redact(&["a\"b\\c\n"], r#"{"p":"a\"b\\c\n"}"#),
            r#"{"p":"***"}"#
        );
    }

    #[test]
    fn a_secret_is_hidden_in_every_base64_text_that_holds_it() {
        for (text, hidden) in [
            ("Basic YW5uOmh1bnRlcjI=", "Basic YW5u***"),
            ("Basic Ym9iYjpodW50ZXIyOg==", "Basic Ym9i***Og=="),
            ("x aHVudGVyMg y", "x *** y"),
            ("path/YmI6aHVudGVyMjp6eg", "path/YmI6***eg"),
        ] {
            assert_eq!(redact(&["hunter2"], text), hidden, "{text}");
        }
        for prefix in ["", "a", "ab", "abc", "ab??>>~"] {
            for text in [
                "aHVudGVyMj8_Pg",
                "eGh1bnRlcjI_Pz4",
                "eHhodW50ZXIyPz8-",
                "eHhodW50ZXIyPz8+",
            ] {
                let text = format!("{prefix}{text}");
                assert!(redact(&["hunter2??>"], &text).ends_with("***"), "{text}");
            }
        }
        assert_eq!(
            redact(&["hunter2"], "Basic YW5uOmh1bnRlcjE="),
            "Basic YW5uOmh1bnRlcjE="
        );
    }

    #[test]
    fn a_long_text_with_many_secrets_is_read_once() {
        let secrets: Vec<String> = (0..200).map(|n| format!("secret-number-{n:04}")).collect();
        let borrowed: Vec<&str> = secrets.iter().map(String::as_str).collect();
        let text = format!("{}secret-number-0199", "lorem ipsum ".repeat(1_000));
        let hidden = redact(&borrowed, &text);
        assert!(hidden.ends_with("ipsum ***"));
        assert_eq!(hidden.len(), 12_003);
    }

    #[test]
    fn finding_agrees_with_hiding() {
        let secret = SecretValue::new("hunter2");
        let redactor = Redactor::new([&secret]);
        assert!(redactor.finds_a_secret_in("Basic YW5uOmh1bnRlcjI="));
        assert!(!redactor.finds_a_secret_in("hunter"));
        assert!(!Redactor::default().finds_a_secret_in("hunter2"));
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
