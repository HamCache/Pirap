use pirap_application::ports::{FileReaders, StoreError};
use pirap_domain::{FormatVersion, WorkspaceState};
use serde::{Deserialize, Serialize};

use crate::folder::{STATE, WorkspaceFolder};
use crate::format::{current_text, unreadable};
use crate::yaml;

#[derive(Serialize)]
struct StateFile<'a> {
    pirap: FormatVersion,
    state: &'a WorkspaceState,
}

#[derive(Deserialize)]
struct ReadStateFile {
    #[serde(default)]
    state: WorkspaceState,
}

fn file() -> String {
    format!("{STATE}/state.yaml")
}

fn unreadable_copy(number: u32) -> String {
    format!("{STATE}/state.unreadable-{number}.yaml")
}

fn parsed(bytes: &[u8]) -> Result<WorkspaceState, StoreError> {
    let file = file();
    let read: ReadStateFile =
        yaml::read(current_text(&file, bytes)?).map_err(|error| unreadable(&file, error))?;
    Ok(read.state)
}

pub(crate) fn load(folder: &WorkspaceFolder) -> Result<WorkspaceState, StoreError> {
    let bytes = folder.read_private(&file())?;
    Ok(bytes
        .and_then(|bytes| parsed(&bytes).ok())
        .unwrap_or_default())
}

pub(crate) fn save(folder: &WorkspaceFolder, state: &WorkspaceState) -> Result<(), StoreError> {
    let file = file();
    if let Some(before) = folder.read_private(&file)? {
        match parsed(&before) {
            Ok(_) => {}
            Err(StoreError::Parse { .. }) => {
                folder.keep_aside(unreadable_copy, &before)?;
            }
            Err(error) => return Err(error),
        }
    }
    let text = yaml::write(&StateFile {
        pirap: FormatVersion::CURRENT,
        state,
    })
    .map_err(|error| unreadable(&file, error))?;
    folder.replace(&file, text.as_bytes(), FileReaders::OnlyTheOwner)
}
