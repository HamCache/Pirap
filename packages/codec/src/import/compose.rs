use pirap_domain::ImportKind;
use pirap_domain::env_file::{
    BrokenReason, ImportError, ImportWarning, ImportedFile, ImportedGroup, WarningReason,
};

use super::collect::{Collector, has_reference};
use super::yaml::{Body, Entry, Node, parse};

pub(super) fn read(text: &str) -> Result<ImportedFile, ImportError> {
    let file = parse(text)?;
    let mut groups = Vec::new();
    let mut warnings = Vec::new();
    if let Some(place) = file.other_document {
        warnings.push(ImportWarning {
            line: place.line,
            name: None,
            reason: WarningReason::OtherDocumentSkipped,
        });
    }
    let Some(root) = &file.root else {
        return Err(ImportError::Broken {
            line: 1,
            column: 1,
            reason: BrokenReason::NoServices,
        });
    };
    let top = root.entries()?;
    let services = top
        .iter()
        .find(|entry| entry.name == "services")
        .ok_or_else(|| root.broken(BrokenReason::NoServices))?;
    for service in services.value.entries()? {
        if matches!(service.value.body, Body::Null) {
            continue;
        }
        let mut collected = Collector::default();
        for setting in service.value.entries()? {
            match setting.name {
                "environment" => read_environment(setting.value, &mut collected)?,
                "env_file" => {
                    collected.warn(setting.line, None, WarningReason::OtherFileNotRead);
                }
                _ => {}
            }
        }
        let (variables, notes) = collected.finish();
        warnings.extend(notes);
        if !variables.is_empty() {
            groups.push(ImportedGroup {
                title: Some(service.name.to_owned()),
                variables,
            });
        }
    }
    Ok(ImportedFile {
        kind: ImportKind::Compose,
        groups,
        warnings,
    })
}

fn read_environment(environment: &Node, collected: &mut Collector) -> Result<(), ImportError> {
    match &environment.body {
        Body::Null => Ok(()),
        Body::Text(_) => Err(environment.broken(BrokenReason::WrongType)),
        Body::Map(_) => {
            for Entry { name, line, value } in environment.entries()? {
                match &value.body {
                    Body::Text(text) => add(collected, name, text, line),
                    Body::Null => collected.skip(name, line, WarningReason::NoValueInFile),
                    Body::List(_) | Body::Map(_) => {
                        return Err(value.broken(BrokenReason::WrongType));
                    }
                }
            }
            Ok(())
        }
        Body::List(items) => {
            for item in items {
                let Body::Text(text) = &item.body else {
                    return Err(item.broken(BrokenReason::WrongType));
                };
                match text.split_once('=') {
                    Some((name, value)) => add(collected, name, value, item.at.line),
                    None => collected.skip(text, item.at.line, WarningReason::NoValueInFile),
                }
            }
            Ok(())
        }
    }
}

fn add(collected: &mut Collector, name: &str, text: &str, line: usize) {
    let has_reference = has_reference(&text.replace("$$", ""));
    collected.add(
        name,
        text.replace("$$", "$"),
        line,
        has_reference.then_some(WarningReason::ReferenceKeptAsText),
    );
}
