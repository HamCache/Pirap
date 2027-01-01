use std::collections::{BTreeMap, BTreeSet};

use pirap_application::ports::{FileReaders, StoreError};
use pirap_domain::{
    FormatVersion, LocalMap, LocalValue, Reach, ScriptValue, SecretMap, SecretSlot, SecretValue,
    VarName,
};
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
    values: BTreeMap<&'a VarName, &'a str>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    json: Vec<&'a VarName>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    private: Vec<&'a VarName>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    harmless: Vec<&'a VarName>,
    #[serde(rename = "from", skip_serializing_if = "BTreeMap::is_empty")]
    answers_of: BTreeMap<&'a VarName, Vec<String>>,
}

#[derive(Deserialize)]
struct ReadLocalFile {
    #[serde(default)]
    values: BTreeMap<VarName, String>,
    #[serde(default)]
    json: BTreeSet<VarName>,
    #[serde(default)]
    private: BTreeSet<VarName>,
    #[serde(default)]
    harmless: BTreeSet<VarName>,
    #[serde(default, rename = "from")]
    answers_of: BTreeMap<VarName, Vec<String>>,
}

fn reach_of_answers(origins: &[String]) -> Reach {
    let origins = origins.iter().map(|origin| origin.parse());
    match origins.collect::<Result<BTreeSet<_>, _>>() {
        Ok(origins) if !origins.is_empty() => Reach::From(origins),
        Ok(_) | Err(_) => Reach::Private,
    }
}

impl ReadLocalFile {
    fn reach_of(&self, name: &VarName) -> Reach {
        if self.private.contains(name) {
            Reach::Private
        } else if let Some(origins) = self.answers_of.get(name) {
            reach_of_answers(origins)
        } else if self.harmless.contains(name) {
            Reach::NothingPrivate
        } else {
            Reach::Unknown
        }
    }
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
    secrets_in(file, folder.read_private(file)?.as_deref())
}

pub(crate) fn secrets_in(file: &str, bytes: Option<&[u8]>) -> Result<SecretMap, StoreError> {
    let Some(bytes) = bytes else {
        return Ok(SecretMap::new());
    };
    let read: ReadSecretFile =
        yaml::read(current_text(file, bytes)?).map_err(|error| unreadable(file, error))?;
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
    put(folder, file, bytes_of_secrets(file, secrets)?)
}

fn put(folder: &WorkspaceFolder, file: &str, bytes: Option<Vec<u8>>) -> Result<(), StoreError> {
    match bytes {
        Some(bytes) => folder.replace(file, &bytes, FileReaders::OnlyTheOwner),
        None => folder.remove(file),
    }
}

pub(crate) fn bytes_of_secrets(
    file: &str,
    secrets: &SecretMap,
) -> Result<Option<Vec<u8>>, StoreError> {
    if secrets.is_empty() {
        return Ok(None);
    }
    Ok(Some(secret_text(file, secrets)?.into_bytes()))
}

pub(crate) fn secret_text(file: &str, secrets: &SecretMap) -> Result<String, StoreError> {
    yaml::write(&SecretFile {
        pirap: FormatVersion::CURRENT,
        secrets: secrets
            .iter()
            .map(|(slot, value)| (slot, value.expose()))
            .collect(),
    })
    .map_err(|error| unreadable(file, error))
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
    locals_in(file, folder.read_private(file)?.as_deref())
}

pub(crate) fn locals_in(file: &str, bytes: Option<&[u8]>) -> Result<LocalMap, StoreError> {
    let Some(bytes) = bytes else {
        return Ok(LocalMap::new());
    };
    let read: ReadLocalFile =
        yaml::read(current_text(file, bytes)?).map_err(|error| unreadable(file, error))?;
    let value = |(name, text): (&VarName, &String)| {
        let text = text.clone();
        let value = if read.json.contains(name) {
            ScriptValue::Json(text)
        } else {
            ScriptValue::Text(text)
        };
        let reach = read.reach_of(name);
        (name.clone(), LocalValue { value, reach })
    };
    Ok(read.values.iter().map(value).collect())
}

fn names_of(locals: &LocalMap, is_one: impl Fn(&LocalValue) -> bool) -> Vec<&VarName> {
    let wanted = locals.iter().filter(|(_, local)| is_one(local));
    wanted.map(|(name, _)| name).collect()
}

pub(crate) fn bytes_of_locals(
    file: &str,
    locals: &LocalMap,
) -> Result<Option<Vec<u8>>, StoreError> {
    if locals.is_empty() {
        return Ok(None);
    }
    Ok(Some(local_text(file, locals)?.into_bytes()))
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
    put(folder, file, bytes_of_locals(file, &after)?)
}

pub(crate) fn local_text(file: &str, values: &LocalMap) -> Result<String, StoreError> {
    yaml::write(&LocalFile {
        pirap: FormatVersion::CURRENT,
        values: values
            .iter()
            .map(|(name, value)| (name, value.text()))
            .collect(),
        json: names_of(values, |local| matches!(local.value, ScriptValue::Json(_))),
        private: names_of(values, |local| local.reach == Reach::Private),
        harmless: names_of(values, |local| local.reach == Reach::NothingPrivate),
        answers_of: values
            .iter()
            .filter_map(|(name, local)| match &local.reach {
                Reach::From(origins) => {
                    Some((name, origins.iter().map(ToString::to_string).collect()))
                }
                Reach::Private | Reach::NothingPrivate | Reach::Unknown => None,
            })
            .collect(),
    })
    .map_err(|error| unreadable(file, error))
}
