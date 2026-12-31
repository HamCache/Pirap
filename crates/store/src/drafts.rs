use std::collections::BTreeMap;
use std::fs;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use pirap_application::ports::{
    DiscardedDraft, DraftSecrets, DraftSummary, FileReaders, KeptDraft, LoadedDraft, StoreError,
};
use pirap_domain::{BranchKey, ContentHash, DocPath, Draft, FormatVersion, SecretMap, Timestamp};
use serde::{Deserialize, Serialize};

use crate::disk::At;
use crate::documents::{Entry, entries};
use crate::folder::{DRAFTS, PIRAP, WorkspaceFolder};
use crate::format::{Formats, unreadable};
use crate::{sidecar, yaml};

#[derive(Serialize)]
struct DraftFile<'a> {
    pirap: FormatVersion,
    writer: &'a str,
    draft: &'a Draft,
}

#[derive(Deserialize)]
struct ReadDraftFile {
    #[serde(default)]
    writer: String,
    draft: Draft,
}

const SECRET: &str = ".secret";

fn file_in(branch: &BranchKey, file: &str) -> String {
    format!("{DRAFTS}/{}/{file}", branch.directory_name())
}

#[derive(Debug)]
pub(crate) struct OwnDrafts {
    writer: String,
    seen: BTreeMap<String, ContentHash>,
    not_told: BTreeMap<String, KeptDraft>,
}

impl OwnDrafts {
    pub fn new() -> Self {
        static STARTED: AtomicU64 = AtomicU64::new(0);
        let now = SystemTime::now().duration_since(UNIX_EPOCH);
        let session = (
            std::process::id(),
            STARTED.fetch_add(1, Ordering::Relaxed),
            now.unwrap_or_default().as_nanos(),
        );
        let mut writer = ContentHash::of(format!("{session:?}").as_bytes()).to_string();
        writer.truncate(16);
        Self {
            writer,
            seen: BTreeMap::new(),
            not_told: BTreeMap::new(),
        }
    }

    pub fn see(&mut self, folder: &WorkspaceFolder, branch: &BranchKey, path: &DocPath) {
        let file = file_in(branch, path.as_str());
        match on_disk(folder, branch, path) {
            Ok(Some(hash)) => self.seen.insert(file, hash),
            Ok(None) | Err(_) => self.seen.remove(&file),
        };
    }

    fn is_of_another(
        &self,
        folder: &WorkspaceFolder,
        branch: &BranchKey,
        path: &DocPath,
    ) -> Result<bool, StoreError> {
        let on_disk = on_disk(folder, branch, path)?;
        Ok(on_disk.is_some() && on_disk.as_ref() != self.seen.get(&file_in(branch, path.as_str())))
    }
}

fn on_disk(
    folder: &WorkspaceFolder,
    branch: &BranchKey,
    path: &DocPath,
) -> Result<Option<ContentHash>, StoreError> {
    let Some(mut bytes) = folder.read_private(&file_in(branch, path.as_str()))? else {
        return Ok(None);
    };
    let secrets = folder.read_private(&file_in(branch, &path.secret_file()))?;
    bytes.push(0);
    bytes.extend(secrets.unwrap_or_default());
    Ok(Some(ContentHash::of(&bytes)))
}

fn read(
    folder: &WorkspaceFolder,
    formats: &Formats,
    path: &DocPath,
    file: &str,
) -> Result<Option<ReadDraftFile>, StoreError> {
    let Some(bytes) = folder.read_private(file)? else {
        return Ok(None);
    };
    let text = yaml::text(&bytes).map_err(|error| unreadable(file, error))?;
    let text = formats.upgraded(file, path.kind(), text)?;
    let read: ReadDraftFile = yaml::read(&text).map_err(|error| unreadable(file, error))?;
    Ok(Some(read))
}

pub(crate) fn load(
    folder: &WorkspaceFolder,
    formats: &Formats,
    branch: &BranchKey,
    path: &DocPath,
) -> Result<Option<LoadedDraft>, StoreError> {
    let Some(ReadDraftFile { draft, .. }) =
        read(folder, formats, path, &file_in(branch, path.as_str()))?
    else {
        return Ok(None);
    };
    let secrets = sidecar::load_secrets(folder, &file_in(branch, &path.secret_file()))?;
    Ok(Some(LoadedDraft { draft, secrets }))
}

fn make_room(
    folder: &WorkspaceFolder,
    branch: &BranchKey,
    path: &DocPath,
) -> Result<bool, StoreError> {
    let file = file_in(branch, path.as_str());
    let secret_file = file_in(branch, &path.secret_file());
    let before = read(folder, &Formats::default(), path, &file)
        .and_then(|_| sidecar::load_secrets(folder, &secret_file));
    match before {
        Ok(_) => return Ok(false),
        Err(StoreError::Parse { .. }) => {}
        Err(error) => return Err(error),
    }
    let copy = numbered(&file, "unreadable")
        .find_map(|copy| {
            is_free(folder, &copy)
                .map(|free| free.then_some(copy))
                .transpose()
        })
        .expect("numbers never run out before files do")?;
    copy_aside(folder, &file, &secret_file, &copy)?;
    folder.remove(&secret_file)?;
    Ok(true)
}

