use std::collections::BTreeSet;
use std::fmt;
use std::path::PathBuf;

use pirap_domain::{
    BranchKey, ContentHash, Cookies, DocKind, DocPath, Document, Draft, FormatVersion,
    LabelsOfBranches, LocalMap, PackageLock, PathError, SecretMap, SecretSlot, Timestamp, VarName,
    WorkspaceState,
};

use super::{CertificatePaths, ManyChanges, SharedFilesBefore, VaultValues};
use crate::save_guard::Cleared;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum StoreError {
    #[error("{path} is not the file it was when it was read")]
    Conflict {
        path: DocPath,
        on_disk: Option<ContentHash>,
    },
    #[error("{file} has format {}, and this version reads up to {}", needed.get(), FormatVersion::CURRENT.get())]
    NewerFormat { file: String, needed: FormatVersion },
    #[error("{file} cannot be read at line {line:?}")]
    Parse { file: String, line: Option<usize> },
    #[error("this version cannot open a {0:?}")]
    UnsupportedKind(DocKind),
    #[error("{0} does not exist")]
    NotFound(PathBuf),
    #[error("{0} is a symbolic link, and a workspace is used only through real files")]
    Symlink(PathBuf),
    #[error("{file} would hold private values, but {reason}")]
    NotPrivate { file: String, reason: NotPrivate },
    #[error("no permission for {0}")]
    Permission(PathBuf),
    #[error("the disk is full")]
    DiskFull,
    #[error("{path}: {kind}")]
    Io {
        path: PathBuf,
        kind: std::io::ErrorKind,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum NotPrivate {
    #[error("git tracks it")]
    TrackedByGit,
    #[error("the ignore rules of git do not cover it")]
    NotIgnored,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExposedFile {
    pub file: String,
    pub reason: NotPrivate,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkippedFile {
    pub file: String,
    pub reason: PathError,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Listing {
    pub documents: Vec<DocPath>,
    pub without_yaml: Vec<DocPath>,
    pub skipped: Vec<SkippedFile>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct LoadedDocument {
    pub document: Document,
    pub hash: ContentHash,
    pub secrets: SecretMap,
    pub locals: LocalMap,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeptDraft {
    pub file: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiscardedDraft {
    Removed,
    LeftToAnotherSession,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DraftSecrets {
    pub document: Option<DocPath>,
    pub branch: Option<BranchKey>,
    pub secrets: Result<SecretMap, StoreError>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PrivateValues {
    pub secrets: SecretMap,
    pub locals: LocalMap,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SecretChanges {
    pub set: SecretMap,
    pub remove: BTreeSet<SecretSlot>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct LocalChanges {
    pub set: LocalMap,
    pub remove: BTreeSet<VarName>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SaveRequest {
    pub path: DocPath,
    pub document: Cleared<Document>,
    pub secrets: SecretChanges,
    pub base: Option<ContentHash>,
}

#[derive(Clone, PartialEq, Eq, Default)]
pub struct FilesOfADocument {
    pub yaml: Option<Vec<u8>>,
    pub secret: Option<Vec<u8>>,
    pub local: Option<Vec<u8>>,
}

impl fmt::Debug for FilesOfADocument {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FilesOfADocument").finish_non_exhaustive()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[must_use]
pub struct UndoableSave {
    pub path: DocPath,
    pub before: FilesOfADocument,
    pub after: FilesOfADocument,
}

#[derive(Debug, Clone, PartialEq)]
pub struct LoadedDraft {
    pub draft: Draft,
    pub secrets: SecretMap,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DraftSummary {
    pub path: DocPath,
    pub branch: BranchKey,
    pub changed_at: Timestamp,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PrivateFiles {
    Keep,
    Remove,
}

pub trait DocumentStore: Send + Sync {
    fn list(&self) -> Result<Listing, StoreError>;

    fn load(&self, path: &DocPath) -> Result<LoadedDocument, StoreError>;

    fn load_private_values(&self, path: &DocPath) -> Result<PrivateValues, StoreError>;

    fn check_writable(
        &self,
        path: &DocPath,
        document: &Cleared<Document>,
        base: Option<&ContentHash>,
    ) -> Result<(), StoreError>;

    fn save(&self, request: SaveRequest) -> Result<ContentHash, StoreError>;

    fn save_undoable(
        &self,
        request: SaveRequest,
        locals: LocalChanges,
    ) -> Result<UndoableSave, StoreError>;

    fn undo(&self, saved: &UndoableSave) -> Result<(), StoreError>;

    fn delete(
        &self,
        path: &DocPath,
        base: &ContentHash,
        private: PrivateFiles,
    ) -> Result<(), StoreError>;

    fn change_many(&self, changes: ManyChanges) -> Result<SharedFilesBefore, StoreError>;

    fn change_secrets(&self, path: &DocPath, changes: SecretChanges) -> Result<(), StoreError>;

    fn change_locals(&self, path: &DocPath, changes: LocalChanges) -> Result<(), StoreError>;

    fn list_drafts(&self) -> Result<Vec<DraftSummary>, StoreError>;

    fn list_draft_secrets(&self) -> Result<Vec<DraftSecrets>, StoreError>;

    fn load_draft(
        &self,
        branch: &BranchKey,
        path: &DocPath,
    ) -> Result<Option<LoadedDraft>, StoreError>;

    fn save_draft(
        &self,
        draft: &Draft,
        secrets: &SecretMap,
    ) -> Result<Option<KeptDraft>, StoreError>;

    fn discard_draft(
        &self,
        branch: &BranchKey,
        path: &DocPath,
    ) -> Result<DiscardedDraft, StoreError>;

    fn keep_draft_beside(
        &self,
        draft: &Draft,
        secrets: &SecretMap,
    ) -> Result<KeptDraft, StoreError>;

    fn exposed_files(&self) -> Result<Vec<ExposedFile>, StoreError>;

    fn load_state(&self) -> Result<WorkspaceState, StoreError>;

    fn save_state(&self, state: &WorkspaceState) -> Result<(), StoreError>;

    fn load_labels(&self) -> Result<LabelsOfBranches, StoreError>;

    fn change_labels(
        &self,
        change: &dyn Fn(&mut LabelsOfBranches),
    ) -> Result<LabelsOfBranches, StoreError>;

    fn load_cookies(&self) -> Result<Cookies, StoreError>;

    fn change_cookies(&self, change: &dyn Fn(&mut Cookies)) -> Result<Cookies, StoreError>;

    fn load_vault(&self) -> Result<VaultValues, StoreError>;

    fn change_vault(&self, change: &dyn Fn(&mut VaultValues)) -> Result<VaultValues, StoreError>;

    fn load_certificates(&self, collection: &DocPath) -> Result<CertificatePaths, StoreError>;

    fn change_certificates(
        &self,
        collection: &DocPath,
        change: &dyn Fn(&mut CertificatePaths),
    ) -> Result<CertificatePaths, StoreError>;

    fn load_package_lock(&self) -> Result<PackageLock, StoreError>;

    fn change_package_lock(
        &self,
        change: &dyn Fn(&mut PackageLock),
    ) -> Result<PackageLock, StoreError>;
}
