use std::collections::BTreeSet;
use std::fmt;
use std::ops::Range;

use serde::{Deserialize, Serialize};

use crate::host_spellings::is_long_enough_to_hide;
use crate::name::cut_to_bytes;
use crate::secret::{HIDDEN, SecretValue};
use crate::url_text::forms_of_an_encoded_text;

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

    pub fn without_the_last(&self, bytes: usize) -> Self {
        self.cut_between_stars(cut_to_bytes(&self.0, self.0.len().saturating_sub(bytes)).len())
    }

    pub(crate) fn json_bytes(&self) -> usize {
        self.0.chars().map(json_bytes_of).sum()
    }

    pub(crate) fn cut_to_json_bytes(&self, limit: usize) -> Self {
        let mut bytes = 0;
        let end = self.0.char_indices().find(|(_, letter)| {
            bytes += json_bytes_of(*letter);
            bytes > limit
        });
        match end {
            Some((end, _)) => self.cut_between_stars(end),
            None => self.clone(),
        }
    }

    fn cut_between_stars(&self, end: usize) -> Self {
        let (kept, rest) = self.0.split_at(end);
        let stars_ahead = rest.bytes().take_while(|byte| *byte == b'*').count();
        let is_inside_the_stars =
            |before: &usize| kept.ends_with(&HIDDEN[..*before]) && before + stars_ahead >= 3;
        let stars = (1..HIDDEN.len()).rev().find(is_inside_the_stars);
        Self(kept[..end - stars.unwrap_or(0)].to_owned())
    }
}

fn json_bytes_of(letter: char) -> usize {
    match letter {
        '"' | '\\' | '\n' | '\r' | '\t' | '\u{8}' | '\u{c}' => 2,
        '\0'..='\u{1f}' => 6,
        other => other.len_utf8(),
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
    secrets: Needles,
    secrets_to_find_encoded: Needles,
}

impl fmt::Debug for Redactor {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Redactor({} values)", self.secrets.count)
    }
}

impl Redactor {
    const SHORTEST_FOUND_ENCODED: usize = 2;

    pub fn new<'a>(secrets: impl IntoIterator<Item = &'a SecretValue>) -> Self {
        let texts: BTreeSet<&str> = secrets
            .into_iter()
            .map(SecretValue::expose)
            .flat_map(|secret| std::iter::once(secret).chain(lines_that_are_secret_alone(secret)))
            .filter(|secret| !secret.is_empty())
            .collect();
        let in_urls = texts.iter().flat_map(|one| forms_of_an_encoded_text(one));
        let in_urls = in_urls.filter(|form| form.len() >= Self::SHORTEST_FOUND_ENCODED);
        let as_they_are = texts.iter().map(|text| text.as_bytes().to_vec());
        let secrets: BTreeSet<Vec<u8>> = as_they_are.chain(in_urls).collect();
        let needles = |shortest: usize| {
            secrets
                .iter()
                .filter(|secret| secret.len() >= shortest)
                .cloned()
                .collect()
        };
        Self {
            secrets: needles(1),
            secrets_to_find_encoded: needles(Self::SHORTEST_FOUND_ENCODED),
        }
    }

    pub fn without_short_secrets<'a>(secrets: impl IntoIterator<Item = &'a SecretValue>) -> Self {
        let secrets = secrets.into_iter();
        Self::new(secrets.filter(|secret| is_long_enough_to_hide(secret.expose())))
    }

    pub fn longest_secret(&self) -> usize {
        self.secrets.longest
    }

    pub fn redact(&self, text: &str) -> RedactedText {
        self.redact_with(text, [])
    }

    pub fn redact_with(
        &self,
        text: &str,
        other_parts: impl IntoIterator<Item = Range<usize>>,
    ) -> RedactedText {
        let mut redacted = String::with_capacity(text.len());
        let mut done = 0;
        let mut spans = self.secret_spans(text);
        spans.extend(other_parts.into_iter().map(|part| (part.start, part.end)));
        spans.sort_unstable();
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

    pub fn finds_a_secret_in(&self, text: &str) -> bool {
        !self.secret_spans(text).is_empty()
    }

    fn secret_spans(&self, text: &str) -> Vec<(usize, usize)> {
        if self.secrets.count == 0 {
            return Vec::new();
        }
        let mut spans = self.spans_in(text.as_bytes());
        for once in Reading::every_way(text.as_bytes(), None) {
            spans.extend(once.in_the_source(self.spans_in(&once.bytes)));
            for twice in Reading::every_way(&once.bytes, Some(&once)) {
                spans.extend(twice.in_the_source(self.spans_in(&twice.bytes)));
            }
        }
        spans.retain(|(start, end)| text.is_char_boundary(*start) && text.is_char_boundary(*end));
        spans
    }

    fn spans_in(&self, bytes: &[u8]) -> Vec<(usize, usize)> {
        let mut spans = self.secrets.spans_in(bytes);
        spans.extend(base64_spans(bytes, &self.secrets_to_find_encoded));
        spans.extend(hex_spans(bytes, &self.secrets_to_find_encoded));
        spans
    }
}

