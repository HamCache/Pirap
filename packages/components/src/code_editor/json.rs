use std::ops::Range;

use pirap_domain::template::{Placeholder, placeholders};

const INDENT: &str = "  ";
const DEEPEST: usize = 128;
const BLANK: [char; 4] = [' ', '\t', '\n', '\r'];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Token<'a> {
    Open(char),
    Close(char),
    Comma,
    Colon,
    Value(&'a str),
    LineComment(&'a str),
    BlockComment(&'a str),
}

struct Piece<'a> {
    token: Token<'a>,
    at: usize,
    begins_a_line: bool,
    ends_a_line: bool,
    is_glued: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct JsonBreak {
    pub line: usize,
}

fn end_of_string(text: &str, start: usize, names: &[Placeholder]) -> Option<usize> {
    let mut names = names.iter().peekable();
    let mut at = start + 1;
    loop {
        while names.next_if(|name| name.range.start < at).is_some() {}
        if let Some(name) = names.next_if(|name| name.range.start == at) {
            at = name.range.end;
            continue;
        }
        let character = text[at..].chars().next()?;
        at += character.len_utf8();
        match character {
            '"' => return Some(at),
            '\\' => at += text[at..].chars().next()?.len_utf8(),
            control if control < ' ' => return None,
            _ => {}
        }
    }
}

fn end_of_value(text: &str, start: usize, name: Option<&Placeholder>) -> usize {
    if let Some(name) = name {
        return name.range.end;
    }
    let rest = &text[start..];
    let mut ends = rest.char_indices().skip(1).filter(|(at, character)| {
        character.is_whitespace()
            || matches!(character, '{' | '}' | '[' | ']' | ',' | ':' | '"')
            || rest[*at..].starts_with("//")
            || rest[*at..].starts_with("/*")
    });
    ends.next().map_or(text.len(), |(length, _)| start + length)
}

fn read<'a>(text: &'a str, at: usize, names: &[Placeholder]) -> Result<(Token<'a>, usize), usize> {
    let rest = &text[at..];
    if names.first().is_some_and(|name| name.range.start == at) {
        let end = end_of_value(text, at, names.first());
        return Ok((Token::Value(&text[at..end]), end));
    }
    if rest.starts_with("//") {
        let end = rest.find(['\r', '\n']).map_or(text.len(), |end| at + end);
        return Ok((Token::LineComment(text[at..end].trim_end()), end));
    }
    if let Some(body) = rest.strip_prefix("/*") {
        let end = at + 2 + body.find("*/").ok_or(at)? + 2;
        return Ok((Token::BlockComment(&text[at..end]), end));
    }
    let token = match rest.as_bytes()[0] {
        b'{' => Token::Open('}'),
        b'[' => Token::Open(']'),
        b'}' => Token::Close('}'),
        b']' => Token::Close(']'),
        b',' => Token::Comma,
        b':' => Token::Colon,
        b'"' => {
            let end = end_of_string(text, at, names).ok_or(at)?;
            return Ok((Token::Value(&text[at..end]), end));
        }
        _ => {
            let end = end_of_value(text, at, None);
            return Ok((Token::Value(&text[at..end]), end));
        }
    };
    Ok((token, at + 1))
}

struct Read<'a> {
    pieces: Vec<Piece<'a>>,
    broken_at: Option<usize>,
}

fn names_within_quotes(text: &str) -> Vec<Placeholder> {
    let mut before = 0;
    let mut names = Vec::new();
    for part in text.split_inclusive('"') {
        names.extend(placeholders(part).into_iter().map(|mut name| {
            name.range = before + name.range.start..before + name.range.end;
            name
        }));
        before += part.len();
    }
    names
}

