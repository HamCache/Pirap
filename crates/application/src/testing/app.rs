use std::collections::{BTreeMap, BTreeSet};
use std::sync::Mutex;

use pirap_domain::{ContentHash, Settings, WorkspaceRoot};

use super::lock;
use crate::ports::{AppStore, AppStoreError};

#[derive(Default)]
pub struct MemoryApp {
    settings: Mutex<Settings>,
    not_secret: Mutex<BTreeMap<WorkspaceRoot, BTreeSet<ContentHash>>>,
}

impl MemoryApp {
    pub fn with(settings: Settings) -> Self {
        Self {
            settings: Mutex::new(settings),
            not_secret: Mutex::default(),
        }
    }
}

impl AppStore for MemoryApp {
    fn load_settings(&self) -> Result<Settings, AppStoreError> {
        Ok(lock(&self.settings).clone())
    }

    fn save_settings(&self, settings: &Settings) -> Result<(), AppStoreError> {
        *lock(&self.settings) = settings.clone();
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
        lock(&self.not_secret)
            .entry(workspace.clone())
            .or_default()
            .insert(value);
        Ok(())
    }
}