fn lines_that_are_secret_alone(secret: &str) -> impl Iterator<Item = &str> {
    const SHORTEST_LINE: usize = 8;

    secret
        .lines()
        .map(str::trim)
        .filter(|line| line.len() >= SHORTEST_LINE && !line.starts_with("-----"))
}

struct Unit {
    bytes: Vec<u8>,
    length: usize,
}

impl Unit {
    fn one(byte: u8, length: usize) -> Self {
        Self {
            bytes: vec![byte],
            length,
        }
    }
}

struct Reading {
    bytes: Vec<u8>,
    places: Vec<(usize, usize)>,
}

impl Reading {
    fn every_way(source: &[u8], before: Option<&Self>) -> Vec<Self> {
        let is_a_form = source.contains(&b'+');
        [
            Self::of(source, before, percent_unit),
            is_a_form
                .then(|| Self::of(source, before, form_unit))
                .flatten(),
            Self::of(source, before, json_unit),
        ]
        .into_iter()
        .flatten()
        .collect()
    }

    fn of(
        source: &[u8],
        before: Option<&Self>,
        unit: impl Fn(&[u8]) -> Option<Unit>,
    ) -> Option<Self> {
        let is_encoded = |byte: &u8| matches!(byte, b'%' | b'+' | b'\\');
        let first = source
            .iter()
            .enumerate()
            .filter(|(_, byte)| is_encoded(byte))
            .find(|(at, _)| unit(&source[*at..]).is_some())?
            .0;
        let place = |start: usize, end: usize| match before {
            Some(before) => (before.places[start].0, before.places[end - 1].1),
            None => (start, end),
        };
        let mut reading = Self {
            bytes: source[..first].to_vec(),
            places: (0..first).map(|at| place(at, at + 1)).collect(),
        };
        let mut at = first;
        while at < source.len() {
            let decoded = is_encoded(&source[at])
                .then(|| unit(&source[at..]))
                .flatten()
                .unwrap_or_else(|| Unit::one(source[at], 1));
            let end = at + decoded.length;
            for byte in decoded.bytes {
                reading.bytes.push(byte);
                reading.places.push(place(at, end));
            }
            at = end;
        }
        Some(reading)
    }

    fn in_the_source(&self, spans: Vec<(usize, usize)>) -> impl Iterator<Item = (usize, usize)> {
        spans
            .into_iter()
            .map(|(start, end)| (self.places[start].0, self.places[end - 1].1))
    }
}

fn hex_digit(byte: u8) -> Option<u8> {
    char::from(byte)
        .to_digit(16)
        .and_then(|digit| u8::try_from(digit).ok())
}

fn percent_unit(text: &[u8]) -> Option<Unit> {
    match text {
        [b'%', high, low, ..] => Some(Unit::one(hex_digit(*high)? << 4 | hex_digit(*low)?, 3)),
        _ => None,
    }
}

