use pirap_application::ports::{FileReaders, StoreError};
use pirap_domain::{FormatVersion, LabelsOfBranches};
use serde::{Deserialize, Serialize};

use crate::folder::{STATE, WorkspaceFolder};
use crate::format::{current_text, unreadable};
use crate::yaml;

#[derive(Serialize)]
struct LabelsFile<'a> {
    pirap: FormatVersion,
    labels: &'a LabelsOfBranches,
}

#[derive(Deserialize)]
struct ReadLabelsFile {
    #[serde(default)]
    labels: LabelsOfBranches,
}

fn file() -> String {
    format!("{STATE}/labels.yaml")
}

fn unreadable_copy() -> String {
    format!("{STATE}/labels.unreadable.yaml")
}

fn parsed(bytes: &[u8]) -> Result<LabelsOfBranches, StoreError> {
    let file = file();
    let read: ReadLabelsFile =
        yaml::read(current_text(&file, bytes)?).map_err(|error| unreadable(&file, error))?;
    Ok(read.labels)
}

pub(crate) fn load(folder: &WorkspaceFolder) -> Result<LabelsOfBranches, StoreError> {
    let bytes = folder.read_private(&file())?;
    match bytes.map(|bytes| parsed(&bytes)) {
        Some(Err(StoreError::Parse { .. })) | None => Ok(LabelsOfBranches::default()),
        Some(read) => read,
    }
}

pub(crate) fn change(
    folder: &WorkspaceFolder,
    change: &dyn Fn(&mut LabelsOfBranches),
) -> Result<LabelsOfBranches, StoreError> {
    let file = file();
    let bytes = folder.read_private(&file)?;
    let before = load(folder)?;
    let mut labels = before.clone();
    change(&mut labels);
    if labels == before {
        return Ok(labels);
    }
    if let Some(bytes) = bytes.filter(|bytes| parsed(bytes).is_err()) {
        folder.replace(&unreadable_copy(), &bytes, FileReaders::OnlyTheOwner)?;
    }
    let text = yaml::write(&LabelsFile {
        pirap: FormatVersion::CURRENT,
        labels: &labels,
    })
    .map_err(|error| unreadable(&file, error))?;
    folder.replace(&file, text.as_bytes(), FileReaders::OnlyTheOwner)?;
    Ok(labels)
}
