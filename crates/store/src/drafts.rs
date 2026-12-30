use std::fs;
use std::time::UNIX_EPOCH;

use pirap_application::ports::{DraftSummary, LoadedDraft, StoreError};
use pirap_domain::{BranchKey, DocPath, Draft, FormatVersion, SecretMap, Timestamp};
use serde::{Deserialize, Serialize};

use crate::disk::At;
use crate::documents::{Entry, entries};
use crate::folder::{DRAFTS, WorkspaceFolder};
use crate::format::{Formats, unreadable};
use crate::replace::Readers;
use crate::{sidecar, yaml};

#[derive(Serialize)]
struct DraftFile<'a> {
    pirap: FormatVersion,
    draft: &'a Draft,
}

#[derive(Deserialize)]
struct ReadDraftFile {
    draft: Draft,
}

fn file_in(branch: &BranchKey, file: &str) -> String {
    format!("{DRAFTS}/{}/{file}", branch.directory_name())
}

fn read(
    folder: &WorkspaceFolder,
    formats: &Formats,
    path: &DocPath,
    file: &str,
) -> Result<Option<Draft>, StoreError> {
    let Some(bytes) = folder.read_private(file)? else {
        return Ok(None);
    };
    let text = yaml::text(&bytes).map_err(|error| unreadable(file, error))?;
    let text = formats.upgraded(file, path.kind(), text)?;
    let read: ReadDraftFile = yaml::read(&text).map_err(|error| unreadable(file, error))?;
    Ok(Some(read.draft))
}

pub(crate) fn load(
    folder: &WorkspaceFolder,
    formats: &Formats,
    branch: &BranchKey,
    path: &DocPath,
) -> Result<Option<LoadedDraft>, StoreError> {
    let Some(draft) = read(folder, formats, path, &file_in(branch, path.as_str()))? else {
        return Ok(None);
    };
    let secrets = sidecar::load_secrets(folder, &file_in(branch, &path.secret_file()))?;
    Ok(Some(LoadedDraft { draft, secrets }))
}

pub(crate) fn save(
    folder: &WorkspaceFolder,
    draft: &Draft,
    secrets: &SecretMap,
) -> Result<(), StoreError> {
    let file = file_in(&draft.branch, draft.path.as_str());
    let secret_file = file_in(&draft.branch, &draft.path.secret_file());
    let text = yaml::write(&DraftFile {
        pirap: FormatVersion::CURRENT,
        draft,
    })
    .map_err(|error| unreadable(&file, error))?;
    sidecar::add_secrets(folder, &secret_file, secrets)?;
    folder.replace(&file, text.as_bytes(), Readers::OnlyTheOwner)?;
    let no_longer_used = sidecar::load_secrets(folder, &secret_file)?
        .into_keys()
        .filter(|slot| !secrets.contains_key(slot))
        .collect();
    sidecar::remove_secrets(folder, &secret_file, &no_longer_used)
}

pub(crate) fn discard(
    folder: &WorkspaceFolder,
    branch: &BranchKey,
    path: &DocPath,
) -> Result<(), StoreError> {
    let file = file_in(branch, path.as_str());
    folder.remove(&file)?;
    folder.remove(&file_in(branch, &path.secret_file()))?;
    folder.remove_empty_directories(&file, DRAFTS)
}

pub(crate) fn list(
    folder: &WorkspaceFolder,
    formats: &Formats,
) -> Result<Vec<DraftSummary>, StoreError> {
    let mut found = Vec::new();
    for (branch_directory, entry) in entries(&folder.locate(DRAFTS)?)? {
        if entry == Entry::Folder {
            let branch = BranchKey::from_directory_name(&branch_directory).ok();
            let mut files = Vec::new();
            collect_drafts(folder, &branch_directory, "", &mut files)?;
            for path in files {
                let file = format!("{DRAFTS}/{branch_directory}/{path}");
                found.extend(summary(folder, formats, branch.clone(), path, &file)?);
            }
        }
    }
    Ok(found)
}

fn collect_drafts(
    folder: &WorkspaceFolder,
    branch_directory: &str,
    below: &str,
    found: &mut Vec<DocPath>,
) -> Result<(), StoreError> {
    let directory = format!("{DRAFTS}/{branch_directory}/{below}");
    for (name, entry) in entries(&folder.locate(&directory)?)? {
        let file = format!("{below}{name}");
        match entry {
            Entry::Folder => {
                collect_drafts(folder, branch_directory, &format!("{file}/"), found)?;
            }
            Entry::File => found.extend(file.parse::<DocPath>()),
            Entry::Link => {}
        }
    }
    Ok(())
}

fn summary(
    folder: &WorkspaceFolder,
    formats: &Formats,
    branch: Option<BranchKey>,
    path: DocPath,
    file: &str,
) -> Result<Option<DraftSummary>, StoreError> {
    match read(folder, formats, &path, file) {
        Ok(draft) => Ok(draft.map(|draft| DraftSummary {
            path,
            branch: draft.branch,
            changed_at: draft.changed_at,
        })),
        Err(StoreError::Parse { .. } | StoreError::NewerFormat { .. }) => {
            let changed_at = written_at(folder, file)?;
            Ok(branch.map(|branch| DraftSummary {
                path,
                branch,
                changed_at,
            }))
        }
        Err(error) => Err(error),
    }
}

fn written_at(folder: &WorkspaceFolder, file: &str) -> Result<Timestamp, StoreError> {
    let path = folder.locate(file)?;
    let modified = fs::metadata(&path)
        .and_then(|metadata| metadata.modified())
        .at(&path)?;
    let millis = modified
        .duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|elapsed| i64::try_from(elapsed.as_millis()).ok());
    Ok(Timestamp::from_millis(millis.unwrap_or_default()))
}