fn pieces(text: &str) -> Read<'_> {
    let names = names_within_quotes(text);
    let mut names = names.as_slice();
    let mut pieces = Vec::new();
    let mut at = 0;
    loop {
        let rest = &text[at..];
        let next = at + rest.len() - rest.trim_start_matches(BLANK).len();
        if next == text.len() {
            return Read {
                pieces,
                broken_at: None,
            };
        }
        while names.first().is_some_and(|name| name.range.end <= next) {
            names = &names[1..];
        }
        let (token, end) = match read(text, next, names) {
            Ok(read) => read,
            Err(broken_at) => {
                return Read {
                    pieces,
                    broken_at: Some(broken_at),
                };
            }
        };
        let after = &text[end..];
        let blank = &after[..after.len() - after.trim_start_matches(BLANK).len()];
        pieces.push(Piece {
            token,
            at: next,
            begins_a_line: text[at..next].contains('\n'),
            ends_a_line: blank.contains('\n'),
            is_glued: at == next,
        });
        at = end;
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Gap {
    None,
    Space,
    Line,
    LineForced,
}

struct Writer {
    newline: &'static str,
    text: String,
    closes: Vec<char>,
}

impl Writer {
    fn gap(&mut self, gap: Gap) {
        match gap {
            Gap::None => {}
            Gap::Space => self.text.push(' '),
            Gap::Line | Gap::LineForced => {
                if !self.text.is_empty() {
                    self.text.push_str(self.newline);
                }
                for _ in &self.closes {
                    self.text.push_str(INDENT);
                }
            }
        }
    }

    fn put(&mut self, gap: Gap, text: &str) {
        self.gap(gap);
        self.text.push_str(text);
    }
}

fn digits(text: &str) -> Option<&str> {
    let rest = text.trim_start_matches(|one: char| one.is_ascii_digit());
    (rest.len() < text.len()).then_some(rest)
}

fn is_a_number(text: &str) -> bool {
    let unsigned = text.strip_prefix('-').unwrap_or(text);
    let Some(mut rest) = digits(unsigned) else {
        return false;
    };
    if unsigned.starts_with('0') && unsigned.len() - rest.len() > 1 {
        return false;
    }
    if let Some(fraction) = rest.strip_prefix('.') {
        let Some(after) = digits(fraction) else {
            return false;
        };
        rest = after;
    }
    match rest.strip_prefix(['e', 'E']) {
        Some(exponent) => {
            let exponent = exponent.strip_prefix(['+', '-']).unwrap_or(exponent);
            digits(exponent) == Some("")
        }
        None => rest.is_empty(),
    }
}

fn is_literal(value: &str) -> bool {
    value.starts_with('"') || matches!(value, "true" | "false" | "null") || is_a_number(value)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Expects {
    Value,
    ValueOrClose,
    Key,
    KeyOrClose,
    Colon,
    ColonOrNext,
    CommaOrClose,
    Nothing,
}

impl Expects {
    fn a_value(self) -> bool {
        matches!(self, Self::Value | Self::ValueOrClose)
    }

    fn a_key(self) -> bool {
        matches!(self, Self::Key | Self::KeyOrClose)
    }

    fn can_close(self) -> bool {
        matches!(
            self,
            Self::ValueOrClose | Self::KeyOrClose | Self::ColonOrNext | Self::CommaOrClose
        )
    }

    fn after_a_value(closes: &[char]) -> Self {
        if closes.is_empty() {
            Self::Nothing
        } else {
            Self::CommaOrClose
        }
    }
}

fn first_misplaced(pieces: &[Piece], end: usize) -> Option<usize> {
    let mut closes = Vec::new();
    let mut expects = Expects::Value;
    let mut is_empty = true;
    let is_comment = |token| matches!(token, Token::LineComment(_) | Token::BlockComment(_));
    let mut rest = pieces
        .iter()
        .filter(|piece| !is_comment(piece.token))
        .peekable();
    while let Some(piece) = rest.next() {
        is_empty = false;
        expects = match piece.token {
            Token::Open(close) if expects.a_value() && closes.len() < DEEPEST => {
                closes.push(close);
                if close == '}' {
                    Expects::KeyOrClose
                } else {
                    Expects::ValueOrClose
                }
            }
            Token::Close(close) if expects.can_close() && closes.pop() == Some(close) => {
                Expects::after_a_value(&closes)
            }
            Token::Comma if matches!(expects, Expects::CommaOrClose | Expects::ColonOrNext) => {
                if closes.last() == Some(&'}') {
                    Expects::Key
                } else {
                    Expects::Value
                }
            }
            Token::Colon if matches!(expects, Expects::Colon | Expects::ColonOrNext) => {
                Expects::Value
            }
            Token::Value(first) => {
                let mut is_alone = true;
                let mut has_a_variable = first.starts_with("{{");
                while let Some(Piece {
                    token: Token::Value(next),
                    ..
                }) =
                    rest.next_if(|next| next.is_glued && matches!(next.token, Token::Value(_)))
                {
                    is_alone = false;
                    has_a_variable |= next.starts_with("{{");
                }
                let is_whole = has_a_variable || (is_alone && is_literal(first));
                if expects.a_value() && is_whole {
                    Expects::after_a_value(&closes)
                } else if expects.a_key() && has_a_variable {
                    Expects::ColonOrNext
                } else if expects.a_key() && is_whole && first.starts_with('"') {
                    Expects::Colon
                } else {
                    return Some(piece.at);
                }
            }
            _ => return Some(piece.at),
        };
    }
    (!is_empty && expects != Expects::Nothing).then_some(end)
}

fn written(pieces: &[Piece], newline: &'static str) -> Writer {
    let mut writer = Writer {
        newline,
        text: String::new(),
        closes: Vec::new(),
    };
    let mut gap = Gap::None;
    let mut before = None;
    for piece in pieces {
        gap = match piece.token {
            Token::Open(close) => {
                writer.put(gap, if close == '}' { "{" } else { "[" });
                writer.closes.push(close);
                Gap::Line
            }
            Token::Close(close) => {
                writer.closes.pop();
                let gap = match (before, gap) {
                    (Some(Token::Open(_)), _) => Gap::None,
                    (_, Gap::LineForced) => Gap::LineForced,
                    (_, Gap::None | Gap::Space | Gap::Line) => Gap::Line,
                };
                writer.put(gap, if close == '}' { "}" } else { "]" });
                Gap::Space
            }
            Token::Comma => {
                writer.put(only_forced(gap), ",");
                Gap::Line
            }
            Token::Colon => {
                writer.put(only_forced(gap), ":");
                Gap::Space
            }
            Token::Value(value) => {
                let is_one_value = piece.is_glued && matches!(before, Some(Token::Value(_)));
                writer.put(if is_one_value { Gap::None } else { gap }, value);
                Gap::Space
            }
            Token::LineComment(comment) => {
                writer.put(before_a_comment(piece, gap), comment);
                Gap::LineForced
            }
            Token::BlockComment(comment) => {
                writer.put(before_a_comment(piece, gap), comment);
                if gap == Gap::Line || piece.ends_a_line {
                    Gap::Line
                } else {
                    Gap::Space
                }
            }
        };
        before = Some(piece.token);
    }
    writer
}

fn only_forced(gap: Gap) -> Gap {
    if gap == Gap::LineForced {
        gap
    } else {
        Gap::None
    }
}

fn before_a_comment(piece: &Piece, gap: Gap) -> Gap {
    match gap {
        Gap::None | Gap::LineForced => gap,
        Gap::Space | Gap::Line if piece.begins_a_line => Gap::Line,
        Gap::Space | Gap::Line => Gap::Space,
    }
}

pub fn formatted_json(text: &str) -> Result<String, JsonBreak> {
    match text.strip_prefix('\u{feff}') {
        Some(rest) => formatted(rest).map(|formatted| format!("\u{feff}{formatted}")),
        None => formatted(text),
    }
}

fn formatted(text: &str) -> Result<String, JsonBreak> {
    let broken = |at: usize| JsonBreak {
        line: text[..at].matches('\n').count() + 1,
    };
    let Read { pieces, broken_at } = pieces(text);
    if let Some(at) = broken_at {
        return Err(broken(at));
    }
    if let Some(at) = first_misplaced(&pieces, text.trim_end().len()) {
        return Err(broken(at));
    }
    let newline = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let mut writer = written(&pieces, newline);
    if text.ends_with('\n') && !writer.text.is_empty() {
        writer.text.push_str(newline);
    }
    Ok(writer.text)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum JsonKind {
    Key,
    Text,
    Number,
    Word,
    Comment,
}

fn kind(token: Token, next: Option<&Piece>) -> Option<JsonKind> {
    match token {
        Token::Value(value) if value.starts_with('"') => {
            let is_key = next.is_some_and(|piece| piece.token == Token::Colon);
            Some(if is_key {
                JsonKind::Key
            } else {
                JsonKind::Text
            })
        }
        Token::Value("true" | "false" | "null") => Some(JsonKind::Word),
        Token::Value(value)
            if value.starts_with(|first: char| first == '-' || first.is_ascii_digit()) =>
        {
            Some(JsonKind::Number)
        }
        Token::LineComment(_) | Token::BlockComment(_) => Some(JsonKind::Comment),
        Token::Value(_) | Token::Open(_) | Token::Close(_) | Token::Comma | Token::Colon => None,
    }
}

fn length(token: Token) -> usize {
    match token {
        Token::Value(text) | Token::LineComment(text) | Token::BlockComment(text) => text.len(),
        Token::Open(_) | Token::Close(_) | Token::Comma | Token::Colon => 1,
    }
}

pub(super) fn kinds_around_variables(text: &str) -> Vec<(Range<usize>, JsonKind)> {
    let pieces = pieces(text).pieces;
    let has_a_bare_variable = (pieces.iter())
        .any(|piece| matches!(piece.token, Token::Value(value) if value.starts_with("{{")));
    if !has_a_bare_variable {
        return Vec::new();
    }
    let nexts = pieces.iter().skip(1).map(Some).chain([None]);
    let pairs = pieces.iter().zip(nexts);
    pairs
        .filter_map(|(piece, next)| {
            let range = piece.at..piece.at + length(piece.token);
            Some((range, kind(piece.token, next)?))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_after_a_bare_variable_are_still_keys() {
        let text = "{\"id\": {{id}}, \"n\": [-1, true, \"{{x}}\"], // end\n\"open";
        let kinds = kinds_around_variables(text);
        let read: Vec<(&str, JsonKind)> = kinds
            .into_iter()
            .map(|(range, kind)| (&text[range], kind))
            .collect();
        assert_eq!(
            read,
            [
                ("\"id\"", JsonKind::Key),
                ("\"n\"", JsonKind::Key),
                ("-1", JsonKind::Number),
                ("true", JsonKind::Word),
                ("\"{{x}}\"", JsonKind::Text),
                ("// end", JsonKind::Comment)
            ]
        );
        assert_eq!(kinds_around_variables("{\"id\": \"{{id}}\"}"), []);
    }

    fn is(text: &str, wanted: &str) {
        assert_eq!(formatted_json(text).as_deref(), Ok(wanted), "{text}");
        assert_eq!(
            formatted_json(wanted).as_deref(),
            Ok(wanted),
            "a second time changes nothing"
        );
    }

    #[test]
    fn values_get_a_line_each() {
        is(
            r#"{"a":1,"b":[true,null,{"c":"x, y: {z}"}],"d":{},"e":[ ]}"#,
            "{\n  \"a\": 1,\n  \"b\": [\n    true,\n    null,\n    {\n      \"c\": \"x, y: {z}\"\n    }\n  ],\n  \"d\": {},\n  \"e\": []\n}",
        );
        is("  12  ", "12");
        is("", "");
        is("[1]\n", "[\n  1\n]\n");
    }

    #[test]
    fn numbers_and_escapes_stay_as_they_were_typed() {
        is(
            r#"[1.10,12345678901234567890,1e5,"\u0e01\"\\"]"#,
            "[\n  1.10,\n  12345678901234567890,\n  1e5,\n  \"\\u0e01\\\"\\\\\"\n]",
        );
    }

    #[test]
    fn variables_stay_whole() {
        is(
            r#"{"id":{{order_id}},"url":"{{base}}/x","n":1{{zeros}},{{key}}:[{{a}}]}"#,
            "{\n  \"id\": {{order_id}},\n  \"url\": \"{{base}}/x\",\n  \"n\": 1{{zeros}},\n  {{key}}: [\n    {{a}}\n  ]\n}",
        );
    }

    #[test]
    fn comments_stay_where_they_belong() {
        is(
            "{ // whole\n\"a\":1, // about a\n// about b\n\"b\":/* two */2 /* end */}",
            "{ // whole\n  \"a\": 1, // about a\n  // about b\n  \"b\": /* two */ 2 /* end */\n}",
        );
        is("[1 // one\n,2]", "[\n  1 // one\n  ,\n  2\n]");
        is("[// none\n]", "[ // none\n]");
    }

    #[test]
    fn a_broken_text_is_told_by_its_line() {
        for (text, line) in [
            ("{\n\"a\": [1}\n}", 2),
            ("{\n\"a\": \"open\n}", 2),
            ("{\n\"a\": 1\n", 2),
            ("]", 1),
            ("[1,\n/* open", 2),
        ] {
            assert_eq!(formatted_json(text), Err(JsonBreak { line }), "{text}");
        }
    }
}
