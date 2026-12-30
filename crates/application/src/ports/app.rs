use std::collections::BTreeSet;
use std::path::PathBuf;

use pirap_domain::{ContentHash, Settings, WorkspaceRoot};

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum AppStoreError {
    #[error("the disk is full")]
    DiskFull,
    #[error("no permission for {0}")]
    Permission(PathBuf),
    #[error("{path}: {kind}")]
    Io {
        path: PathBuf,
        kind: std::io::ErrorKind,
    },
}

pub trait AppStore: Send + Sync {
    fn load_settings(&self) -> Result<Settings, AppStoreError>;

    fn save_settings(&self, settings: &Settings) -> Result<(), AppStoreError>;

    fn values_that_are_not_secret(
        &self,
        workspace: &WorkspaceRoot,
    ) -> Result<BTreeSet<ContentHash>, AppStoreError>;

    fn remember_not_secret(
        &self,
        workspace: &WorkspaceRoot,
        value: ContentHash,
    ) -> Result<(), AppStoreError>;
}
