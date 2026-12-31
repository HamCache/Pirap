use std::borrow::Cow;
use std::ops::Range;

use pirap_domain::{DocKind, Document};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_saphyr::granit_parser::{Event, Parser, ScalarStyle};
use serde_saphyr::{Options, SerializerOptions};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct NotReadable {
    pub(crate) line: Option<usize>,
}

pub(crate) fn text(bytes: &[u8]) -> Result<&str, NotReadable> {
    std::str::from_utf8(bytes).map_err(|error| NotReadable {
        line: Some(1 + count_lines(&bytes[..error.valid_up_to()])),
    })
}

fn count_lines(bytes: &[u8]) -> usize {
    bytes.iter().filter(|byte| **byte == b'\n').count()
}

pub(crate) fn read<T: DeserializeOwned>(text: &str) -> Result<T, NotReadable> {
    serde_saphyr::from_str_with_options(&with_typed_text_kept(text), reading())
        .map_err(|error| not_readable(&error))
}

pub(crate) fn read_document(kind: DocKind, text: &str) -> Result<Document, NotReadable> {
    serde_saphyr::with_deserializer_from_str_with_options(
        &with_typed_text_kept(text),
        reading(),
        |deserializer| Document::read_file(kind, deserializer),
    )
    .map_err(|error| not_readable(&error))
}

pub(crate) fn write<T: Serialize>(value: &T) -> Result<String, NotReadable> {
    serde_saphyr::to_string_with_options(value, writing()).map_err(|_| NotReadable { line: None })
}

fn not_readable(error: &serde_saphyr::Error) -> NotReadable {
    let line = error
        .location()
        .and_then(|location| usize::try_from(location.line()).ok())
        .filter(|line| *line > 0);
    NotReadable { line }
}

fn reading() -> Options {
    serde_saphyr::options! {
        budget: serde_saphyr::budget! {
            max_depth: 64,
            max_documents: 1,
            max_aliases: 1_000,
        },
        alias_limits: serde_saphyr::alias_limits! {
            max_total_replayed_events: 10_000,
        },
        allow_numeric_underscores: false,
        strict_booleans: true,
        null_as_string: true,
        coerce_quoted_scalars: true,
        with_snippet: false,
    }
}

fn writing() -> SerializerOptions {
    serde_saphyr::ser_options! {
        folded_wrap_chars: usize::MAX,
    }
}

fn with_typed_text_kept(text: &str) -> Cow<'_, str> {
    let ranges = numbers_that_would_change(text);
    if ranges.is_empty() {
        return Cow::Borrowed(text);
    }
    let mut kept = String::with_capacity(text.len() + 2 * ranges.len());
    let mut done = 0;
    for range in ranges {
        kept.push_str(&text[done..range.start]);
        kept.push('"');
        kept.push_str(&text[range.clone()]);
        kept.push('"');
        done = range.end;
    }
    kept.push_str(&text[done..]);
    Cow::Owned(kept)
}

fn numbers_that_would_change(text: &str) -> Vec<Range<usize>> {
    Parser::new_from_str(text)
        .map_while(Result::ok)
        .filter_map(|(event, span)| match event {
            Event::Scalar {
                value,
                style: ScalarStyle::Plain { .. },
                tag: None,
                ..
            } if is_number_that_would_change(&value) => span
                .byte_range()
                .filter(|range| text.get(range.clone()) == Some(&*value)),
            _ => None,
        })
        .collect()
}

fn is_number_that_would_change(plain: &str) -> bool {
    let digits = plain.trim_start_matches(['+', '-']);
    let is_number = digits.starts_with(|c: char| c.is_ascii_digit() || c == '.')
        && digits.contains(|c: char| c.is_ascii_digit())
        && (plain.parse::<f64>().is_ok() || is_radix_number(digits));
    is_number
        && serde_json::from_str::<serde_json::Number>(plain)
            .map_or(true, |number| number.to_string() != plain)
}

