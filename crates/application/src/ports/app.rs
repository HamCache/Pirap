use std::collections::BTreeSet;
use std::path::PathBuf;

use pirap_domain::{ContentHash, FormatVersion, Settings, WorkspaceRoot};

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum AppStoreError {
    #[error("{path}: {problem}")]
    BrokenSettings {
        path: PathBuf,
        problem: SettingsProblem,
    },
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum SettingsProblem {
    #[error("the settings cannot be read")]
    Unreadable { line: Option<usize> },
    #[error("the settings need a newer format")]
    NewerFormat { needed: FormatVersion },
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

    fn confirmed_sources(
        &self,
        workspace: &WorkspaceRoot,
    ) -> Result<BTreeSet<ContentHash>, AppStoreError>;

    fn confirm_source(
        &self,
        workspace: &WorkspaceRoot,
        source: ContentHash,
    ) -> Result<(), AppStoreError>;
}