fn copy_aside(
    folder: &WorkspaceFolder,
    file: &str,
    secret_file: &str,
    copy: &str,
) -> Result<(), StoreError> {
    let of_the_copy = secret_copy(copy);
    let secrets = folder.read_private(secret_file)?;
    if let Some(bytes) = &secrets {
        folder.replace(&of_the_copy, bytes, FileReaders::OnlyTheOwner)?;
    }
    if let Some(bytes) = folder.read_private(file)? {
        folder.replace(copy, &bytes, FileReaders::OnlyTheOwner)?;
    }
    if secrets.is_none() {
        folder.remove(&of_the_copy)?;
    }
    Ok(())
}

fn keep_the_draft_of_another(
    folder: &WorkspaceFolder,
    ours: &Draft,
    our_secrets: &SecretMap,
) -> Result<Option<KeptDraft>, StoreError> {
    let formats = Formats::default();
    let file = file_in(&ours.branch, ours.path.as_str());
    let secret_file = file_in(&ours.branch, &ours.path.secret_file());
    let Some(theirs) = read(folder, &formats, &ours.path, &file)? else {
        return Ok(None);
    };
    let is_the_same = theirs.draft.base == ours.base
        && theirs.draft.document == ours.document
        && theirs.draft.typed_over_scripts == ours.typed_over_scripts
        && sidecar::load_secrets(folder, &secret_file)? == *our_secrets;
    if is_the_same {
        return Ok(None);
    }
    for copy in numbered(&file, "kept") {
        let is_an_older_one = || {
            let kept = read(folder, &formats, &ours.path, &copy);
            kept.is_ok_and(|kept| {
                kept.is_some_and(|kept| !kept.writer.is_empty() && kept.writer == theirs.writer)
            })
        };
        if is_free(folder, &copy)? || is_an_older_one() {
            copy_aside(folder, &file, &secret_file, &copy)?;
            return Ok(Some(KeptDraft {
                file: format!("{PIRAP}/{copy}"),
            }));
        }
    }
    Ok(None)
}

fn secret_copy(copy: &str) -> String {
    format!("{copy}.secret")
}

fn numbered(file: &str, why: &str) -> impl Iterator<Item = String> {
    (1_u32..).map(move |number| format!("{file}.{why}-{number}"))
}

fn is_free(folder: &WorkspaceFolder, copy: &str) -> Result<bool, StoreError> {
    Ok(fs::symlink_metadata(folder.locate(copy)?).is_err())
}

pub(crate) fn save(
    folder: &WorkspaceFolder,
    own: &mut OwnDrafts,
    draft: &Draft,
    secrets: &SecretMap,
) -> Result<Option<KeptDraft>, StoreError> {
    let file = file_in(&draft.branch, draft.path.as_str());
    let secret_file = file_in(&draft.branch, &draft.path.secret_file());
    if !secrets.is_empty() {
        folder.check_private(&secret_file)?;
    }
    folder.check_private(&file)?;
    let is_replaced = make_room(folder, &draft.branch, &draft.path)?;
    if !is_replaced
        && own.is_of_another(folder, &draft.branch, &draft.path)?
        && let Some(kept) = keep_the_draft_of_another(folder, draft, secrets)?
    {
        own.not_told.insert(file.clone(), kept);
    }
    let written = write(folder, &own.writer, draft, secrets);
    own.see(folder, &draft.branch, &draft.path);
    written.map(|()| own.not_told.remove(&file))
}

fn write(
    folder: &WorkspaceFolder,
    writer: &str,
    draft: &Draft,
    secrets: &SecretMap,
) -> Result<(), StoreError> {
    let file = file_in(&draft.branch, draft.path.as_str());
    let secret_file = file_in(&draft.branch, &draft.path.secret_file());
    let text = yaml::write(&DraftFile {
        pirap: FormatVersion::CURRENT,
        writer,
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
    own: &mut OwnDrafts,
    branch: &BranchKey,
    path: &DocPath,
) -> Result<DiscardedDraft, StoreError> {
    if own.is_of_another(folder, branch, path)? {
        return Ok(DiscardedDraft::LeftToAnotherSession);
    }
    make_room(folder, branch, path)?;
    let file = file_in(branch, path.as_str());
    folder.remove(&file)?;
    folder.remove(&file_in(branch, &path.secret_file()))?;
    folder.remove_empty_directories(&file, DRAFTS)?;
    own.see(folder, branch, path);
    Ok(DiscardedDraft::Removed)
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
        Ok(read) => Ok(read.map(|ReadDraftFile { draft, .. }| DraftSummary {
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
