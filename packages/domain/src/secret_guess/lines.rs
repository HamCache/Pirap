use std::ops::Range;

use super::name::{Hints, NameHint};
use super::{SecretPart, SecretReason, by_name, text};

const START_OF_A_YAML_STRUCTURE: [char; 4] = ['|', '>', '{', '['];
const SCHEMES: [&str; 3] = ["bearer", "basic", "token"];

pub(super) fn find(whole: &str) -> Vec<SecretPart> {
    among(whole, text::find(whole))
}

pub(super) fn among(whole: &str, found: Vec<SecretPart>) -> Vec<SecretPart> {
    let mut found = found.into_iter().peekable();
    let mut hints = Hints::default();
    let mut parts = Vec::new();
    let mut heading = None;
    let mut start = 0;
    for line in whole.split_inclusive('\n') {
        let end = start + line.len();
        let names = names_with_values(line);
        while let Some(part) = found.next_if(|part| part.range.start < end) {
            let is_random = part.reason == SecretReason::LooksRandom;
            let at = part.range.start - start;
            if !is_random || !is_public(line, at, &names, heading.as_ref(), &mut hints) {
                parts.push(part);
            }
        }
        for named in &names {
            if hints.of(named.name) == NameHint::Secret {
                let value = &line[named.value.clone()];
                let offset = start + named.value.start;
                parts.extend(by_name(value, text::find(value)).into_iter().map(|part| {
                    let range = offset + part.range.start..offset + part.range.end;
                    SecretPart { range, ..part }
                }));
            }
        }
        if !is_an_item(line) {
            heading = names.into_iter().next().filter(|named| named.is_a_heading);
        }
        start = end;
    }
    text::without_overlaps(parts)
}

struct Named<'a> {
    name: &'a str,
    value: Range<usize>,
    is_a_heading: bool,
}

fn is_public<'a>(
    line: &'a str,
    at: usize,
    names: &[Named<'a>],
    heading: Option<&Named<'a>>,
    hints: &mut Hints<'a>,
) -> bool {
    let beside = name_at_the_end(line[..at].trim_end_matches(|character: char| {
        character.is_whitespace() || "\"'`([/#@:=".contains(character)
    }));
    let heading = heading.filter(|_| names.is_empty());
    let of_an_item = heading.map(|named| named.name.trim_end_matches('s'));
    let before = names.partition_point(|named| named.value.start <= at);
    let nearest = names[..before].last().map(|named| named.name);
    [Some(beside), nearest, of_an_item]
        .into_iter()
        .flatten()
        .any(|name| hints.of(name) == NameHint::NotRandom)
}

fn is_an_item(line: &str) -> bool {
    let line = line.trim_start();
    line.is_empty() || line.starts_with("- ") || line.starts_with('#')
}

fn names_with_values(line: &str) -> Vec<Named<'_>> {
    let mut names = Vec::new();
    let first_brace = line.find('{').unwrap_or(line.len());
    let mut from = 0;
    while let Some(at) = line[from..].find([':', '=']).map(|at| from + at) {
        from = at + 1;
        let after = &line[from..];
        if !after.is_empty() && !after.starts_with(char::is_whitespace) {
            continue;
        }
        let name = name_at_the_end(line[..at].trim_end().trim_end_matches(['"', '\'', '`']));
        if name.is_empty() {
            continue;
        }
        let value = value_after(line, from, first_brace < from);
        if let Some(value) = &value {
            from = value.end;
        }
        names.push(Named {
            name,
            is_a_heading: after.trim_start().is_empty(),
            value: value.unwrap_or(from..from),
        });
    }
    names
}

fn value_after(line: &str, from: usize, is_between_braces: bool) -> Option<Range<usize>> {
    let start = from + (line[from..].len() - line[from..].trim_start().len());
    let rest = &line[start..];
    if let Some(quote) = rest.chars().next().filter(|c| matches!(c, '"' | '\'')) {
        let length = rest[1..].find([quote, '\n'])?;
        return Some(start + 1..start + 1 + length);
    }
    let ends_a_value = |character: char| is_between_braces && matches!(character, ',' | '}');
    let word = |from: usize| {
        let word = &rest[from..];
        let end = word.find(|c: char| c.is_whitespace() || ends_a_value(c));
        from..from + end.unwrap_or(word.len())
    };
    let first = word(0);
    let has_a_scheme = SCHEMES
        .iter()
        .any(|scheme| rest[first.clone()].eq_ignore_ascii_case(scheme));
    let value = if has_a_scheme && rest[first.end..].starts_with(' ') {
        0..word(first.end + 1).end
    } else {
        first
    };
    let after = rest[value.end..].trim_start();
    let is_the_whole_value =
        after.is_empty() || after.starts_with('#') || after.starts_with(ends_a_value);
    let text = rest[value].trim_end_matches([',', ';']);
    (is_the_whole_value && !text.is_empty() && !text.starts_with(START_OF_A_YAML_STRUCTURE))
        .then(|| start..start + text.len())
}

fn name_at_the_end(text: &str) -> &str {
    let start = text
        .char_indices()
        .rev()
        .take_while(|(_, c)| c.is_alphanumeric() || matches!(c, '_' | '-' | '.'))
        .last()
        .map_or(text.len(), |(at, _)| at);
    &text[start..]
}
