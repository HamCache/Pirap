mod undo;

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};

use pirap_application::ports::{
    CertificatePaths, DiscardedDraft, DocumentStore, DraftSecrets, DraftSummary, ExposedFile,
    FileReaders, KeptDraft, Listing, LoadedDocument, LoadedDraft, LocalChanges, ManyChanges,
    PrivateFiles, PrivateValues, SaveRequest, SecretChanges, SharedFilesBefore, SkippedFile,
    StoreError, UndoableSave, VaultValues,
};
use pirap_application::save_guard::Cleared;
use pirap_domain::{
    BranchKey, ContentHash, Cookies, DocPath, Document, Draft, LabelsOfBranches, PackageLock,
    PathError, SecretMap, WorkspaceState,
};
use serde::{Serialize, Serializer};

use crate::disk::{At, if_present};
use crate::drafts::{self, OwnDrafts};
use crate::exposed::exposed_files;
use crate::folder::{LockName, WorkspaceFolder};
use crate::format::{Formats, unreadable};
use crate::{certificates, cookies, labels, many_documents, packages, sidecar, state, vault, yaml};

const TOP_FILES: [&str; 2] = ["workspace.yaml", "globals.yaml"];
const TOP_FOLDERS: [&str; 5] = ["collections", "environments", "flows", "nfts", "loadtests"];

#[derive(Debug)]
pub struct FileDocuments {
    folder: WorkspaceFolder,
    formats: Formats,
    own_drafts: Mutex<OwnDrafts>,
}

pub(crate) struct ClearedFile<'a>(pub(crate) &'a Cleared<Document>);

impl Serialize for ClearedFile<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.0.get().write_file(serializer)
    }
}

impl FileDocuments {
    pub(crate) fn new(folder: WorkspaceFolder, formats: Formats) -> Self {
        Self {
            folder,
            formats,
            own_drafts: Mutex::new(OwnDrafts::new()),
        }
    }

    fn own_drafts(&self) -> MutexGuard<'_, OwnDrafts> {
        self.own_drafts
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    fn check_base(&self, path: &DocPath, base: Option<&ContentHash>) -> Result<(), StoreError> {
        let bytes = self.folder.read(path.as_str())?;
        if let Some(bytes) = &bytes {
            self.formats.refuse_newer(path.as_str(), bytes)?;
        }
        let on_disk = bytes.map(|bytes| ContentHash::of(&bytes));
        if on_disk.as_ref() == base {
            Ok(())
        } else {
            Err(StoreError::Conflict {
                path: path.clone(),
                on_disk,
            })
        }
    }

    fn put_back(&self, file: &str, before: Option<&[u8]>) -> Result<(), StoreError> {
        match before {
            Some(bytes) => self.folder.replace(file, bytes, FileReaders::OnlyTheOwner),
            None => self.folder.remove(file),
        }
    }

    fn save_alone(&self, request: SaveRequest) -> Result<ContentHash, StoreError> {
        let SaveRequest {
            path,
            document,
            secrets,
            base,
        } = request;
        if document.get().kind() != path.kind() {
            return Err(StoreError::UnsupportedKind(path.kind()));
        }
        let text = text_of(&path, &document)?;
        self.check_base(&path, base.as_ref())?;
        self.check_replaceable(&path, &text, base.as_ref())?;
        let _ = self.folder.protect_repository();
        let secret_file = path.secret_file();
        if !secrets.remove.is_empty() {
            self.folder.check_private(&secret_file)?;
        }
        let secrets_before = self.folder.read_private(&secret_file)?;
        let put_back_secrets = || {
            let now = self.folder.read_private(&secret_file);
            if !secrets.set.is_empty() && now.as_ref() != Ok(&secrets_before) {
                let _ = self.put_back(&secret_file, secrets_before.as_deref());
            }
        };
        sidecar::add_secrets(&self.folder, &secret_file, &secrets.set)
            .inspect_err(|_| put_back_secrets())?;
        let hash = ContentHash::of(text.as_bytes());
        if base != Some(hash) {
            let written = self.folder.replace_if(
                path.as_str(),
                text.as_bytes(),
                FileReaders::AsTheUserSet,
                || self.check_base(&path, base.as_ref()),
            );
            if let Err(error) = written {
                if !self.is_on_disk(&path, &hash) {
                    put_back_secrets();
                }
                return Err(error);
            }
        }
        sidecar::remove_secrets(&self.folder, &secret_file, &secrets.remove)?;
        Ok(hash)
    }

