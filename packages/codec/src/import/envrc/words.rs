use pirap_domain::env_file::{BrokenReason, ImportError};

use super::is_a_name;
use crate::import::position::Lines;

pub(super) struct Word<'a> {
    pub(super) raw: &'a str,
    pub(super) start: usize,
    pub(super) assigned: Option<Assigned<'a>>,
    pub(super) has_reference: bool,
    pub(super) runs_a_command: bool,
}

pub(super) struct Assigned<'a> {
    pub(super) name: &'a str,
    pub(super) value: String,
}

pub(super) enum Token<'a> {
    Word(Word<'a>),
    Operator,
    Background,
    Redirect,
    OpenParenthesis,
    CloseParenthesis,
    Semicolon,
    NewLine,
    End,
}

pub(super) struct Tokens<'a> {
    text: &'a str,
    lines: &'a Lines<'a>,
    at: usize,
    here_documents: Vec<HereDocument>,
    open_in_arithmetic: usize,
}

struct HereDocument {
    last_line: String,
    may_be_indented: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Inside {
    Parentheses,
    DoubleQuotes,
    Backticks,
    Braces,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Quotes {
    None,
    Double,
}

#[derive(Default)]
struct Content {
    value: String,
    has_reference: bool,
    runs_a_command: bool,
}

impl<'a> Tokens<'a> {
    pub(super) fn of(text: &'a str, lines: &'a Lines<'a>) -> Self {
        Self {
            text,
            lines,
            at: 0,
            here_documents: Vec::new(),
            open_in_arithmetic: 0,
        }
    }

    pub(super) fn next(&mut self) -> Result<Token<'a>, ImportError> {
        self.skip_blanks();
        let Some(character) = self.peek() else {
            return Ok(Token::End);
        };
        match character {
            '\n' => {
                self.at += 1;
                self.skip_here_documents();
                Ok(Token::NewLine)
            }
            ';' => {
                self.at += 1;
                Ok(Token::Semicolon)
            }
            '&' if self.rest().starts_with("&>") => {
                self.at += 1;
                self.redirect()
            }
            '&' if !self.rest().starts_with("&&") => {
                self.at += 1;
                Ok(Token::Background)
            }
            '&' | '|' => {
                self.at += self
                    .rest()
                    .find(|c| !matches!(c, '&' | '|'))
                    .unwrap_or(self.rest().len());
                Ok(Token::Operator)
            }
            '(' => {
                if self.open_in_arithmetic > 0 || self.rest().starts_with("((") {
                    self.open_in_arithmetic += 1;
                }
                self.at += 1;
                Ok(Token::OpenParenthesis)
            }
            ')' => {
                self.open_in_arithmetic = self.open_in_arithmetic.saturating_sub(1);
                self.at += 1;
                Ok(Token::CloseParenthesis)
            }
            '<' | '>' => self.redirect(),
            _ => self.word().map(Token::Word),
        }
    }

    fn rest(&self) -> &'a str {
        &self.text[self.at..]
    }

    fn peek(&self) -> Option<char> {
        self.rest().chars().next()
    }

    fn take(&mut self) -> Option<char> {
        let character = self.peek()?;
        self.at += character.len_utf8();
        Some(character)
    }

    fn skip_blanks(&mut self) {
        loop {
            match self.peek() {
                Some('\\') if self.rest().starts_with("\\\n") => self.at += 2,
                Some('#') => {
                    self.at += self.rest().find('\n').unwrap_or(self.rest().len());
                }
                Some(character) if character != '\n' && character.is_whitespace() => {
                    self.at += character.len_utf8();
                }
                Some(_) | None => return,
            }
        }
    }