fn form_unit(text: &[u8]) -> Option<Unit> {
    match text {
        [b'+', ..] => Some(Unit::one(b' ', 1)),
        _ => percent_unit(text),
    }
}

fn json_unit(text: &[u8]) -> Option<Unit> {
    let [b'\\', escaped, ..] = text else {
        return None;
    };
    let byte = match escaped {
        b'"' | b'\\' | b'/' => *escaped,
        b'b' => 0x08,
        b'f' => 0x0c,
        b'n' => b'\n',
        b'r' => b'\r',
        b't' => b'\t',
        b'u' => return json_character(text),
        _ => return None,
    };
    Some(Unit::one(byte, 2))
}

fn json_character(text: &[u8]) -> Option<Unit> {
    let first = json_code(text)?;
    let second = text.get(6..).and_then(json_code);
    let (character, length) = match (char::from_u32(first), second) {
        (Some(character), _) => (character, 6),
        (None, Some(second)) => {
            let pair = [u16::try_from(first).ok()?, u16::try_from(second).ok()?];
            (char::decode_utf16(pair).next()?.ok()?, 12)
        }
        (None, None) => return None,
    };
    Some(Unit {
        bytes: character.to_string().into_bytes(),
        length,
    })
}

fn json_code(text: &[u8]) -> Option<u32> {
    let digits = text.strip_prefix(b"\\u")?.get(..4)?;
    digits.iter().try_fold(0, |code, digit| {
        Some(code << 4 | u32::from(hex_digit(*digit)?))
    })
}

#[derive(Clone, Default)]
struct Needles {
    by_first_byte: Vec<Vec<Vec<u8>>>,
    shortest: usize,
    longest: usize,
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
            found.longest = found.longest.max(needle.len());
            found.count += 1;
            found.by_first_byte.resize(256, Vec::new());
            found.by_first_byte[usize::from(first)].push(needle);
        }
        found
    }
}

impl Needles {
    fn may_be_in(&self, bytes: usize) -> bool {
        self.count > 0 && bytes >= self.shortest
    }

    fn spans_in(&self, haystack: &[u8]) -> Vec<(usize, usize)> {
        if !self.may_be_in(haystack.len()) {
            return Vec::new();
        }
        haystack
            .iter()
            .enumerate()
            .flat_map(|(start, byte)| {
                self.by_first_byte[usize::from(*byte)]
                    .iter()
                    .filter(move |needle| haystack[start..].starts_with(needle))
                    .map(move |needle| (start, start + needle.len()))
            })
            .collect()
    }
}

fn length_of_a_run(text: &[u8], digit: impl Fn(u8) -> Option<u8>) -> usize {
    text.iter().take_while(|b| digit(**b).is_some()).count()
}

fn hex_spans(text: &[u8], secrets: &Needles) -> Vec<(usize, usize)> {
    let mut spans = Vec::new();
    let mut from = 0;
    while from < text.len() {
        let length = length_of_a_run(&text[from..], hex_digit);
        if !secrets.may_be_in(length / 2) {
            from += length + 1;
            continue;
        }
        let run = &text[from..from + length];
        let digits: Vec<u8> = run.iter().filter_map(|b| hex_digit(*b)).collect();
        for offset in 0..digits.len().min(2) {
            let decoded: Vec<u8> = digits[offset..]
                .as_chunks::<2>()
                .0
                .iter()
                .map(|[high, low]| high << 4 | low)
                .collect();
            let first = from + offset;
            let found = secrets.spans_in(&decoded).into_iter();
            spans.extend(found.map(|(start, end)| (first + start * 2, first + end * 2)));
        }
        from += digits.len() + 1;
    }
    spans
}

