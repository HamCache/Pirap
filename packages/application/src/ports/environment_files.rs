use std::path::{Path, PathBuf};

use pirap_domain::env_file::{
    ExportFormat, ExportRow, ExportedFile, ImportError, ImportedFile, SecretsInExport,
};
use pirap_domain::{ImportKind, SecretValue, WorkspaceRoot};

pub trait EnvironmentFiles: Send + Sync {
    fn kind_of(&self, path: &Path) -> Option<ImportKind>;

    fn import(
        &self,
        kind: &ImportKind,
        path: &Path,
        text: &str,
    ) -> Result<ImportedFile, ImportError>;

    fn export(
        &self,
        format: ExportFormat,
        environment_name: &str,
        rows: &[ExportRow],
        secrets: SecretsInExport,
    ) -> ExportedFile;
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ExternalFileError {
    #[error("{0} does not exist")]
    NotFound(PathBuf),
    #[error("no permission for {0}")]
    Permission(PathBuf),
    #[error("{0} is in the workspace, but leads to a file outside it")]
    OutsideWorkspace(PathBuf),
    #[error("{path} is larger than {limit_bytes} bytes")]
    TooLarge { path: PathBuf, limit_bytes: u64 },
    #[error("{0} is not text")]
    NotText(PathBuf),
    #[error("the disk is full")]
    DiskFull,
    #[error("{path}: {kind}")]
    Io {
        path: PathBuf,
        kind: std::io::ErrorKind,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileReaders {
    OnlyTheOwner,
    AsTheUserSet,
}

pub trait ExternalFiles: Send + Sync {
    fn read_text(
        &self,
        path: &Path,
        workspace: &WorkspaceRoot,
    ) -> Result<SecretValue, ExternalFileError>;

    fn real_file(&self, path: &Path) -> Result<PathBuf, ExternalFileError>;

    fn write_whole_bytes(
        &self,
        path: &Path,
        bytes: &[u8],
        readers: FileReaders,
    ) -> Result<(), ExternalFileError>;

    fn write_whole_file(
        &self,
        path: &Path,
        text: &SecretValue,
        readers: FileReaders,
    ) -> Result<(), ExternalFileError> {
        self.write_whole_bytes(path, text.expose().as_bytes(), readers)
    }
}
