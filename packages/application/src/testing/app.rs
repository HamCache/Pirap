use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::Mutex;

use pirap_domain::{ContentHash, DocPath, FormatVersion, Settings, WorkspaceRoot};

use super::lock;
use crate::ports::{AppStore, AppStoreError, PageAnswer, PageHost, PageScript, SettingsProblem};

#[derive(Default)]
pub struct MemoryApp {
    settings: Mutex<Settings>,
    problem: Mutex<Option<SettingsProblem>>,
    refuses_writes: Mutex<bool>,
    refuses_answers: Mutex<Option<AppStoreError>>,
    not_secret: Mutex<BTreeMap<WorkspaceRoot, BTreeSet<ContentHash>>>,
    sources: Mutex<BTreeMap<WorkspaceRoot, BTreeSet<ContentHash>>>,
    deliveries: Mutex<BTreeMap<WorkspaceRoot, BTreeSet<ContentHash>>>,
    files: Mutex<BTreeMap<WorkspaceRoot, BTreeSet<ContentHash>>>,
    with_the_vault: Mutex<BTreeMap<WorkspaceRoot, BTreeSet<DocPath>>>,
    pages: Mutex<BTreeMap<WorkspaceRoot, BTreeSet<PageAnswer>>>,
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
        *lock(&self.problem) = Some(SettingsProblem::Unreadable { line: None });
    }

    pub fn put_settings_of_a_newer_app(&self, needed: FormatVersion) {
        *lock(&self.problem) = Some(SettingsProblem::NewerFormat { needed });
    }

    fn check_settings(&self) -> Result<(), AppStoreError> {
        lock(&self.problem).map_or(Ok(()), |problem| {
            Err(AppStoreError::BrokenSettings {
                path: PathBuf::from("settings.yaml"),
                problem,
            })
        })
    }
}

impl AppStore for MemoryApp {
    fn load_settings(&self) -> Result<Settings, AppStoreError> {
        self.check_settings()?;
        Ok(lock(&self.settings).clone())
    }

    fn save_settings(&self, settings: &Settings) -> Result<(), AppStoreError> {
        if *lock(&self.refuses_writes) {
            return Err(AppStoreError::Permission(PathBuf::from("settings.yaml")));
        }
        if let Err(error) = self.check_settings()
            && error.is_newer_format()
        {
            return Err(error);
        }
        *lock(&self.settings) = settings.clone();
        *lock(&self.problem) = None;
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

    fn known_deliveries(
        &self,
        workspace: &WorkspaceRoot,
    ) -> Result<BTreeSet<ContentHash>, AppStoreError> {
        Ok(lock(&self.deliveries)
            .get(workspace)
            .cloned()
            .unwrap_or_default())
    }

    fn remember_delivery(
        &self,
        workspace: &WorkspaceRoot,
        delivery: ContentHash,
    ) -> Result<(), AppStoreError> {
        self.check_answers()?;
        lock(&self.deliveries)
            .entry(workspace.clone())
            .or_default()
            .insert(delivery);
        Ok(())
    }

    fn forget_delivery(
        &self,
        workspace: &WorkspaceRoot,
        delivery: ContentHash,
    ) -> Result<(), AppStoreError> {
        self.check_answers()?;
        if let Some(known) = lock(&self.deliveries).get_mut(workspace) {
            known.remove(&delivery);
        }
        Ok(())
    }

    fn chosen_files(
        &self,
        workspace: &WorkspaceRoot,
    ) -> Result<BTreeSet<ContentHash>, AppStoreError> {
        Ok(lock(&self.files)
            .get(workspace)
            .cloned()
            .unwrap_or_default())
    }

    fn choose_file(
        &self,
        workspace: &WorkspaceRoot,
        file: ContentHash,
    ) -> Result<(), AppStoreError> {
        self.check_answers()?;
        lock(&self.files)
            .entry(workspace.clone())
            .or_default()
            .insert(file);
        Ok(())
    }

    fn collections_with_the_vault(
        &self,
        workspace: &WorkspaceRoot,
    ) -> Result<BTreeSet<DocPath>, AppStoreError> {
        let allowed = lock(&self.with_the_vault).get(workspace).cloned();
        Ok(allowed.unwrap_or_default())
    }

    fn allow_the_vault(
        &self,
        workspace: &WorkspaceRoot,
        collection: &DocPath,
    ) -> Result<(), AppStoreError> {
        self.check_answers()?;
        let mut allowed = lock(&self.with_the_vault);
        let allowed = allowed.entry(workspace.clone()).or_default();
        allowed.insert(collection.clone());
        Ok(())
    }

    fn forbid_the_vault(
        &self,
        workspace: &WorkspaceRoot,
        collection: &DocPath,
    ) -> Result<(), AppStoreError> {
        self.check_answers()?;
        if let Some(allowed) = lock(&self.with_the_vault).get_mut(workspace) {
            allowed.remove(collection);
        }
        Ok(())
    }

    fn page_answers(
        &self,
        workspace: &WorkspaceRoot,
    ) -> Result<BTreeSet<PageAnswer>, AppStoreError> {
        let answers = lock(&self.pages).get(workspace).cloned();
        Ok(answers.unwrap_or_default())
    }

    fn answer_for_a_page(
        &self,
        workspace: &WorkspaceRoot,
        answer: PageAnswer,
    ) -> Result<(), AppStoreError> {
        self.check_answers()?;
        answer.join(lock(&self.pages).entry(workspace.clone()).or_default());
        Ok(())
    }

    fn take_back_a_page_answer(
        &self,
        workspace: &WorkspaceRoot,
        script: &PageScript,
        host: &PageHost,
    ) -> Result<(), AppStoreError> {
        self.check_answers()?;
        if let Some(answers) = lock(&self.pages).get_mut(workspace) {
            answers.retain(|kept| !kept.is_for(script, host));
        }
        Ok(())
    }
}
