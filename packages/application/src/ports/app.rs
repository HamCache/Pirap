use std::collections::BTreeSet;
use std::path::PathBuf;

use pirap_domain::{ContentHash, DocPath, FormatVersion, Settings, WorkspaceRoot};

use super::{PageAnswer, PageHost, PageScript};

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

impl AppStoreError {
    pub fn is_newer_format(&self) -> bool {
        matches!(
            self,
            Self::BrokenSettings {
                problem: SettingsProblem::NewerFormat { .. },
                ..
            }
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum SettingsProblem {
    #[error("the settings cannot be read")]
    Unreadable { line: Option<usize> },
    #[error("the settings need a newer format")]
    NewerFormat { needed: FormatVersion },
}

pub type SettingsUpdate<'a> = &'a dyn Fn(Option<Settings>) -> Settings;

pub trait AppStore: Send + Sync {
    fn load_settings(&self) -> Result<Settings, AppStoreError>;

    fn save_settings(&self, settings: &Settings) -> Result<(), AppStoreError>;

    fn update_settings(&self, change: SettingsUpdate<'_>) -> Result<Settings, AppStoreError> {
        let before = match self.load_settings() {
            Ok(settings) => Some(settings),
            Err(AppStoreError::BrokenSettings {
                problem: SettingsProblem::Unreadable { .. },
                ..
            }) => None,
            Err(error) => return Err(error),
        };
        let after = change(before);
        self.save_settings(&after)?;
        Ok(after)
    }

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

    fn known_deliveries(
        &self,
        workspace: &WorkspaceRoot,
    ) -> Result<BTreeSet<ContentHash>, AppStoreError>;

    fn remember_delivery(
        &self,
        workspace: &WorkspaceRoot,
        delivery: ContentHash,
    ) -> Result<(), AppStoreError>;

    fn forget_delivery(
        &self,
        workspace: &WorkspaceRoot,
        delivery: ContentHash,
    ) -> Result<(), AppStoreError>;

    fn chosen_files(
        &self,
        workspace: &WorkspaceRoot,
    ) -> Result<BTreeSet<ContentHash>, AppStoreError>;

    fn choose_file(
        &self,
        workspace: &WorkspaceRoot,
        file: ContentHash,
    ) -> Result<(), AppStoreError>;

    fn collections_with_the_vault(
        &self,
        workspace: &WorkspaceRoot,
    ) -> Result<BTreeSet<DocPath>, AppStoreError>;

    fn allow_the_vault(
        &self,
        workspace: &WorkspaceRoot,
        collection: &DocPath,
    ) -> Result<(), AppStoreError>;

    fn forbid_the_vault(
        &self,
        workspace: &WorkspaceRoot,
        collection: &DocPath,
    ) -> Result<(), AppStoreError>;

    fn page_answers(
        &self,
        workspace: &WorkspaceRoot,
    ) -> Result<BTreeSet<PageAnswer>, AppStoreError>;

    fn answer_for_a_page(
        &self,
        workspace: &WorkspaceRoot,
        answer: PageAnswer,
    ) -> Result<(), AppStoreError>;

    fn take_back_a_page_answer(
        &self,
        workspace: &WorkspaceRoot,
        script: &PageScript,
        host: &PageHost,
    ) -> Result<(), AppStoreError>;
}
