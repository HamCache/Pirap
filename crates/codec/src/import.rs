mod cargo;
mod collect;
mod compose;
mod dotenv;
mod envrc;
mod json;
mod position;
mod yaml;

use std::path::Path;

use pirap_domain::ImportKind;
use pirap_domain::env_file::{ImportError, ImportedFile, ImportedGroup, MAX_IMPORT_BYTES};

use collect::Collector;
pub(crate) use dotenv::is_a_name as is_a_dotenv_name;

const DEEPEST_NESTING: usize = 64;

pub(crate) fn kind_of(path: &Path) -> Option<ImportKind> {
    let name = path.file_name()?.to_str()?.to_lowercase();
    let folder = path.parent().and_then(Path::file_name);
    let is_yaml = name.ends_with(".yaml") || name.ends_with(".yml");
    let is_compose = ["docker-compose", "compose"].iter().any(|start| {
        name.strip_prefix(start)
            .is_some_and(|rest| rest.starts_with(['.', '-', '_']))
    });
    if is_yaml && is_compose {
        Some(ImportKind::Compose)
    } else if is_yaml {
        Some(ImportKind::Yaml)
    } else if name.ends_with(".json") {
        Some(ImportKind::Json)
    } else if name == ".envrc" {
        Some(ImportKind::Envrc)
    } else if name == ".env" || name.starts_with(".env.") || name.ends_with(".env") {
        Some(ImportKind::Dotenv)
    } else if folder.is_some_and(|folder| folder == ".cargo")
        && matches!(name.as_str(), "config" | "config.toml")
    {
        Some(ImportKind::Cargo)
    } else {
        None
    }
}

pub(crate) fn import(
    kind: &ImportKind,
    path: &Path,
    text: &str,
) -> Result<ImportedFile, ImportError> {
    if text.len() > MAX_IMPORT_BYTES {
        return Err(ImportError::TooLarge {
            limit: MAX_IMPORT_BYTES,
        });
    }
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let text = &text.replace("\r\n", "\n");
    let collected = match kind {
        ImportKind::Dotenv => dotenv::read(text)?,
        ImportKind::Envrc => envrc::read(text)?,
        ImportKind::Cargo => cargo::read(text, path)?,
        ImportKind::Json => json::read(text)?,
        ImportKind::Yaml => yaml::read_flat(text)?,
        ImportKind::Compose => return compose::read(text),
        ImportKind::Postman | ImportKind::Insomnia | ImportKind::Bruno | ImportKind::Other(_) => {
            return Err(ImportError::UnsupportedKind(kind.clone()));
        }
    };
    Ok(one_group(kind.clone(), collected))
}

fn one_group(kind: ImportKind, collected: Collector) -> ImportedFile {
    let (variables, warnings) = collected.finish();
    ImportedFile {
        kind,
        groups: vec![ImportedGroup {
            title: None,
            variables,
        }],
        warnings,
    }
}
