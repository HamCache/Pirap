use std::collections::{BTreeMap, BTreeSet};

use pirap_application::ports::{FileReaders, StoreError};
use pirap_domain::{FormatVersion, LocalMap, SecretMap, SecretSlot, SecretValue, VarName};
use serde::{Deserialize, Serialize};

use crate::folder::WorkspaceFolder;
use crate::format::{current_text, unreadable};
use crate::yaml;

#[derive(Serialize)]
struct SecretFile<'a> {
    pirap: FormatVersion,
    secrets: BTreeMap<&'a SecretSlot, &'a str>,
}

#[derive(Deserialize)]
struct ReadSecretFile {
    #[serde(default)]
    secrets: BTreeMap<SecretSlot, String>,
}

#[derive(Serialize)]
struct LocalFile<'a> {
    pirap: FormatVersion,
    values: &'a LocalMap,
}

#[derive(Deserialize)]
struct ReadLocalFile {
    #[serde(default)]
    values: LocalMap,
}

pub(crate) fn refuse_newer(folder: &WorkspaceFolder, file: &str) -> Result<(), StoreError> {
    let Some(bytes) = folder.read_private(file)? else {
        return Ok(());
    };
    match current_text(file, &bytes) {
        Err(error @ StoreError::NewerFormat { .. }) => Err(error),
        Ok(_) | Err(_) => Ok(()),
    }
}

pub(crate) fn load_secrets(folder: &WorkspaceFolder, file: &str) -> Result<SecretMap, StoreError> {
    let Some(bytes) = folder.read_private(file)? else {
        return Ok(SecretMap::new());
    };
    let read: ReadSecretFile =
        yaml::read(current_text(file, &bytes)?).map_err(|error| unreadable(file, error))?;
    Ok(read
        .secrets
        .into_iter()
        .map(|(slot, value)| (slot, SecretValue::new(value)))
        .collect())
}

fn write_secrets(
    folder: &WorkspaceFolder,
    file: &str,
    secrets: &SecretMap,
) -> Result<(), StoreError> {
    if secrets.is_empty() {
        return folder.remove(file);
    }
    let text = yaml::write(&SecretFile {
        pirap: FormatVersion::CURRENT,
        secrets: secrets
            .iter()
            .map(|(slot, value)| (slot, value.expose()))
            .collect(),
    })
    .map_err(|error| unreadable(file, error))?;
    folder.replace(file, text.as_bytes(), FileReaders::OnlyTheOwner)
}

pub(crate) fn add_secrets(
    folder: &WorkspaceFolder,
    file: &str,
    added: &SecretMap,
) -> Result<(), StoreError> {
    if added.is_empty() {
        return Ok(());
    }
    let before = load_secrets(folder, file)?;
    let mut after = before.clone();
    after.extend(added.clone());
    if after == before {
        return Ok(());
    }
    write_secrets(folder, file, &after)
}

pub(crate) fn remove_secrets(
    folder: &WorkspaceFolder,
    file: &str,
    removed: &BTreeSet<SecretSlot>,
) -> Result<(), StoreError> {
    if removed.is_empty() {
        return Ok(());
    }
    let mut secrets = load_secrets(folder, file)?;
    let before = secrets.len();
    secrets.retain(|slot, _| !removed.contains(slot));
    if secrets.len() == before {
        return Ok(());
    }
    write_secrets(folder, file, &secrets)
}

pub(crate) fn load_locals(folder: &WorkspaceFolder, file: &str) -> Result<LocalMap, StoreError> {
    let Some(bytes) = folder.read_private(file)? else {
        return Ok(LocalMap::new());
    };
    let read: ReadLocalFile =
        yaml::read(current_text(file, &bytes)?).map_err(|error| unreadable(file, error))?;
    Ok(read.values)
}

pub(crate) fn change_locals(
    folder: &WorkspaceFolder,
    file: &str,
    set: LocalMap,
    remove: &BTreeSet<VarName>,
) -> Result<(), StoreError> {
    let before = load_locals(folder, file)?;
    let mut after = before.clone();
    after.extend(set);
    after.retain(|name, _| !remove.contains(name));
    if after == before {
        return Ok(());
    }
    if after.is_empty() {
        return folder.remove(file);
    }
    let text = yaml::write(&LocalFile {
        pirap: FormatVersion::CURRENT,
        values: &after,
    })
    .map_err(|error| unreadable(file, error))?;
    folder.replace(file, text.as_bytes(), FileReaders::OnlyTheOwner)
}
