use std::path::Path;

use pirap_domain::env_file::{BrokenReason, ImportError, WarningReason};
use toml::Spanned;
use toml::de::{DeTable, DeValue};

use super::collect::Collector;
use super::position::Lines;

pub(super) fn read(text: &str, path: &Path) -> Result<Collector, ImportError> {
    let lines = Lines::of(text);
    let file = DeTable::parse(text).map_err(|error| {
        let at = error.span().map_or(text.len(), |span| span.start);
        lines.broken(at, BrokenReason::Syntax)
    })?;
    let mut collected = Collector::default();
    let Some(env) = file.get_ref().get("env") else {
        return Ok(collected);
    };
    let DeValue::Table(variables) = env.get_ref() else {
        return Err(lines.broken(env.span().start, BrokenReason::NotNamesAndValues));
    };
    let mut variables: Vec<_> = variables.iter().collect();
    variables.sort_by_key(|(name, _)| name.span().start);
    for (name, value) in variables {
        let entry = read_entry(value, &lines)?;
        let resolved = entry
            .is_relative
            .then(|| below_the_folder_of_cargo(path, entry.text));
        let (value, note) = match resolved {
            None => (entry.text.to_owned(), None),
            Some(Some(resolved)) => (resolved, None),
            Some(None) => (entry.text.to_owned(), Some(WarningReason::FolderUnknown)),
        };
        collected.add(name.get_ref(), value, lines.line(name.span().start), note);
    }
    Ok(collected)
}

struct Entry<'a> {
    text: &'a str,
    is_relative: bool,
}

fn read_entry<'a>(
    value: &'a Spanned<DeValue<'_>>,
    lines: &Lines<'_>,
) -> Result<Entry<'a>, ImportError> {
    let wrong_type =
        |value: &Spanned<DeValue<'_>>| lines.broken(value.span().start, BrokenReason::WrongType);
    if let Some(text) = value.get_ref().as_str() {
        return Ok(Entry {
            text,
            is_relative: false,
        });
    }
    let Some(table) = value.get_ref().as_table() else {
        return Err(wrong_type(value));
    };
    let flag = |name: &str| match table.get(name) {
        None => Ok(false),
        Some(flag) => flag.get_ref().as_bool().ok_or_else(|| wrong_type(flag)),
    };
    flag("force")?;
    let is_relative = flag("relative")?;
    let text = table.get("value").ok_or_else(|| wrong_type(value))?;
    Ok(Entry {
        text: text.get_ref().as_str().ok_or_else(|| wrong_type(text))?,
        is_relative,
    })
}

fn below_the_folder_of_cargo(path: &Path, value: &str) -> Option<String> {
    let folder = path.parent()?.parent()?;
    Some(folder.join(value).to_str()?.to_owned())
}
