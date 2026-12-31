use std::fs;
use std::time::UNIX_EPOCH;

use pirap_application::ports::{DraftSecrets, DraftSummary, FileReaders, LoadedDraft, StoreError};
use pirap_domain::{BranchKey, DocPath, Draft, FormatVersion, SecretMap, Timestamp};
use serde::{Deserialize, Serialize};

use crate::disk::At;
use crate::documents::{Entry, entries};
use crate::folder::{DRAFTS, WorkspaceFolder};
use crate::format::{Formats, unreadable};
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

const SECRET: &str = ".secret";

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

fn make_room(
    folder: &WorkspaceFolder,
    branch: &BranchKey,
    path: &DocPath,
) -> Result<(), StoreError> {
    let file = file_in(branch, path.as_str());
    let secret_file = file_in(branch, &path.secret_file());
    let before = read(folder, &Formats::default(), path, &file)
        .and_then(|_| sidecar::load_secrets(folder, &secret_file));
    match before {
        Ok(_) => return Ok(()),
        Err(StoreError::Parse { .. }) => {}
        Err(error) => return Err(error),
    }
    let copy = free_copy(folder, &file)?;
    for (from, to) in [(&file, copy.clone()), (&secret_file, secret_copy(&copy))] {
        if let Some(bytes) = folder.read_private(from)? {
            folder.replace(&to, &bytes, FileReaders::OnlyTheOwner)?;
        }
    }
    folder.remove(&secret_file)
}

fn secret_copy(copy: &str) -> String {
    format!("{copy}.secret")
}

fn free_copy(folder: &WorkspaceFolder, file: &str) -> Result<String, StoreError> {
    let is_there = |copy: &str| Ok(fs::symlink_metadata(folder.locate(copy)?).is_ok());
    let mut number = 1_u32;
    loop {
        let copy = format!("{file}.unreadable-{number}");
        if !is_there(&copy)? && !is_there(&secret_copy(&copy))? {
            return Ok(copy);
        }
        number += 1;
    }
}

pub(crate) fn save(
    folder: &WorkspaceFolder,
    draft: &Draft,
    secrets: &SecretMap,
) -> Result<(), StoreError> {
    let file = file_in(&draft.branch, draft.path.as_str());
    let secret_file = file_in(&draft.branch, &draft.path.secret_file());
    if !secrets.is_empty() {
        folder.check_private(&secret_file)?;
    }
    folder.check_private(&file)?;
    make_room(folder, &draft.branch, &draft.path)?;
    let text = yaml::write(&DraftFile {
        pirap: FormatVersion::CURRENT,
        draft,
    })
    .map_err(|error| unreadable(&file, error))?;
    sidecar::add_secrets(folder, &secret_file, secrets)?;
    folder.replace(&file, text.as_bytes(), FileReaders::OnlyTheOwner)?;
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
    make_room(folder, branch, path)?;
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
            collect_files(folder, &branch_directory, "", &mut files)?;
            for path in files.iter().filter_map(|file| file.parse::<DocPath>().ok()) {
                let file = format!("{DRAFTS}/{branch_directory}/{path}");
                found.extend(summary(folder, formats, branch.clone(), path, &file)?);
            }
        }
    }
    Ok(found)
}

pub(crate) fn list_secrets(folder: &WorkspaceFolder) -> Result<Vec<DraftSecrets>, StoreError> {
    let mut found = Vec::new();
    for (branch_directory, entry) in entries(&folder.locate(DRAFTS)?)? {
        if entry != Entry::Folder {
            continue;
        }
        let branch = BranchKey::from_directory_name(&branch_directory).ok();
        let mut files = Vec::new();
        collect_files(folder, &branch_directory, "", &mut files)?;
        for file in files.iter().filter(|file| file.ends_with(SECRET)) {
            let Some((document, is_a_copy)) = document_of(file) else {
                continue;
            };
            let secrets =
                sidecar::load_secrets(folder, &format!("{DRAFTS}/{branch_directory}/{file}"));
            if is_a_copy && matches!(secrets, Err(StoreError::Parse { .. })) {
                continue;
            }
            found.push(DraftSecrets {
                document,
                branch: branch.clone().filter(|_| !is_a_copy),
                secrets,
            });
        }
    }
    Ok(found)
}

fn document_of(secret_file: &str) -> Option<(DocPath, bool)> {
    match secret_file.split_once(".yaml.") {
        Some((document, _)) => Some((format!("{document}.yaml").parse().ok()?, true)),
        None => Some((DocPath::from_any_file(secret_file).ok()?, false)),
    }
}

fn collect_files(
    folder: &WorkspaceFolder,
    branch_directory: &str,
    below: &str,
    found: &mut Vec<String>,
) -> Result<(), StoreError> {
    let directory = format!("{DRAFTS}/{branch_directory}/{below}");
    for (name, entry) in entries(&folder.locate(&directory)?)? {
        let file = format!("{below}{name}");
        match entry {
            Entry::Folder => {
                collect_files(folder, branch_directory, &format!("{file}/"), found)?;
            }
            Entry::File => found.push(file),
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