fn is_radix_number(digits: &str) -> bool {
    ["0x", "0X", "0o", "0O", "0b", "0B"]
        .iter()
        .find_map(|prefix| digits.strip_prefix(prefix))
        .is_some_and(|rest| !rest.is_empty() && rest.chars().all(|c| c.is_ascii_hexdigit()))
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use serde_json::{Value, json};

    use super::*;

    #[test]
    fn untyped_values_keep_the_text_that_was_typed() {
        let source = "a: [1.10, no, 0755, 1_0, 0XFF, yes, 12:30, 2024-01-01, 1e3, +5, 12345678901234567890123]\nb: 1.10 # note\n1.0: {c: -0.50}\nd: 42\ne: 1.5\nf: true\ng: '1.10'\nh: |\n  1.10\ni: !!float 1.10\n";
        let value: Value = read(source).unwrap();
        assert_eq!(
            value,
            json!({
                "a": ["1.10", "no", "0755", "1_0", "0XFF", "yes", "12:30", "2024-01-01", "1e3", "+5", "12345678901234567890123"],
                "b": "1.10",
                "1.0": {"c": "-0.50"},
                "d": 42,
                "e": 1.5,
                "f": true,
                "g": "1.10",
                "h": "1.10\n",
                "i": 1.1,
            })
        );
    }

    #[test]
    fn a_hostile_file_is_refused_before_it_costs_memory() {
        let mut bomb = "a0: &a0 [x, x, x, x, x, x, x, x, x, x]\n".to_owned();
        for level in 1..10 {
            let alias = format!("*a{}", level - 1);
            let row = vec![alias; 10].join(", ");
            bomb.push_str(&format!("a{level}: &a{level} [{row}]\n"));
        }
        assert!(read::<Value>(&bomb).is_err());
        assert!(read::<Value>(&"[".repeat(100_000)).is_err());
        assert!(read::<Value>(&format!("a: {}", "[".repeat(65) + &"]".repeat(65))).is_err());
        assert!(read::<Value>(&"- ".repeat(100_000)).is_err());
    }

    #[test]
    fn an_error_names_the_line_and_nothing_else() {
        for (source, line) in [
            ("a: 1\nb: \"hunter2\nc: 1\n", 2),
            ("a: 1\n<<<<<<< HEAD\na: 2\n", 2),
            ("a: 1\nb: 2\na: 3\n", 3),
            ("a: 1\n---\nb: 1\n", 2),
        ] {
            let error = read::<Value>(source).unwrap_err();
            assert_eq!(error, NotReadable { line: Some(line) }, "{source}");
        }
        assert_eq!(text(b"a\nb\n\xff"), Err(NotReadable { line: Some(3) }));
    }

    #[test]
    fn every_text_reads_back_as_it_was_written() {
        let pieces = [
            "a",
            " ",
            "\n",
            "\r",
            "\t",
            "\u{85}",
            "\u{2028}",
            "\u{feff}",
            "\0",
            "\u{1b}",
            "#",
            ":",
            "-",
            "'",
            "\"",
            "\\",
            "|",
            ">",
            "&",
            "*",
            "!",
            "%",
            "@",
            "`",
            "{",
            "}",
            "[",
            "]",
            ",",
            "?",
            "1",
            ".",
            "0",
            "~",
            "ก",
            "\u{e48}",
            "\u{1f600}",
            "\u{7f}",
            "=",
            "<",
            "\r\n",
            "e",
            "_",
            "no",
            "null",
            "0x",
        ];
        let mut state = 0x2545_f491_4f6c_dd1d_u64;
        let mut next = |below: usize| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            usize::try_from(state % u64::try_from(below).unwrap()).unwrap()
        };
        for _ in 0..5_000 {
            let text: String = (0..next(8)).map(|_| pieces[next(pieces.len())]).collect();
            let value = BTreeMap::from([(text.clone(), vec![BTreeMap::from([("v", text)])])]);
            let written = write(&value).unwrap();
            let again: BTreeMap<String, Vec<BTreeMap<String, String>>> = read(&written)
                .unwrap_or_else(|error| {
                    panic!("{error:?} {written:?} {}", with_typed_text_kept(&written))
                });
            let again = serde_json::to_value(again).unwrap();
            assert_eq!(again, serde_json::to_value(&value).unwrap(), "{written}");
        }
    }
}
