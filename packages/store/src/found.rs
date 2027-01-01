use std::path::Path;

use pirap_application::ports::{FoundFile, StoreError};
use pirap_domain::ImportKind;

use crate::documents::{Entry, entries};
use crate::source_file::{SourceFile, SourceRoot};

const OPENAPI: [&str; 6] = [
    "openapi.json",
    "openapi.yaml",
    "openapi.yml",
    "swagger.json",
    "swagger.yaml",
    "swagger.yml",
];
const COMPOSE: [&str; 4] = [
    "compose.yaml",
    "compose.yml",
    "docker-compose.yaml",
    "docker-compose.yml",
];
const TEMPLATES: [&str; 3] = [".env.example", ".env.sample", ".env.template"];
const CARGO: [&str; 2] = ["config.toml", "config"];

pub(crate) fn found_in(root: &Path) -> Result<Vec<FoundFile>, StoreError> {
    let mut found: Vec<FoundFile> = files(root)?
        .into_iter()
        .filter_map(|name| {
            let path = root.join(&name);
            if OPENAPI.contains(&name.as_str()) {
                return Some(FoundFile::OpenApi(path));
            }
            kind_of(&name).map(|kind| FoundFile::Variables { kind, path })
        })
        .collect();
    let cargo = root.join(".cargo");
    let names = files(&cargo)?;
    let config = CARGO.iter().find(|name| names.iter().any(|n| n == *name));
    found.extend(config.map(|name| FoundFile::Variables {
        kind: ImportKind::Cargo,
        path: cargo.join(name),
    }));
    let sources = SourceRoot::of(root).ok();
    found.retain(|found| match found {
        FoundFile::Variables { path, .. } | FoundFile::OpenApi(path) => {
            let at = sources.as_ref().and_then(|root| root.find(path).ok());
            matches!(at, Some(SourceFile::At { .. }))
        }
    });
    Ok(found)
}

fn kind_of(name: &str) -> Option<ImportKind> {
    if name == ".envrc" {
        Some(ImportKind::Envrc)
    } else if COMPOSE.contains(&name) {
        Some(ImportKind::Compose)
    } else if (name == ".env" || name.starts_with(".env.")) && !TEMPLATES.contains(&name) {
        Some(ImportKind::Dotenv)
    } else {
        None
    }
}

fn files(folder: &Path) -> Result<Vec<String>, StoreError> {
    let names = entries(folder)?
        .into_iter()
        .filter(|(name, entry)| match entry {
            Entry::File => true,
            Entry::Folder => false,
            Entry::Link => folder.join(name).is_file(),
        });
    Ok(names.map(|(name, _)| name).collect())
}
