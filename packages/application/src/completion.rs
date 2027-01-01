use std::collections::BTreeSet;
use std::ops::Range;

use pirap_domain::VarName;
use pirap_domain::graphql::{Schema, Suggestion, SuggestionKind, TypeRef};

use crate::ports::{ApiEntry, ScriptMoment, pm_commands};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Choices {
    pub replaces: Range<usize>,
    pub items: Vec<Choice>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Choice {
    pub label: String,
    pub kind: String,
    pub about: About,
    pub insert: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum About {
    Nothing,
    PmCommand(&'static ApiEntry),
    Written(String),
}

const MOST_CHOICES: usize = 100;

const LINKING_WORDS: [&str; 9] = [
    "not", "deep", "nested", "own", "ordered", "any", "all", "also", "and",
];

pub fn pm_choices(source: &str, at: usize, moment: ScriptMoment) -> Choices {
    let Some((before, after)) = source.split_at_checked(at) else {
        return Choices::default();
    };
    let code = code_of(before);
    let Some((owner, partial)) = code.as_deref().and_then(member_at_the_end) else {
        return Choices::default();
    };
    if goes_on_with_a_name(after) {
        return Choices::default();
    }
    let typed = format!("{owner}.{partial}");
    let mut found: Vec<(&ApiEntry, &str)> = pm_commands()
        .iter()
        .filter(|entry| entry.only_in.is_none_or(|only| only == moment))
        .filter(|entry| entry.name.starts_with(&typed))
        .map(|entry| (entry, &entry.name[owner.len() + 1..]))
        .filter(|(_, rest)| !rest.contains("()"))
        .collect();
    found.sort_by_key(|(_, rest)| rest.matches('.').count());
    found.truncate(MOST_CHOICES);
    if matches!(found[..], [(entry, rest)] if rest == partial && !is_called(entry)) {
        found.clear();
    }
    Choices {
        replaces: at - partial.len()..at,
        items: found.into_iter().map(command_choice).collect(),
    }
}

fn is_called(entry: &ApiEntry) -> bool {
    entry.signature.starts_with('(')
}

fn command_choice((entry, rest): (&'static ApiEntry, &str)) -> Choice {
    let brackets = match entry.signature {
        signature if signature.starts_with("()") => "()",
        signature if signature.starts_with('(') => "(",
        _ => "",
    };
    let label = if is_called(entry) {
        format!("{}()", entry.name)
    } else {
        entry.name.to_owned()
    };
    Choice {
        label,
        kind: what_it_gives(entry.signature).to_owned(),
        about: About::PmCommand(entry),
        insert: format!("{rest}{brackets}"),
    }
}

fn what_it_gives(signature: &str) -> &str {
    if !signature.starts_with('(') {
        return signature;
    }
    let mut depth = 0_usize;
    let closing = signature.char_indices().find(|&(_, letter)| {
        match letter {
            '(' => depth += 1,
            ')' => depth -= 1,
            _ => {}
        }
        depth == 0
    });
    let rest = closing.map(|(at, _)| &signature[at + 1..]);
    rest.and_then(|rest| rest.strip_prefix(" => "))
        .unwrap_or(signature)
}

enum Inside {
    Braces,
    Template,
}

fn code_of(before: &str) -> Option<String> {
    let mut code = String::with_capacity(before.len());
    let mut open: Vec<Inside> = Vec::new();
    let mut rest = before;
    while let Some(letter) = rest.chars().next() {
        let hidden = if rest.starts_with("//") {
            Some(rest.find('\n')?)
        } else if let Some(comment) = rest.strip_prefix("/*") {
            Some(comment.find("*/")? + 4)
        } else if matches!(letter, '\'' | '"') {
            Some(quoted(rest, letter)?)
        } else if letter == '`' || (letter == '}' && matches!(open.last(), Some(Inside::Template)))
        {
            if letter == '}' {
                open.pop();
            }
            let (length, opens_code) = template_text(rest)?;
            if opens_code {
                open.push(Inside::Template);
            }
            Some(length)
        } else {
            match letter {
                '{' => open.push(Inside::Braces),
                '}' => drop(open.pop()),
                _ => {}
            }
            None
        };
        let length = hidden.unwrap_or(letter.len_utf8());
        match hidden {
            Some(_) => code.extend(std::iter::repeat_n(' ', length)),
            None => code.push(letter),
        }
        rest = &rest[length..];
    }
    Some(code)
}

fn quoted(text: &str, quote: char) -> Option<usize> {
    let mut escaped = false;
    for (at, letter) in text.char_indices().skip(1) {
        if !escaped && (letter == quote || letter == '\n') {
            return Some(at + 1);
        }
        escaped = !escaped && letter == '\\';
    }
    None
}

fn template_text(text: &str) -> Option<(usize, bool)> {
    let mut escaped = false;
    for (at, letter) in text.char_indices().skip(1) {
        if !escaped && letter == '`' {
            return Some((at + 1, false));
        }
        if !escaped && text[at..].starts_with("${") {
            return Some((at + 2, true));
        }
        escaped = !escaped && letter == '\\';
    }
    None
}

fn is_of_an_identifier(letter: char) -> bool {
    letter.is_alphanumeric() || matches!(letter, '_' | '$')
}

fn goes_on_with_a_name(after: &str) -> bool {
    after.starts_with(is_of_an_identifier)
}

fn split_last_identifier(code: &str) -> (&str, &str) {
    code.split_at(code.trim_end_matches(is_of_an_identifier).len())
}

fn member_at_the_end(code: &str) -> Option<(String, &str)> {
    let (mut rest, partial) = split_last_identifier(code);
    let mut members = Vec::new();
    while let Some(owner) = rest.trim_end().strip_suffix('.') {
        let owner = owner.strip_suffix('?').unwrap_or(owner).trim_end();
        let (owner, call) = match owner.strip_suffix(')') {
            Some(arguments) => (before_the_opening_bracket(arguments)?, "()"),
            None => (owner, ""),
        };
        let (before, name) = split_last_identifier(owner);
        if name.is_empty() {
            return None;
        }
        members.push(format!("{name}{call}"));
        rest = before;
    }
    members.reverse();
    drop_linking_words(&mut members);
    (!members.is_empty()).then(|| (members.join("."), partial))
}

fn drop_linking_words(members: &mut Vec<String>) {
    let checked = match members.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        ["pm", "expect()", ..] => 2,
        ["pm", "response", "to", ..] => 3,
        _ => return,
    };
    let chain = members.split_off(checked);
    let kept = chain
        .into_iter()
        .filter(|member| !LINKING_WORDS.contains(&member.as_str()));
    members.extend(kept);
}

fn before_the_opening_bracket(arguments: &str) -> Option<&str> {
    let mut depth = 0_usize;
    let opening = arguments.char_indices().rev().find(|&(_, letter)| {
        match letter {
            ')' => depth += 1,
            '(' if depth == 0 => return true,
            '(' => depth -= 1,
            _ => {}
        }
        false
    });
    opening.map(|(at, _)| &arguments[..at])
}

pub fn name_choices(source: &str, at: usize, names: &BTreeSet<VarName>) -> Option<Choices> {
    let (before, after) = source.split_at_checked(at)?;
    let (_, inside) = before.rsplit_once("{{")?;
    if inside.contains(['{', '}', '\n']) {
        return None;
    }
    let partial = inside.trim_start();
    let closing = match after {
        after if after.starts_with("}}") => "",
        after if after.starts_with('}') => "}",
        _ => "}}",
    };
    let typed = partial.to_lowercase();
    let mut items: Vec<Choice> = names
        .iter()
        .map(VarName::as_str)
        .filter(|name| name.to_lowercase().starts_with(&typed))
        .take(MOST_CHOICES)
        .map(|name| Choice {
            label: name.to_owned(),
            kind: String::new(),
            about: About::Nothing,
            insert: format!("{name}{closing}"),
        })
        .collect();
    if goes_on_with_a_name(after) || matches!(&items[..], [only] if only.insert == partial) {
        items.clear();
    }
    Some(Choices {
        replaces: at - partial.len()..at,
        items,
    })
}

fn is_of_a_graphql_name(letter: char) -> bool {
    letter.is_ascii_alphanumeric() || letter == '_'
}

pub fn graphql_choices(query: &str, at: usize, schema: &Schema) -> Choices {
    let Some((before, after)) = query.split_at_checked(at) else {
        return Choices::default();
    };
    let start = before.trim_end_matches(is_of_a_graphql_name).len();
    let partial = &before[start..];
    if partial.is_empty() || after.starts_with(is_of_a_graphql_name) {
        return Choices::default();
    }
    let typed = partial.to_lowercase();
    let wants_a_colon = !after.trim_start().starts_with(':');
    let mut items: Vec<Choice> = schema
        .what_can_stand(query, start)
        .into_iter()
        .filter(|one| one.name.to_lowercase().starts_with(&typed))
        .take(MOST_CHOICES)
        .map(|one| schema_choice(one, wants_a_colon))
        .collect();
    if matches!(&items[..], [only] if only.insert == partial) {
        items.clear();
    }
    Choices {
        replaces: start..at,
        items,
    }
}

fn schema_choice(found: Suggestion, wants_a_colon: bool) -> Choice {
    let takes_a_value = matches!(
        found.kind,
        SuggestionKind::Argument | SuggestionKind::InputField
    );
    let colon = if takes_a_value && wants_a_colon {
        ": "
    } else {
        ""
    };
    Choice {
        insert: format!("{}{colon}", found.name),
        kind: found
            .type_ref
            .as_ref()
            .map(written_type)
            .unwrap_or_default(),
        about: match found.description.lines().next() {
            Some(first) => About::Written(first.to_owned()),
            None => About::Nothing,
        },
        label: found.name,
    }
}

fn written_type(of: &TypeRef) -> String {
    match of {
        TypeRef::Named(name) => name.clone(),
        TypeRef::List(inner) => format!("[{}]", written_type(inner)),
        TypeRef::NonNull(inner) => format!("{}!", written_type(inner)),
    }
}