    fn redirect(&mut self) -> Result<Token<'a>, ImportError> {
        let is_here_document = self.open_in_arithmetic == 0
            && self.rest().starts_with("<<")
            && !self.rest().starts_with("<<<");
        if !is_here_document {
            self.at += self
                .rest()
                .find(|c| !matches!(c, '<' | '>' | '&' | '|'))
                .unwrap_or(self.rest().len());
            return Ok(Token::Redirect);
        }
        self.at += 2;
        let may_be_indented = self.rest().starts_with('-');
        self.at += usize::from(may_be_indented);
        self.skip_blanks();
        let last_line = self.word()?.raw.replace(['\'', '"', '\\'], "");
        self.here_documents.push(HereDocument {
            last_line,
            may_be_indented,
        });
        Ok(Token::Redirect)
    }

    fn skip_here_documents(&mut self) {
        for document in std::mem::take(&mut self.here_documents) {
            while self.at < self.text.len() {
                let line = self.rest().lines().next().unwrap_or_default();
                self.at = (self.at + line.len() + 1).min(self.text.len());
                let line = if document.may_be_indented {
                    line.trim_start_matches('\t')
                } else {
                    line
                };
                if line == document.last_line {
                    break;
                }
            }
        }
    }

    fn word(&mut self) -> Result<Word<'a>, ImportError> {
        let start = self.at;
        let mut name = None;
        let mut is_before_the_first_equals = true;
        let mut content = Content::default();
        while let Some(character) = self.peek() {
            let here = self.at;
            match character {
                _ if character.is_whitespace() => break,
                ';' | '&' | '|' | '(' | ')' | '<' | '>' => break,
                '=' if is_before_the_first_equals => {
                    self.at += 1;
                    is_before_the_first_equals = false;
                    let before = &self.text[start..here];
                    if is_a_name(before) {
                        name = Some(before);
                        content.value.clear();
                    } else {
                        content.value.push('=');
                    }
                }
                '\\' => {
                    self.at += 1;
                    match self.take() {
                        Some('\n') => {}
                        Some(next) => content.value.push(next),
                        None => content.value.push('\\'),
                    }
                }
                '\'' => {
                    self.at += 1;
                    let length = self
                        .rest()
                        .find('\'')
                        .ok_or_else(|| self.lines.broken(here, BrokenReason::UnclosedQuote))?;
                    content.value.push_str(&self.rest()[..length]);
                    self.at += length + 1;
                }
                '"' => {
                    self.at += 1;
                    self.double_quoted(here, &mut content)?;
                }
                '$' if self.rest().starts_with("$'") => {
                    self.at += 2;
                    self.skip_escaped_quote(here)?;
                    content.runs_a_command = true;
                }
                '$' if self.rest().starts_with("$\"") => self.at += 1,
                '$' | '`' => {
                    self.expansion(&mut content, Quotes::None)?;
                }
                '~' if name.is_some() && content.value.is_empty() => {
                    self.at += 1;
                    content.has_reference = true;
                    content.value.push('~');
                }
                _ => {
                    self.at += character.len_utf8();
                    content.value.push(character);
                }
            }
        }
        Ok(Word {
            raw: &self.text[start..self.at],
            start,
            assigned: name.map(|name| Assigned {
                name,
                value: content.value,
            }),
            has_reference: content.has_reference,
            runs_a_command: content.runs_a_command,
        })
    }

    fn double_quoted(&mut self, opening: usize, content: &mut Content) -> Result<(), ImportError> {
        while let Some(character) = self.peek() {
            match character {
                '"' => {
                    self.at += 1;
                    return Ok(());
                }
                '\\' => {
                    self.at += 1;
                    match self.take() {
                        Some('\n') => {}
                        Some(next @ ('$' | '`' | '"' | '\\')) => content.value.push(next),
                        Some(next) => content.value.extend(['\\', next]),
                        None => break,
                    }
                }
                '$' | '`' => self.expansion(content, Quotes::Double)?,
                _ => {
                    self.at += character.len_utf8();
                    content.value.push(character);
                }
            }
        }
        Err(self.lines.broken(opening, BrokenReason::UnclosedQuote))
    }

    fn skip_escaped_quote(&mut self, opening: usize) -> Result<(), ImportError> {
        while let Some(character) = self.take() {
            match character {
                '\'' => return Ok(()),
                '\\' => {
                    self.take();
                }
                _ => {}
            }
        }
        Err(self.lines.broken(opening, BrokenReason::UnclosedQuote))
    }

    fn expansion(&mut self, content: &mut Content, quotes: Quotes) -> Result<(), ImportError> {
        let start = self.at;
        let inside = match (self.take(), self.peek()) {
            (Some('`'), _) => Some(Inside::Backticks),
            (_, Some('(')) => Some(Inside::Parentheses),
            (_, Some('{')) => Some(Inside::Braces),
            (_, Some(next)) => {
                content.has_reference |= next == '_'
                    || next.is_ascii_alphanumeric()
                    || matches!(next, '@' | '*' | '#' | '?' | '$' | '!');
                None
            }
            (_, None) => None,
        };
        if let Some(inside) = inside {
            self.at += usize::from(inside != Inside::Backticks);
            content.has_reference |= inside == Inside::Braces;
            content.runs_a_command |=
                self.skip_expansion(start, inside, quotes)? || inside != Inside::Braces;
        }
        content.value.push_str(&self.text[start..self.at]);
        Ok(())
    }

    fn skip_expansion(
        &mut self,
        opening: usize,
        first: Inside,
        quotes: Quotes,
    ) -> Result<bool, ImportError> {
        let mut open = vec![first];
        let mut double_quotes = usize::from(quotes == Quotes::Double);
        let mut runs_a_command = false;
        let mut before = ' ';
        while let Some(inside) = open.last().copied() {
            let here = self.at;
            let Some(character) = self.take() else {
                return Err(self.lines.broken(opening, BrokenReason::UnclosedCommand));
            };
            match (inside, character) {
                (_, '\\') => {
                    self.take();
                }
                (Inside::Backticks, '`') | (Inside::Parentheses, ')') | (Inside::Braces, '}') => {
                    open.pop();
                }
                (Inside::DoubleQuotes, '"') => {
                    double_quotes -= 1;
                    open.pop();
                }
                (Inside::Backticks, _) => {}
                (_, '`') => {
                    runs_a_command = true;
                    open.push(Inside::Backticks);
                }
                (_, '$') if self.peek() == Some('(') => {
                    self.at += 1;
                    runs_a_command = true;
                    open.push(Inside::Parentheses);
                }
                (_, '$') if self.peek() == Some('{') => {
                    self.at += 1;
                    open.push(Inside::Braces);
                }
                (Inside::DoubleQuotes, _) => {}
                (_, '"') => {
                    double_quotes += 1;
                    open.push(Inside::DoubleQuotes);
                }
                (Inside::Parentheses, '(') => open.push(Inside::Parentheses),
                (Inside::Parentheses, '\'') => self.skip_single_quoted(here)?,
                (Inside::Braces, '\'') if double_quotes == 0 => self.skip_single_quoted(here)?,
                (Inside::Parentheses, '#') if before.is_whitespace() => {
                    self.at += self.rest().find('\n').unwrap_or(self.rest().len());
                }
                (Inside::Parentheses | Inside::Braces, _) => {}
            }
            before = character;
        }
        Ok(runs_a_command)
    }

    fn skip_single_quoted(&mut self, opening: usize) -> Result<(), ImportError> {
        let length = self
            .rest()
            .find('\'')
            .ok_or_else(|| self.lines.broken(opening, BrokenReason::UnclosedQuote))?;
        self.at += length + 1;
        Ok(())
    }
}
