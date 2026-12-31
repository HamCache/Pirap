use pirap_domain::env_file::{BrokenReason, ImportError, WarningReason};

use super::collect::{Collector, has_command, has_reference};
use super::position::Lines;

struct Value {
    text: String,
    end: usize,
    notes: Vec<WarningReason>,
}

pub(super) fn read(text: &str) -> Result<Collector, ImportError> {
    let lines = Lines::of(text);
    let mut collected = Collector::default();
    let mut at = 0;
    while at < text.len() {
        let end = end_of_line(text, at);
        let content = text[at..end].trim();
        if content.is_empty() || content.starts_with('#') {
            at = end + 1;
            continue;
        }
        let start = at + (text[at..end].len() - text[at..end].trim_start().len());
        let line = lines.line(start);
        let start = after_export(text, start, end);
        let before_comment = without_comment(&text[start..end]);
        let Some(equals) = before_comment.find('=').map(|offset| start + offset) else {
            let name = before_comment;
            if !is_a_name(name) {
                return Err(lines.broken(start, BrokenReason::NotAnAssignment));
            }
            collected.skip(name, line, WarningReason::NoValueInFile);
            at = end + 1;
            continue;
        };
        let name = text[start..equals].trim_end();
        if !is_a_name(name) {
            return Err(lines.broken(start, BrokenReason::NotAnAssignment));
        }
        let value = read_value(text, equals + 1, end, &lines)?;
        at = value.end + 1;
        collected.add(name, value.text, line, value.notes);
    }
    Ok(collected)
}

pub(crate) fn is_a_name(name: &str) -> bool {
    const MARKS: &str = "=#'\"`$\\()<>;&|{}\u{feff}";

    !name.is_empty() && !name.contains(|c: char| c.is_whitespace() || MARKS.contains(c))
}

fn notes(raw: &str) -> Vec<WarningReason> {
    [
        (has_reference(raw), WarningReason::ReferenceKeptAsText),
        (has_command(raw), WarningReason::CommandKeptAsText),
    ]
    .into_iter()
    .filter_map(|(applies, reason)| applies.then_some(reason))
    .collect()
}

fn end_of_line(text: &str, at: usize) -> usize {
    text[at..]
        .find('\n')
        .map_or(text.len(), |offset| at + offset)
}

fn after_export(text: &str, start: usize, end: usize) -> usize {
    let Some(rest) = text[start..end].strip_prefix("export") else {
        return start;
    };
    let name = rest.trim_start();
    if name.len() == rest.len() || name.is_empty() || name.starts_with('=') {
        start
    } else {
        end - name.len()
    }
}

fn without_comment(text: &str) -> &str {
    let end = text
        .char_indices()
        .zip(text.chars().skip(1))
        .find(|((_, before), next)| before.is_whitespace() && *next == '#')
        .map_or(text.len(), |((at, _), _)| at);
    text[..end].trim()
}

fn read_value(
    text: &str,
    from: usize,
    end_of_line: usize,
    lines: &Lines<'_>,
) -> Result<Value, ImportError> {
    let rest = &text[from..end_of_line];
    let start = from + (rest.len() - rest.trim_start().len());
    let had_space = start > from;
    match text[start..end_of_line].chars().next() {
        Some(quote @ ('"' | '\'' | '`')) => read_quoted(text, start, quote, lines),
        Some('#') if had_space => Ok(Value {
            text: String::new(),
            end: end_of_line,
            notes: Vec::new(),
        }),
        Some(_) | None => {
            let value = without_comment(&text[start..end_of_line]);
            Ok(Value {
                text: value.to_owned(),
                end: end_of_line,
                notes: notes(value),
            })
        }
    }
}

fn read_quoted(
    text: &str,
    opening: usize,
    quote: char,
    lines: &Lines<'_>,
) -> Result<Value, ImportError> {
    let mut value = String::new();
    let mut characters = text[opening + 1..].char_indices();
    let closing = loop {
        let Some((offset, character)) = characters.next() else {
            return Err(lines.broken(opening, BrokenReason::UnclosedQuote));
        };
        match character {
            _ if character == quote => break opening + 1 + offset,
            '\\' if quote == '"' => match characters.next().map(|(_, next)| next) {
                Some('n') => value.push('\n'),
                Some('r') => value.push('\r'),
                Some('t') => value.push('\t'),
                Some(next @ ('"' | '\\' | '`' | '$')) => value.push(next),
                Some(next) => value.extend(['\\', next]),
                None => return Err(lines.broken(opening, BrokenReason::UnclosedQuote)),
            },
            _ => value.push(character),
        }
    };
    let end = end_of_line(text, closing);
    let after = &text[closing + 1..end];
    let rest = after.trim_start();
    if !rest.is_empty() && !rest.starts_with('#') {
        return Err(if lines.line(opening) == lines.line(closing) {
            lines.broken(end - rest.len(), BrokenReason::TextAfterQuote)
        } else {
            lines.broken(opening, BrokenReason::UnclosedQuote)
        });
    }
    let raw = &text[opening + 1..closing];
    let notes = if quote == '"' {
        notes(&raw.replace("\\\\", "").replace("\\$", ""))
    } else {
        Vec::new()
    };
    Ok(Value {
        text: value,
        end,
        notes,
    })
}
