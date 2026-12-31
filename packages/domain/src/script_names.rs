use crate::name::VarName;
use crate::template::Placeholder;

const LISTS: [&str; 2] = ["variables", "collectionVariables"];
const CALLS: [&str; 4] = ["get", "has", "set", "unset"];

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct NamesInAScript {
    pub written: Vec<Placeholder>,
    pub has_computed_names: bool,
}

pub fn names_in_a_script(script: &str) -> NamesInAScript {
    let mut found = NamesInAScript::default();
    let mut from = 0;
    while let Some(start) = script[from..].find("pm").map(|start| from + start) {
        from = start + "pm".len();
        let is_a_word = |c: char| c.is_alphanumeric() || matches!(c, '_' | '$' | '.');
        if script[..start].ends_with(is_a_word) {
            continue;
        }
        if let Some(argument) = argument_of_a_call(script, from) {
            match literal_at(script, argument) {
                Some(name) => found.written.push(name),
                None => found.has_computed_names = true,
            }
            from = argument;
        }
    }
    found
}

fn argument_of_a_call(script: &str, from: usize) -> Option<usize> {
    let after_list = member(script, from, &LISTS)?;
    let after_call = member(script, after_list, &CALLS)?;
    let opened = skip_space(script, after_call);
    script[opened..]
        .starts_with('(')
        .then(|| skip_space(script, opened + 1))
}

fn member(script: &str, from: usize, names: &[&str]) -> Option<usize> {
    let dot = skip_space(script, from);
    let rest = script[dot..].strip_prefix('.')?;
    let start = skip_space(script, script.len() - rest.len());
    let length = script[start..]
        .find(|c: char| !(c.is_alphanumeric() || matches!(c, '_' | '$')))
        .unwrap_or(script.len() - start);
    let name = &script[start..start + length];
    names.contains(&name).then_some(start + length)
}

fn skip_space(script: &str, from: usize) -> usize {
    script.len() - script[from..].trim_start().len()
}

fn literal_at(script: &str, at: usize) -> Option<Placeholder> {
    let quote = script[at..].chars().next()?;
    if !matches!(quote, '"' | '\'' | '`') {
        return None;
    }
    let start = at + quote.len_utf8();
    let length = script[start..].find(quote)?;
    let text = &script[start..start + length];
    let is_plain = !text.contains(['\\', '\n']) && !(quote == '`' && text.contains("${"));
    let after = script[start + length + quote.len_utf8()..].trim_start();
    let is_whole = after.starts_with([',', ')']);
    let name = VarName::parse(text).ok()?;
    (is_plain && is_whole).then_some(Placeholder {
        range: start..start + length,
        name,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(script: &str) -> (Vec<String>, bool) {
        let NamesInAScript {
            written,
            has_computed_names,
        } = names_in_a_script(script);
        for one in &written {
            assert_eq!(&script[one.range.clone()], one.name.as_str());
        }
        let names = written.into_iter().map(|one| one.name.to_string());
        (names.collect(), has_computed_names)
    }

    #[test]
    fn a_name_that_is_written_out_is_found_in_every_call() {
        for script in [
            "pm.variables.get('key')",
            "const k = pm.collectionVariables\n  .get( \"key\" );",
            "if (pm.variables.has(`key`)) {}",
            "pm.collectionVariables.set('key', 1)",
            "pm.collectionVariables.unset('key')",
        ] {
            assert_eq!(found(script), (vec!["key".to_owned()], false), "{script}");
        }
        let two = "pm.variables.get('a') + pm.variables.get('b')";
        assert_eq!(found(two), (vec!["a".to_owned(), "b".to_owned()], false));
    }

    #[test]
    fn a_name_that_the_script_makes_is_told_and_not_guessed() {
        for script in [
            "pm.variables.get(name)",
            "pm.variables.get('a' + n)",
            "pm.variables.get(`a${n}`)",
            "pm.variables.get('a\\'b')",
        ] {
            assert_eq!(found(script), (vec![], true), "{script}");
        }
    }

    #[test]
    fn other_lists_and_other_words_are_left_alone() {
        for script in [
            "",
            "pm",
            "pm.",
            "pm.variables",
            "pm.variables.get",
            "pm.environment.get('key')",
            "pm.globals.get('key')",
            "spm.variables.get('key')",
            "x.pm.variables.get('key')",
            "pm.variables.toObject()",
            "pm.variablesOf.get('key')",
        ] {
            assert_eq!(found(script), (vec![], false), "{script}");
        }
    }
}
