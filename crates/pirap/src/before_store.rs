use std::collections::BTreeSet;
use std::io::ErrorKind;
use std::path::PathBuf;
use std::sync::{Mutex, PoisonError};

use pirap_application::ports::{
    AppStore, AppStoreError, Inspection, OpenWorkspace, StoreError, Workspaces,
};
use pirap_domain::{ContentHash, Settings, WorkspaceRoot};

pub fn data_folder() -> PathBuf {
    std::env::var_os("PIRAP_DATA_DIR")
        .filter(|chosen| !chosen.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::home_dir().map(|home| home.join("Library/Application Support/Pirap")))
        .unwrap_or_default()
}

#[derive(Default)]
pub struct SettingsInMemory(Mutex<Settings>);

impl AppStore for SettingsInMemory {
    fn load_settings(&self) -> Result<Settings, AppStoreError> {
        Ok(self
            .0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone())
    }

    fn save_settings(&self, settings: &Settings) -> Result<(), AppStoreError> {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = settings.clone();
        Ok(())
    }

    fn values_that_are_not_secret(
        &self,
        _: &WorkspaceRoot,
    ) -> Result<BTreeSet<ContentHash>, AppStoreError> {
        Ok(BTreeSet::new())
    }

    fn remember_not_secret(&self, _: &WorkspaceRoot, _: ContentHash) -> Result<(), AppStoreError> {
        Ok(())
    }
}

pub struct NoWorkspaces;

fn not_built(root: &WorkspaceRoot) -> StoreError {
    StoreError::Io {
        path: root.as_path().to_owned(),
        kind: ErrorKind::Unsupported,
    }
}

impl Workspaces for NoWorkspaces {
    fn inspect(&self, root: &WorkspaceRoot) -> Result<Inspection, StoreError> {
        Err(not_built(root))
    }

    fn open(&self, root: &WorkspaceRoot) -> Result<OpenWorkspace, StoreError> {
        Err(not_built(root))
    }
}
