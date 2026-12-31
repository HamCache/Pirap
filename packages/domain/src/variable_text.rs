use std::collections::{BTreeMap, BTreeSet, VecDeque};

use crate::name::{NameError, VarName};
use crate::secret::{HIDDEN, SecretMap, SecretSlot, SecretValue};
use crate::variable::{Variable, VariableValue};

const SWITCHED_OFF: char = '#';
const QUOTE: char = '"';
const BETWEEN: char = ':';

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("line {line}: {reason}")]
pub struct TextProblem {
    pub line: usize,
    pub reason: WhyUnreadable,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum WhyUnreadable {
    #[error("there is no colon after the name")]
    NoColon,
    #[error("the quotes do not hold a text of JSON")]
    BrokenQuotes,
    #[error(transparent)]
    Name(#[from] NameError),
    #[error("another line has this name")]
    RepeatedName,
    #[error("no hidden value has this name")]
    NothingIsHidden,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ReadVariables {
    pub variables: Vec<Variable>,
    pub typed_secrets: SecretMap,
}

pub fn write(variables: &[Variable]) -> String {
    variables.iter().map(line_of).collect()
}

fn line_of(variable: &Variable) -> String {
    let start = if variable.enabled { "" } else { "# " };
    let name = quoted_name(variable.name.as_str());
    let value = match &variable.value {
        VariableValue::Plain(text) => quoted_value(text),
        VariableValue::Secret => HIDDEN.to_owned(),
    };
    let space = if value.is_empty() { "" } else { " " };
    format!("{start}{name}{BETWEEN}{space}{value}\n")
}

fn quoted_name(name: &str) -> String {
    if needs_quotes(name) || name.contains(BETWEEN) {
        in_quotes(name)
    } else {
        name.to_owned()
    }
}

fn quoted_value(value: &str) -> String {
    if needs_quotes(value) || value == HIDDEN {
        in_quotes(value)
    } else {
        value.to_owned()
    }
}

fn needs_quotes(text: &str) -> bool {
    text.starts_with([SWITCHED_OFF, QUOTE])
        || text.trim() != text
        || text.contains(char::is_control)
}

fn in_quotes(text: &str) -> String {
    serde_json::Value::from(text).to_string()
}

enum WrittenValue {
    Hidden,
    Text(String),
}

struct Line {
    name: VarName,
    enabled: bool,
    value: WrittenValue,
}

pub fn read(text: &str, before: &[Variable]) -> Result<ReadVariables, TextProblem> {
    let mut lines = Vec::new();
    for (index, raw) in text.split('\n').enumerate() {
        let raw = raw.trim();
        if !raw.is_empty() {
            let number = index + 1;
            let line = read_line(raw).map_err(|reason| TextProblem {
                line: number,
                reason,
            })?;
            lines.push((number, line));
        }
    }
    let mut rows = Rows::new(before, &lines);
    for (number, line) in lines {
        rows.add(line).map_err(|reason| TextProblem {
            line: number,
            reason,
        })?;
    }
    Ok(rows.read)
}

fn read_line(raw: &str) -> Result<Line, WhyUnreadable> {
    let (enabled, rest) = match raw.strip_prefix(SWITCHED_OFF) {
        Some(rest) => (false, rest.trim_start()),
        None => (true, raw),
    };
    let (name, value) = if rest.starts_with(QUOTE) {
        let (name, rest) = take_quoted(rest)?;
        let value = rest.trim_start().strip_prefix(BETWEEN);
        (name, value.ok_or(WhyUnreadable::NoColon)?)
    } else {
        let (name, value) = rest.split_once(BETWEEN).ok_or(WhyUnreadable::NoColon)?;
        (name.trim_end().to_owned(), value)
    };
    Ok(Line {
        name: VarName::parse(&name)?,
        enabled,
        value: read_value(value.trim())?,
    })
}

fn read_value(value: &str) -> Result<WrittenValue, WhyUnreadable> {
    if value == HIDDEN {
        return Ok(WrittenValue::Hidden);
    }
    if !value.starts_with(QUOTE) {
        return Ok(WrittenValue::Text(value.to_owned()));
    }
    match take_quoted(value)? {
        (text, "") => Ok(WrittenValue::Text(text)),
        (_, _) => Err(WhyUnreadable::BrokenQuotes),
    }
}

fn take_quoted(text: &str) -> Result<(String, &str), WhyUnreadable> {
    let mut texts = serde_json::Deserializer::from_str(text).into_iter::<String>();
    match texts.next() {
        Some(Ok(quoted)) => Ok((quoted, &text[texts.byte_offset()..])),
        Some(Err(_)) | None => Err(WhyUnreadable::BrokenQuotes),
    }
}

struct Rows<'a> {
    not_read_yet: BTreeMap<&'a VarName, VecDeque<&'a Variable>>,
    names_read: BTreeSet<VarName>,
    a_secret_is_gone: bool,
    read: ReadVariables,
}

impl<'a> Rows<'a> {
    fn new(before: &'a [Variable], lines: &[(usize, Line)]) -> Self {
        let mut not_read_yet: BTreeMap<_, VecDeque<_>> = BTreeMap::new();
        for variable in before {
            let of_this_name = not_read_yet.entry(&variable.name).or_default();
            of_this_name.push_back(variable);
        }
        let named: BTreeSet<&VarName> = lines.iter().map(|(_, line)| &line.name).collect();
        let is_gone = |variable: &Variable| variable.is_secret() && !named.contains(&variable.name);
        Self {
            a_secret_is_gone: before.iter().any(is_gone),
            not_read_yet,
            names_read: BTreeSet::new(),
            read: ReadVariables {
                variables: Vec::with_capacity(lines.len()),
                typed_secrets: SecretMap::new(),
            },
        }
    }

    fn add(&mut self, line: Line) -> Result<(), WhyUnreadable> {
        let known = self.not_read_yet.get_mut(&line.name);
        let known = known.and_then(VecDeque::pop_front);
        let is_repeated = !self.names_read.insert(line.name.clone());
        let mut variable = match known {
            Some(variable) => variable.clone(),
            None if is_repeated => return Err(WhyUnreadable::RepeatedName),
            None if self.a_secret_is_gone => Variable::secret(line.name.clone()),
            None => Variable::plain(line.name.clone(), ""),
        };
        variable.enabled = line.enabled;
        match (line.value, &mut variable.value) {
            (WrittenValue::Hidden, VariableValue::Secret) if known.is_some() => {}
            (WrittenValue::Hidden, _) => return Err(WhyUnreadable::NothingIsHidden),
            (WrittenValue::Text(text), VariableValue::Plain(value)) => *value = text,
            (WrittenValue::Text(text), VariableValue::Secret) => {
                self.type_secret(&line.name, SecretValue::new(text))?;
            }
        }
        self.read.variables.push(variable);
        Ok(())
    }

    fn type_secret(&mut self, name: &VarName, value: SecretValue) -> Result<(), WhyUnreadable> {
        let slot = SecretSlot::variable(name);
        let typed = self.read.typed_secrets.entry(slot);
        if *typed.or_insert_with(|| value.clone()) == value {
            Ok(())
        } else {
            Err(WhyUnreadable::RepeatedName)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn name(text: &str) -> VarName {
        VarName::parse(text).unwrap()
    }

    fn off(variable: Variable) -> Variable {
        Variable {
            enabled: false,
            ..variable
        }
    }

    fn problem(text: &str, before: &[Variable]) -> (usize, WhyUnreadable) {
        let problem = read(text, before).unwrap_err();
        (problem.line, problem.reason)
    }

    #[test]
    fn each_variable_is_a_line_and_a_secret_is_three_stars() {
        let variables = [
            Variable::plain(name("base_url"), "http://localhost:3000/a: b"),
            off(Variable::plain(name("old"), "1")),
            Variable::secret(name("partner_key")),
            Variable::plain(name("nothing"), ""),
        ];
        assert_eq!(
            write(&variables),
            "base_url: http://localhost:3000/a: b\n# old: 1\npartner_key: ***\nnothing:\n"
        );
    }

    #[test]
    fn every_name_and_value_comes_back_as_it_was() {
        let texts = [
            "",
            "a",
            ":",
            "a: b",
            "#a",
            "# a",
            "\"a\"",
            "\"",
            " a",
            "a ",
            "a\nb",
            "a\r\nb",
            "\t",
            "***",
            "****",
            "\\n",
            "ไทย: x",
            "\u{2028}",
            "\u{85}",
            "{{other}}",
        ];
        let mut variables: Vec<Variable> = texts
            .iter()
            .enumerate()
            .map(|(index, text)| Variable::plain(name(&format!("v{index}")), *text))
            .collect();
        for odd in ["a:b", "#c", "\"d\"", "e f", "***", "x\\"] {
            variables.push(Variable::plain(name(odd), odd));
            variables.push(off(Variable::secret(name(&format!("{odd}s")))));
        }
        variables.push(off(Variable::plain(name("v1"), "again")));
        variables[0].description = "kept".to_owned();
        variables[1].source = Some("dotenv:.env".to_owned());
        let read = read(&write(&variables), &variables).unwrap();
        assert_eq!(read.variables, variables);
        assert_eq!(read.typed_secrets, SecretMap::new());
    }

    #[test]
    fn a_secret_that_is_typed_over_stays_a_secret() {
        let before = [Variable {
            description: "of the partner".to_owned(),
            ..Variable::secret(name("key"))
        }];
        for (typed, value) in [("new-one", "new-one"), ("\"***\"", "***"), ("", "")] {
            let read = read(&format!("# key: {typed}"), &before).unwrap();
            assert_eq!(read.variables, [off(before[0].clone())]);
            let slot = SecretSlot::variable(&name("key"));
            assert_eq!(read.typed_secrets[&slot].expose(), value);
            assert!(typed.is_empty() || !format!("{read:?}").contains(typed));
        }
    }

    #[test]
    fn a_new_name_is_a_secret_when_a_secret_was_taken_out() {
        let before = [
            Variable::secret(name("key")),
            Variable::plain(name("a"), "1"),
        ];
        let renamed = read("api: typed\na: 1", &before).unwrap();
        let api = Variable::secret(name("api"));
        assert_eq!(renamed.variables, [api, before[1].clone()]);
        let slot = SecretSlot::variable(&name("api"));
        assert_eq!(renamed.typed_secrets[&slot].expose(), "typed");

        let added = read("key: ***\nb: 2", &before).unwrap();
        let b = Variable::plain(name("b"), "2");
        assert_eq!(added.variables, [before[0].clone(), b]);
    }

    #[test]
    fn a_hidden_value_belongs_to_the_secret_with_its_name() {
        let before = [
            Variable::secret(name("key")),
            Variable::plain(name("a"), "1"),
        ];
        let nothing = WhyUnreadable::NothingIsHidden;
        assert_eq!(problem("a: 1\n\napi: ***", &before), (3, nothing));
        assert_eq!(problem("key: ***\nb: ***", &before), (2, nothing));
        assert_eq!(problem("a: ***", &before), (1, nothing));
    }

    #[test]
    fn a_line_that_cannot_be_read_is_named_and_its_text_is_not_told() {
        for (line, reason) in [
            ("hunter2", WhyUnreadable::NoColon),
            ("# hunter2", WhyUnreadable::NoColon),
            ("\"hunter2\" 1", WhyUnreadable::NoColon),
            ("\"hunter2: 1", WhyUnreadable::BrokenQuotes),
            ("a: \"hunter2\" 1", WhyUnreadable::BrokenQuotes),
            ("a: \"hunter2", WhyUnreadable::BrokenQuotes),
            (": hunter2", WhyUnreadable::Name(NameError::Empty)),
            ("a: 1\r", WhyUnreadable::RepeatedName),
        ] {
            let text = format!("a: 1\n{line}\n");
            let problem = read(&text, &[]).unwrap_err();
            assert_eq!((problem.line, problem.reason), (2, reason), "{line}");
            assert!(!format!("{problem} {problem:?}").contains("hunter2"));
        }
    }

    #[test]
    fn a_repeated_secret_has_one_value() {
        let before = [
            Variable::secret(name("key")),
            off(Variable::secret(name("key"))),
        ];
        assert!(read("key: ***\n# key: new", &before).is_ok());
        assert_eq!(
            problem("key: one\n# key: two", &before),
            (2, WhyUnreadable::RepeatedName)
        );
        let third = "key: ***\n# key: ***\nkey: ***";
        assert_eq!(problem(third, &before), (3, WhyUnreadable::RepeatedName));
    }
}
