mod words;

use pirap_domain::VarName;
use pirap_domain::env_file::{ImportError, WarningReason};

use super::collect::Collector;
use super::position::Lines;
use words::{Token, Tokens, Word};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Keyword {
    Opens,
    Closes,
    Continues,
}

fn keyword(word: &str) -> Option<Keyword> {
    match word {
        "if" | "while" | "until" | "for" | "case" | "select" | "{" => Some(Keyword::Opens),
        "fi" | "done" | "esac" | "}" => Some(Keyword::Closes),
        "then" | "elif" | "else" | "do" | "!" | "time" => Some(Keyword::Continues),
        _ => None,
    }
}

fn a_command_follows(word: &str) -> bool {
    !matches!(word, "for" | "case" | "select")
}

#[derive(Default)]
struct Statement<'a> {
    words: Vec<Word<'a>>,
    is_more_than_words: bool,
}

struct Reader<'a> {
    lines: &'a Lines<'a>,
    collected: Collector,
    open_blocks: usize,
    open_parentheses: usize,
}

pub(super) fn read(text: &str) -> Result<Collector, ImportError> {
    let lines = Lines::of(text);
    let mut reader = Reader {
        lines: &lines,
        collected: Collector::default(),
        open_blocks: 0,
        open_parentheses: 0,
    };
    let mut tokens = Tokens::of(text, &lines);
    let mut statement = Statement::default();
    let mut a_command_starts = true;
    let mut continues = false;
    loop {
        let token = tokens.next()?;
        let continued = std::mem::take(&mut continues);
        match token {
            Token::Word(word) => {
                let keyword = keyword(word.raw).filter(|_| a_command_starts || word.raw == "{");
                a_command_starts = keyword.is_some() && a_command_follows(word.raw);
                match keyword {
                    Some(Keyword::Opens) => reader.open_blocks += 1,
                    Some(Keyword::Closes) => {
                        reader.open_blocks = reader.open_blocks.saturating_sub(1);
                    }
                    Some(Keyword::Continues) => {}
                    None => statement.words.push(word),
                }
            }
            Token::Operator => {
                statement.is_more_than_words = true;
                a_command_starts = true;
                continues = true;
            }
            Token::Background => {
                statement.is_more_than_words = true;
                reader.finish(std::mem::take(&mut statement));
                a_command_starts = true;
            }
            Token::Redirect => statement.is_more_than_words = true,
            Token::OpenParenthesis => {
                statement.is_more_than_words = true;
                reader.open_parentheses += 1;
                a_command_starts = true;
            }
            Token::CloseParenthesis => {
                statement.is_more_than_words = true;
                reader.open_parentheses = reader.open_parentheses.saturating_sub(1);
                a_command_starts = true;
            }
            Token::NewLine if continued => continues = true,
            Token::NewLine | Token::Semicolon => {
                reader.finish(std::mem::take(&mut statement));
                a_command_starts = true;
            }
            Token::End => {
                reader.finish(statement);
                return Ok(reader.collected);
            }
        }
    }
}

impl Reader<'_> {
    fn finish(&mut self, statement: Statement<'_>) {
        let Some(first) = statement.words.first() else {
            return;
        };
        let line = self.lines.line(first.start);
        let is_inside_a_block = self.open_blocks > 0 || self.open_parentheses > 0;
        let assignments = if first.raw == "export" {
            &statement.words[1..]
        } else {
            &statement.words[..]
        };
        let is_only_assignments = !assignments.is_empty()
            && assignments.iter().all(|word| {
                word.assigned.is_some() || (first.raw == "export" && is_a_name(word.raw))
            });
        if !is_only_assignments || statement.is_more_than_words {
            self.collected
                .warn(line, None, WarningReason::CommandSkipped);
            return;
        }
        for word in assignments {
            let line = self.lines.line(word.start);
            match &word.assigned {
                Some(assigned) if is_inside_a_block => self.collected.skip(
                    assigned.name,
                    line,
                    WarningReason::AssignmentInsideBlockSkipped,
                ),
                Some(assigned) if word.runs_a_command => {
                    self.collected
                        .skip(assigned.name, line, WarningReason::CommandSkipped);
                }
                Some(assigned) => self.collected.add(
                    assigned.name,
                    assigned.value.as_str(),
                    line,
                    word.has_reference
                        .then_some(WarningReason::ReferenceKeptAsText),
                ),
                None if self.collected.has(word.raw) => {}
                None => self.collected.warn(
                    line,
                    VarName::parse(word.raw).ok(),
                    WarningReason::NoValueInFile,
                ),
            }
        }
    }
}

fn is_a_name(word: &str) -> bool {
    word.starts_with(|c: char| c == '_' || c.is_ascii_alphabetic())
        && word.chars().all(|c| c == '_' || c.is_ascii_alphanumeric())
}
