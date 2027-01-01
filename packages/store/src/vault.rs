use std::collections::BTreeMap;

use pirap_application::ports::{FileReaders, StoreError, VaultValues};
use pirap_domain::{FormatVersion, SecretValue};
use serde::{Deserialize, Serialize};

use crate::folder::WorkspaceFolder;
use crate::format::{current_text, unreadable};
use crate::yaml;

const FILE: &str = "vault.secret";

#[derive(Serialize, Deserialize)]
struct VaultFile {
    pirap: FormatVersion,
    #[serde(default)]
    values: BTreeMap<String, String>,
}

fn parsed(bytes: &[u8]) -> Result<VaultValues, StoreError> {
    let read: VaultFile =
        yaml::read(current_text(FILE, bytes)?).map_err(|error| unreadable(FILE, error))?;
    let values = read.values.into_iter();
    Ok(values
        .map(|(name, value)| (name, SecretValue::new(value)))
        .collect())
}

fn written(values: &VaultValues) -> Result<String, StoreError> {
    let values = values.iter();
    yaml::write(&VaultFile {
        pirap: FormatVersion::CURRENT,
        values: values
            .map(|(name, value)| (name.clone(), value.expose().to_owned()))
            .collect(),
    })
    .map_err(|error| unreadable(FILE, error))
}

pub(crate) fn load(folder: &WorkspaceFolder) -> Result<VaultValues, StoreError> {
    let bytes = folder.read_private(FILE)?;
    bytes.map_or_else(|| Ok(VaultValues::new()), |bytes| parsed(&bytes))
}

fn unreadable_copy(number: u32) -> String {
    format!("vault.unreadable-{number}.secret")
}

pub(crate) fn change(
    folder: &WorkspaceFolder,
    change: &dyn Fn(&mut VaultValues),
) -> Result<VaultValues, StoreError> {
    let bytes = folder.read_private(FILE)?;
    let read = bytes.as_deref().map_or(Ok(VaultValues::new()), parsed);
    let (before, broken) = match read {
        Ok(values) => (values, None),
        Err(StoreError::Parse { .. }) => (VaultValues::new(), bytes),
        Err(error) => return Err(error),
    };
    let mut values = before.clone();
    change(&mut values);
    if values == before {
        return Ok(values);
    }
    if let Some(bytes) = broken {
        folder.keep_aside(unreadable_copy, &bytes)?;
    }
    if values.is_empty() {
        folder.remove(FILE)?;
        return Ok(values);
    }
    let text = written(&values)?;
    folder.replace(FILE, text.as_bytes(), FileReaders::OnlyTheOwner)?;
    Ok(values)
}
