use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::Mutex;

use pirap_domain::{ContentHash, Settings, WorkspaceRoot};

use super::lock;
use crate::ports::{AppStore, AppStoreError, SettingsProblem};

#[derive(Default)]
pub struct MemoryApp {
    settings: Mutex<Settings>,
    is_broken: Mutex<bool>,
    refuses_writes: Mutex<bool>,
    refuses_answers: Mutex<Option<AppStoreError>>,
    not_secret: Mutex<BTreeMap<WorkspaceRoot, BTreeSet<ContentHash>>>,
    sources: Mutex<BTreeMap<WorkspaceRoot, BTreeSet<ContentHash>>>,
}

impl MemoryApp {
    pub fn with(settings: Settings) -> Self {
        Self {
            settings: Mutex::new(settings),
            ..Self::default()
        }
    }

    pub fn refuse_writes(&self, refuses: bool) {
        *lock(&self.refuses_writes) = refuses;
    }

    pub fn refuse_answers(&self, error: Option<AppStoreError>) {
        *lock(&self.refuses_answers) = error;
    }

    fn check_answers(&self) -> Result<(), AppStoreError> {
        lock(&self.refuses_answers).clone().map_or(Ok(()), Err)
    }

    pub fn break_the_settings(&self) {
        *lock(&self.is_broken) = true;
    }
}

impl AppStore for MemoryApp {
    fn load_settings(&self) -> Result<Settings, AppStoreError> {
        if *lock(&self.is_broken) {
            return Err(AppStoreError::BrokenSettings {
                path: PathBuf::from("settings.yaml"),
                problem: SettingsProblem::Unreadable { line: None },
            });
        }
        Ok(lock(&self.settings).clone())
    }

    fn save_settings(&self, settings: &Settings) -> Result<(), AppStoreError> {
        if *lock(&self.refuses_writes) {
            return Err(AppStoreError::Permission(PathBuf::from("settings.yaml")));
        }
        *lock(&self.settings) = settings.clone();
        *lock(&self.is_broken) = false;
        Ok(())
    }

    fn values_that_are_not_secret(
        &self,
        workspace: &WorkspaceRoot,
    ) -> Result<BTreeSet<ContentHash>, AppStoreError> {
        Ok(lock(&self.not_secret)
            .get(workspace)
            .cloned()
            .unwrap_or_default())
    }

    fn remember_not_secret(
        &self,
        workspace: &WorkspaceRoot,
        value: ContentHash,
    ) -> Result<(), AppStoreError> {
        self.check_answers()?;
        lock(&self.not_secret)
            .entry(workspace.clone())
            .or_default()
            .insert(value);
        Ok(())
    }

    fn confirmed_sources(
        &self,
        workspace: &WorkspaceRoot,
    ) -> Result<BTreeSet<ContentHash>, AppStoreError> {
        Ok(lock(&self.sources)
            .get(workspace)
            .cloned()
            .unwrap_or_default())
    }

    fn confirm_source(
        &self,
        workspace: &WorkspaceRoot,
        source: ContentHash,
    ) -> Result<(), AppStoreError> {
        self.check_answers()?;
        lock(&self.sources)
            .entry(workspace.clone())
            .or_default()
            .insert(source);
        Ok(())
    }
}