    fn check_replaceable(
        &self,
        path: &DocPath,
        text: &str,
        base: Option<&ContentHash>,
    ) -> Result<(), StoreError> {
        if base == Some(&ContentHash::of(text.as_bytes())) {
            Ok(())
        } else {
            self.refuse_read_only(path.as_str())
        }
    }

    fn is_on_disk(&self, path: &DocPath, hash: &ContentHash) -> bool {
        let bytes = self.folder.read(path.as_str());
        bytes.is_ok_and(|bytes| bytes.is_some_and(|bytes| ContentHash::of(&bytes) == *hash))
    }

    fn refuse_newer_document(&self, path: &DocPath) -> Result<(), StoreError> {
        match self.folder.read(path.as_str())? {
            Some(bytes) => self.formats.refuse_newer(path.as_str(), &bytes),
            None => Ok(()),
        }
    }

    fn walk(&self, folder: &str, listing: &mut Listing) -> Result<(), StoreError> {
        let path = self.folder.locate(folder)?;
        for (name, is_folder) in entries(&path)? {
            if name.starts_with('.') {
                continue;
            }
            let file = format!("{folder}/{name}");
            if is_folder != Entry::Folder && is_private(&file) {
                listing.without_yaml.extend(DocPath::from_any_file(&file));
            }
            match is_folder {
                Entry::Folder => self.walk(&file, listing)?,
                Entry::File if name.ends_with(".yaml") => match file.parse() {
                    Ok(document) => listing.documents.push(document),
                    Err(reason) => listing.skipped.push(SkippedFile { file, reason }),
                },
                Entry::File => {}
                Entry::Link => listing.skipped.push(SkippedFile {
                    file,
                    reason: PathError::UnknownPlace,
                }),
            }
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Entry {
    File,
    Folder,
    Link,
}

pub(crate) fn entries(folder: &Path) -> Result<Vec<(String, Entry)>, StoreError> {
    let Some(entries) = if_present(fs::read_dir(folder)).at(folder)? else {
        return Ok(Vec::new());
    };
    let mut found = Vec::new();
    for entry in entries {
        let entry = entry.at(folder)?;
        let kind = entry.file_type().at(&entry.path())?;
        let kind = if kind.is_symlink() {
            Entry::Link
        } else if kind.is_dir() {
            Entry::Folder
        } else {
            Entry::File
        };
        found.push((entry.file_name().to_string_lossy().into_owned(), kind));
    }
    found.sort_by(|(a, _), (b, _)| a.cmp(b));
    Ok(found)
}

fn text_of(path: &DocPath, document: &Cleared<Document>) -> Result<String, StoreError> {
    yaml::write(&ClearedFile(document)).map_err(|error| unreadable(path.as_str(), error))
}

fn is_private(file: &str) -> bool {
    file.ends_with(".secret") || file.ends_with(".local")
}

fn certificates_of(collection: &DocPath) -> Result<String, StoreError> {
    let file = collection.certificates_file();
    file.ok_or_else(|| StoreError::UnsupportedKind(collection.kind()))
}

fn not_found(path: &DocPath) -> StoreError {
    StoreError::NotFound(PathBuf::from(path.as_str()))
}

fn refuse_unsupported(path: &DocPath) -> Result<(), StoreError> {
    if Document::is_supported(path.kind()) {
        Ok(())
    } else {
        Err(StoreError::UnsupportedKind(path.kind()))
    }
}

impl DocumentStore for FileDocuments {
    fn list(&self) -> Result<Listing, StoreError> {
        let mut listing = Listing::default();
        for file in TOP_FILES {
            match self.folder.locate(file) {
                Ok(path) if path.is_file() => listing.documents.extend(file.parse::<DocPath>()),
                Ok(_) => {}
                Err(StoreError::Symlink(link)) if link.ends_with(file) => {
                    listing.skipped.push(SkippedFile {
                        file: file.to_owned(),
                        reason: PathError::UnknownPlace,
                    });
                }
                Err(error) => return Err(error),
            }
        }
        for folder in TOP_FOLDERS {
            match self.walk(folder, &mut listing) {
                Err(StoreError::Symlink(_)) => listing.skipped.push(SkippedFile {
                    file: folder.to_owned(),
                    reason: PathError::UnknownPlace,
                }),
                walked => walked?,
            }
        }
        for path in [DocPath::workspace(), DocPath::globals()] {
            let is_there = |file: String| {
                let path = self.folder.root().join("pirap").join(file);
                Ok(if_present(fs::symlink_metadata(&path)).at(&path)?.is_some())
            };
            if is_there(path.secret_file())? || is_there(path.local_file())? {
                listing.without_yaml.push(path);
            }
        }
        listing.documents.sort();
        let documents: BTreeSet<&DocPath> = listing.documents.iter().collect();
        listing
            .without_yaml
            .retain(|path| !documents.contains(path));
        listing.without_yaml.sort();
        listing.without_yaml.dedup();
        Ok(listing)
    }

    fn load(&self, path: &DocPath) -> Result<LoadedDocument, StoreError> {
        refuse_unsupported(path)?;
        let _unchanged_while_read = self.folder.lock_to_read(LockName::Documents)?;
        let bytes = self
            .folder
            .read(path.as_str())?
            .ok_or_else(|| not_found(path))?;
        let text = yaml::text(&bytes).map_err(|error| unreadable(path.as_str(), error))?;
        let text = self.formats.upgraded(path.as_str(), path.kind(), text)?;
        let document = yaml::read_document(path.kind(), &text)
            .map_err(|error| unreadable(path.as_str(), error))?;
        Ok(LoadedDocument {
            document,
            hash: ContentHash::of(&bytes),
            secrets: sidecar::load_secrets(&self.folder, &path.secret_file())?,
            locals: sidecar::load_locals(&self.folder, &path.local_file())?,
        })
    }

    fn load_private_values(&self, path: &DocPath) -> Result<PrivateValues, StoreError> {
        let _unchanged_while_read = self.folder.lock_to_read(LockName::Documents)?;
        Ok(PrivateValues {
            secrets: sidecar::load_secrets(&self.folder, &path.secret_file())?,
            locals: sidecar::load_locals(&self.folder, &path.local_file())?,
        })
    }

    fn check_writable(
        &self,
        path: &DocPath,
        document: &Cleared<Document>,
        base: Option<&ContentHash>,
    ) -> Result<(), StoreError> {
        self.check_replaceable(path, &text_of(path, document)?, base)
    }

    fn save(&self, request: SaveRequest) -> Result<ContentHash, StoreError> {
        let _alone = self.folder.lock(LockName::Documents)?;
        self.save_alone(request)
    }

    fn save_undoable(
        &self,
        request: SaveRequest,
        locals: LocalChanges,
    ) -> Result<UndoableSave, StoreError> {
        self.save_and_look(request, locals)
    }

    fn undo(&self, saved: &UndoableSave) -> Result<(), StoreError> {
        self.take_back(saved)
    }

    fn delete(
        &self,
        path: &DocPath,
        base: &ContentHash,
        private: PrivateFiles,
    ) -> Result<(), StoreError> {
        let _alone = self.folder.lock(LockName::Documents)?;
        self.check_base(path, Some(base))?;
        let beside = match private {
            PrivateFiles::Remove => path.private_files(),
            PrivateFiles::Keep => Vec::new(),
        };
        for file in &beside {
            sidecar::refuse_newer(&self.folder, file)?;
        }
        self.folder.remove(path.as_str())?;
        for file in &beside {
            self.folder.remove(file)?;
        }
        self.folder.remove_empty_directories(path.as_str(), "")
    }

    fn change_many(&self, changes: ManyChanges) -> Result<SharedFilesBefore, StoreError> {
        let _alone = self.folder.lock(LockName::Documents)?;
        many_documents::change(&self.folder, &self.formats, &changes)
    }

    fn change_secrets(&self, path: &DocPath, changes: SecretChanges) -> Result<(), StoreError> {
        let _alone = self.folder.lock(LockName::Documents)?;
        self.refuse_newer_document(path)?;
        let file = path.secret_file();
        sidecar::add_secrets(&self.folder, &file, &changes.set)?;
        sidecar::remove_secrets(&self.folder, &file, &changes.remove)
    }

    fn change_locals(&self, path: &DocPath, changes: LocalChanges) -> Result<(), StoreError> {
        let _alone = self.folder.lock(LockName::Documents)?;
        self.refuse_newer_document(path)?;
        sidecar::change_locals(
            &self.folder,
            &path.local_file(),
            changes.set,
            &changes.remove,
        )
    }

    fn list_drafts(&self) -> Result<Vec<DraftSummary>, StoreError> {
        self.own_drafts()
            .start_anew_where_no_draft_is_left(&self.folder);
        drafts::list(&self.folder, &self.formats)
    }

    fn list_draft_secrets(&self) -> Result<Vec<DraftSecrets>, StoreError> {
        let _unchanged_while_read = self.folder.lock_to_read(LockName::Documents)?;
        drafts::list_secrets(&self.folder)
    }

    fn load_draft(
        &self,
        branch: &BranchKey,
        path: &DocPath,
    ) -> Result<Option<LoadedDraft>, StoreError> {
        let _unchanged_while_read = self.folder.lock_to_read(LockName::Documents)?;
        self.own_drafts()
            .go_on_from_the_disk(&self.folder, branch, path);
        drafts::load(&self.folder, &self.formats, branch, path)
    }

    fn save_draft(
        &self,
        draft: &Draft,
        secrets: &SecretMap,
    ) -> Result<Option<KeptDraft>, StoreError> {
        let _alone = self.folder.lock(LockName::Documents)?;
        drafts::save(&self.folder, &mut self.own_drafts(), draft, secrets)
    }

    fn discard_draft(
        &self,
        branch: &BranchKey,
        path: &DocPath,
    ) -> Result<DiscardedDraft, StoreError> {
        let _alone = self.folder.lock(LockName::Documents)?;
        drafts::discard(&self.folder, &mut self.own_drafts(), branch, path)
    }

    fn keep_draft_beside(
        &self,
        draft: &Draft,
        secrets: &SecretMap,
    ) -> Result<KeptDraft, StoreError> {
        let _alone = self.folder.lock(LockName::Documents)?;
        drafts::keep_beside(&self.folder, draft, secrets)
    }

    fn exposed_files(&self) -> Result<Vec<ExposedFile>, StoreError> {
        exposed_files(&self.folder)
    }

    fn load_state(&self) -> Result<WorkspaceState, StoreError> {
        state::load(&self.folder)
    }

    fn save_state(&self, state: &WorkspaceState) -> Result<(), StoreError> {
        state::save(&self.folder, state)
    }

    fn load_labels(&self) -> Result<LabelsOfBranches, StoreError> {
        labels::load(&self.folder)
    }

    fn change_labels(
        &self,
        change: &dyn Fn(&mut LabelsOfBranches),
    ) -> Result<LabelsOfBranches, StoreError> {
        let _alone = self.folder.lock(LockName::Documents)?;
        labels::change(&self.folder, change)
    }

    fn load_cookies(&self) -> Result<Cookies, StoreError> {
        let _unchanged_while_read = self.folder.lock_to_read(LockName::Documents)?;
        cookies::load(&self.folder)
    }

    fn change_cookies(&self, change: &dyn Fn(&mut Cookies)) -> Result<Cookies, StoreError> {
        let _alone = self.folder.lock(LockName::Documents)?;
        cookies::change(&self.folder, change)
    }

    fn load_vault(&self) -> Result<VaultValues, StoreError> {
        let _unchanged_while_read = self.folder.lock_to_read(LockName::Documents)?;
        vault::load(&self.folder)
    }

    fn change_vault(&self, change: &dyn Fn(&mut VaultValues)) -> Result<VaultValues, StoreError> {
        let _alone = self.folder.lock(LockName::Documents)?;
        vault::change(&self.folder, change)
    }

    fn load_certificates(&self, collection: &DocPath) -> Result<CertificatePaths, StoreError> {
        let _unchanged_while_read = self.folder.lock_to_read(LockName::Documents)?;
        certificates::load(&self.folder, &certificates_of(collection)?)
    }

    fn change_certificates(
        &self,
        collection: &DocPath,
        change: &dyn Fn(&mut CertificatePaths),
    ) -> Result<CertificatePaths, StoreError> {
        let _alone = self.folder.lock(LockName::Documents)?;
        certificates::change(&self.folder, &certificates_of(collection)?, change)
    }

    fn load_package_lock(&self) -> Result<PackageLock, StoreError> {
        let _unchanged_while_read = self.folder.lock_to_read(LockName::Documents)?;
        packages::load(&self.folder)
    }

    fn change_package_lock(
        &self,
        change: &dyn Fn(&mut PackageLock),
    ) -> Result<PackageLock, StoreError> {
        let _alone = self.folder.lock(LockName::Documents)?;
        packages::change(&self.folder, change)
    }
}