fn base64_spans(text: &[u8], secrets: &Needles) -> Vec<(usize, usize)> {
    let mut spans = Vec::new();
    let mut from = 0;
    while from < text.len() {
        let length = length_of_a_run(&text[from..], base64_digit);
        let after = from + length;
        let padding = text[after..].iter().take_while(|b| **b == b'=').count();
        let next = after + padding.max(usize::from(length == 0));
        if !secrets.may_be_in(length * 6 / 8) {
            from = next;
            continue;
        }
        let run = &text[from..after];
        let digits: Vec<u8> = run.iter().filter_map(|b| base64_digit(*b)).collect();
        for offset in 0..digits.len().min(4) {
            let decoded = decode_base64(&digits[offset..]);
            for (start, end) in secrets.spans_in(&decoded) {
                let first = from + offset + start / 3 * 4;
                let last = from + offset + end.div_ceil(3) * 4;
                spans.push((first, last.min(after + padding)));
            }
        }
        from = next;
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::url_text::{path_value, with_params};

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
    fn a_secret_that_is_encoded_already_is_hidden_in_every_url_pirap_writes() {
        for secret in [
            "sv=2024%2D01&sig=Zm9vYmFy%3D",
            "a%2Fb/c?d#e+f",
            "a&b%2",
            "a/b%",
            "%E0%B8%81/&ก%zz",
        ] {
            let pair = |name: &str, value: &str| [(name.to_owned(), value.to_owned())];
            for encodes in [true, false] {
                let step = path_value(secret, encodes);
                for (url, hidden) in [
                    (format!("http://a.test/{step}Dx"), "http://a.test/***Dx"),
                    (
                        with_params("http://a.test", &pair("k", &format!("{secret}Dx")), encodes),
                        "http://a.test?k=***Dx",
                    ),
                    (
                        with_params("http://a.test", &pair(secret, "v"), encodes),
                        "http://a.test?***=v",
                    ),
                ] {
                    assert_eq!(redact(&[secret], &url), hidden, "{url}");
                }
            }
        }
        let read_again = "http://a.test/?k=sv=2024-01%26sig=Zm9v%20YmFy%3D";
        let secret = "sv=2024%2D01&sig=Zm9v YmFy%3D";
        assert_eq!(redact(&[secret], read_again), "http://a.test/?k=***");
        assert_eq!(redact(&["%41"], "A test of %41"), "A test of ***");
    }

    #[test]
    fn a_secret_with_escapes_of_other_bytes_is_hidden_after_the_rest_is_encoded() {
        for (secret, sent) in [
            ("ab%FFcd ef\"gh", "ab%FFcd%20ef%22gh"),
            ("%C3%28 left-half", "%C3%28%20left-half"),
            ("ab%ffcd ef%zz", "ab%ffcd%20ef%25zz"),
        ] {
            let referer = format!("http://a.test/{sent}?k=v");
            assert_eq!(redact(&[secret], &referer), "http://a.test/***?k=v");
            assert_eq!(redact(&[secret], &format!("ก {secret} ก")), "ก *** ก");
        }
        assert_eq!(redact(&["%E0%B8 x", "%B8%81"], "กข % x"), "กข % x");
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
    fn a_secret_is_hidden_however_a_url_or_a_form_encodes_it() {
        let secret = "p@s!'(*) +/é%z";
        for text in [
            "p@s!'(*) +/é%z",
            "p%40s!'(*)%20%2B%2F%C3%A9%25z",
            "p%40s%21%27%28*%29+%2B%2F%C3%A9%25z",
            "p%40s%21%27%28%2a%29%20%2b%2f%c3%a9%25z",
            "p%40s%21%27%28%2A%29%20%2b%2F%C3%a9%25z",
            "%70@s!'(*)%20+/%C3%A9%25z",
            "p%2540s!'(*)%2520%252B%252F%25C3%25A9%2525z",
        ] {
            let hidden = redact(&[secret], &format!("ก?a={text}&b=1"));
            assert_eq!(hidden, "ก?a=***&b=1", "{text}");
        }
        assert_eq!(redact(&["a+b c"], "x=a+b%20c"), "x=***");
        assert_eq!(redact(&["100%"], "100% 100%25 100%2"), "*** *** ***2");
    }

    #[test]
    fn a_secret_is_hidden_however_json_or_hex_writes_it() {
        let secret = "a/\"\u{e9}\u{1f600}b";
        for text in [
            r#"a/\"éb"#.replace('é', "é\u{1f600}"),
            r#"a\/\u0022\u00E9\ud83d\uDE00b"#.to_owned(),
            r#"\u0061/\\\"é"#.replace('é', "é\u{1f600}b"),
            "612f22C3a9F09F988062".to_owned(),
        ] {
            assert_eq!(redact(&[secret], &format!("[{text}]")), "[***]", "{text}");
        }
        assert_eq!(
            redact(&["hunter2"], r"\ud83d hunter2 \u12"),
            r"\ud83d *** \u12"
        );
        assert_eq!(redact(&["hunter2"], "q=aHVudGVyMg%3D%3D&b"), "q=***&b");
        assert_eq!(redact(&["hunter2"], "f68756e74657232f"), "f***f");
    }

    #[test]
    fn one_line_of_a_long_secret_is_hidden_too() {
        let secret =
            "-----BEGIN KEY-----\nabcdefgh1234\r\n  ijklmnop5678\nshort\n-----END KEY-----";
        assert_eq!(
            redact(&[secret], "at ijklmnop5678: abcdefgh1234 short"),
            "at ***: *** short"
        );
        assert_eq!(
            redact(&[secret], &secret.replace("\r\n", "\n")),
            "-----BEGIN KEY-----\n***\n  ***\nshort\n-----END KEY-----"
        );
        assert_eq!(redact(&[secret], secret), "***");
    }

    #[test]
    fn a_part_and_a_secret_that_overlap_are_hidden_as_one() {
        let secret = SecretValue::new("abcdef");
        let redactor = Redactor::new([&secret]);
        let redact = |part| redactor.redact_with("x abcdef y", [part]).to_string();
        assert_eq!(redact(0..4), "*** y");
        assert_eq!(redact(6..10), "x ***");
        assert_eq!(redact(0..1), "*** *** y");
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
    fn eight_times_the_text_takes_about_eight_times_as_long() {
        use std::time::{Duration, Instant};

        const SHORT: usize = 20_000;
        const TOO_QUICK_TO_COMPARE: Duration = Duration::from_millis(100);

        let secret = SecretValue::new("hunter2 %41\\n");
        let redactor = Redactor::new([&secret]);
        for piece in [
            "a", "%41", "%2541", "+", "\\", "\\\\", "\\n", "\\u0041", "%", "=", "4a", "hunter2 ",
            "h", "%25", "+%41\\n", "\\u",
        ] {
            let quickest = |length: usize| {
                let text = piece.repeat(length / piece.len());
                let time = |_| {
                    let started = Instant::now();
                    let _ = redactor.redact(&text);
                    started.elapsed()
                };
                (0..3).map(time).min().unwrap()
            };
            let grows_slowly = |_| quickest(8 * SHORT) < 30 * quickest(SHORT);
            assert!(
                quickest(8 * SHORT) < TOO_QUICK_TO_COMPARE || (0..5).any(grows_slowly),
                "{piece}"
            );
        }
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

    #[test]
    fn an_end_taken_away_leaves_no_piece_of_the_stars() {
        let secret = SecretValue::new("กขค");
        let redactor = Redactor::new([&secret]);
        assert_eq!(redactor.longest_secret(), "กขค".len());
        let text = redactor.redact("aกขคb");
        let without = |bytes| text.without_the_last(bytes).to_string();
        let expected = ["a***b", "a***", "a", "a", "a", "", ""];
        assert_eq!([0, 1, 2, 3, 4, 5, 9].map(without), expected);
        assert_eq!(redactor.redact("กข").without_the_last(1).as_str(), "ก");
    }
}
