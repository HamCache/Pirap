use std::fmt;

use pirap_domain::env_file::{BrokenReason, ImportError, WarningReason};
use serde::de::{MapAccess, Visitor};
use serde::{Deserialize, Deserializer};
use serde_json::error::Category;
use serde_json::value::RawValue;

use super::DEEPEST_NESTING;
use super::collect::Collector;
use super::position::Lines;

pub(super) fn read(text: &str) -> Result<Collector, ImportError> {
    let lines = Lines::of(text);
    let file: NamesAndValues<'_> =
        serde_json::from_str(text).map_err(|error| broken(&error, &lines))?;
    let mut collected = Collector::default();
    for (name, value) in file.0 {
        let raw = value.get();
        let at = raw.as_ptr().addr() - text.as_ptr().addr();
        let line = lines.line(at);
        match raw.as_bytes().first() {
            Some(b'"') => {
                let value: String = serde_json::from_str(raw)
                    .map_err(|_| lines.broken(at, BrokenReason::Syntax))?;
                collected.add(&name, value, line, None);
            }
            Some(b'{' | b'[') if is_too_deep(raw) => {
                return Err(lines.broken(at, BrokenReason::TooDeep));
            }
            Some(b'{' | b'[') => collected.skip(&name, line, WarningReason::NestedValueSkipped),
            Some(b'n') => collected.add(&name, "", line, Some(WarningReason::NullReadAsEmpty)),
            Some(_) | None => collected.add(&name, raw, line, None),
        }
    }
    Ok(collected)
}

fn broken(error: &serde_json::Error, lines: &Lines<'_>) -> ImportError {
    let reason = match error.classify() {
        Category::Data => BrokenReason::NotNamesAndValues,
        Category::Eof => BrokenReason::UnexpectedEnd,
        Category::Syntax | Category::Io => BrokenReason::Syntax,
    };
    let at = lines.start_of(error.line()) + error.column().saturating_sub(1);
    lines.broken(at, reason)
}

fn is_too_deep(raw: &str) -> bool {
    let mut depth = 0_usize;
    let mut is_in_text = false;
    let mut bytes = raw.bytes();
    while let Some(byte) = bytes.next() {
        match byte {
            b'\\' if is_in_text => {
                bytes.next();
            }
            b'"' => is_in_text = !is_in_text,
            b'{' | b'[' if !is_in_text => {
                depth += 1;
                if depth > DEEPEST_NESTING {
                    return true;
                }
            }
            b'}' | b']' if !is_in_text => depth -= 1,
            _ => {}
        }
    }
    false
}

struct NamesAndValues<'a>(Vec<(String, &'a RawValue)>);

impl<'de: 'a, 'a> Deserialize<'de> for NamesAndValues<'a> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_map(InOrder)
    }
}

struct InOrder;

impl<'de> Visitor<'de> for InOrder {
    type Value = NamesAndValues<'de>;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("names and values")
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
        let mut entries = Vec::new();
        while let Some(entry) = map.next_entry()? {
            entries.push(entry);
        }
        Ok(NamesAndValues(entries))
    }
}
