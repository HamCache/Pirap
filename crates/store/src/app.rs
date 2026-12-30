use std::collections::BTreeSet;
use std::env;
use std::ffi::OsString;
use std::fs;
use std::io;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use pirap_application::ports::{AppStore, AppStoreError, SettingsProblem};
use pirap_domain::{ContentHash, FormatVersion, Settings, WorkspaceRoot};
use serde::{Deserialize, Serialize};

use crate::disk::{Disk, RealDisk, app_error, if_present};
use crate::lock::FileLock;
use crate::replace::{Readers, Replacer, create_private_directory};
use crate::yaml::{self, NotReadable};

const SETTINGS: &str = "settings.yaml";
const WORKSPACES: &str = "workspaces";
const NOT_SECRET: &str = "not-secret.yaml";

#[derive(Debug)]
pub struct AppFolder {
    path: PathBuf,
    replacer: Replacer,
}

#[derive(Serialize)]
struct SettingsFile<'a> {
    pirap: FormatVersion,
    #[serde(flatten)]
    settings: &'a Settings,
}

#[derive(Deserialize)]
struct FormatLine {
    #[serde(default)]
    pirap: Option<FormatVersion>,
}

#[derive(Default, Serialize, Deserialize)]
struct NotSecretFile {
    #[serde(default)]
    pirap: Option<FormatVersion>,
    #[serde(default)]
    workspace: PathBuf,
    #[serde(default)]
    values: BTreeSet<ContentHash>,
}

impl AppFolder {
    pub const VARIABLE: &str = "PIRAP_DATA_DIR";

    pub fn at(path: impl Into<PathBuf>) -> Self {
        Self::on_disk(path, Arc::new(RealDisk))
    }

    pub fn on_disk(path: impl Into<PathBuf>, disk: Arc<dyn Disk>) -> Self {
        let path = path.into();
        Self {
            replacer: Replacer::new(disk, path.join("tmp")),
            path,
        }
    }

    pub fn default_path() -> Option<PathBuf> {
        chosen_path(env::var_os(Self::VARIABLE), env::home_dir())
    }

    fn settings_file(&self) -> PathBuf {
        self.path.join(SETTINGS)
    }

    fn not_secret_file(&self, workspace: &WorkspaceRoot) -> PathBuf {
        let id = ContentHash::of(workspace.as_path().as_os_str().as_bytes());
        self.path
            .join(WORKSPACES)
            .join(id.to_string())
            .join(NOT_SECRET)
    }

    fn lock(&self) -> Result<FileLock, AppStoreError> {
        let path = self.path.join("app.lock");
        create_private_directory(&self.path)
            .and_then(|()| FileLock::exclusive(&path))
            .in_app(&path)
    }

    fn replace(&self, file: &Path, bytes: &[u8]) -> Result<(), AppStoreError> {
        self.replacer
            .remove_leftovers()
            .and_then(|()| self.replacer.replace(file, bytes, Readers::OnlyTheOwner))
            .in_app(file)
    }

    fn keep_aside(&self, file: &Path, bytes: &[u8]) -> Result<(), AppStoreError> {
        let copy = (1_u32..)
            .map(|number| file.with_extension(format!("unreadable-{number}.yaml")))
            .find(|copy| fs::symlink_metadata(copy).is_err());
        copy.map_or(Ok(()), |copy| self.replace(&copy, bytes))
    }
}

fn chosen_path(variable: Option<OsString>, home: Option<PathBuf>) -> Option<PathBuf> {
    match variable.filter(|value| !value.is_empty()) {
        Some(chosen) => std::path::absolute(chosen).ok(),
        None => home.map(|home| home.join("Library/Application Support/Pirap")),
    }
}

trait InApp<T> {
    fn in_app(self, path: &Path) -> Result<T, AppStoreError>;
}

impl<T> InApp<T> for io::Result<T> {
    fn in_app(self, path: &Path) -> Result<T, AppStoreError> {
        self.map_err(|error| app_error(path, error.kind()))
    }
}

impl From<NotReadable> for SettingsProblem {
    fn from(error: NotReadable) -> Self {
        Self::Unreadable { line: error.line }
    }
}

fn parsed(bytes: &[u8]) -> Result<Settings, SettingsProblem> {
    let text = yaml::text(bytes)?;
    let line: FormatLine = yaml::read(text)?;
    if let Some(needed) = line.pirap.filter(|format| !format.is_readable()) {
        return Err(SettingsProblem::NewerFormat { needed });
    }
    let mut settings: Settings = yaml::read(text)?;
    settings.extra.shift_remove(FormatVersion::KEY);
    settings.history = settings.history.clamped();
    Ok(settings)
}

impl AppStore for AppFolder {
    fn load_settings(&self) -> Result<Settings, AppStoreError> {
        let file = self.settings_file();
        let bytes = if_present(fs::read(&file)).in_app(&file)?;
        Ok(bytes
            .and_then(|bytes| parsed(&bytes).ok())
            .unwrap_or_default())
    }

    fn settings_problem(&self) -> Result<Option<SettingsProblem>, AppStoreError> {
        let file = self.settings_file();
        let bytes = if_present(fs::read(&file)).in_app(&file)?;
        Ok(bytes.and_then(|bytes| parsed(&bytes).err()))
    }

    fn save_settings(&self, settings: &Settings) -> Result<(), AppStoreError> {
        let _alone = self.lock()?;
        let file = self.settings_file();
        if let Some(before) = if_present(fs::read(&file)).in_app(&file)?
            && parsed(&before).is_err()
        {
            self.keep_aside(&file, &before)?;
        }
        let text = yaml::write(&SettingsFile {
            pirap: FormatVersion::CURRENT,
            settings,
        })
        .map_err(|_| app_error(&file, io::ErrorKind::InvalidInput))?;
        self.replace(&file, text.as_bytes())
    }

    fn values_that_are_not_secret(
        &self,
        workspace: &WorkspaceRoot,
    ) -> Result<BTreeSet<ContentHash>, AppStoreError> {
        let file = self.not_secret_file(workspace);
        let bytes = if_present(fs::read(&file))
            .in_app(&file)?
            .unwrap_or_default();
        let read = yaml::text(&bytes).and_then(yaml::read::<NotSecretFile>);
        Ok(read.map(|read| read.values).unwrap_or_default())
    }

    fn remember_not_secret(
        &self,
        workspace: &WorkspaceRoot,
        value: ContentHash,
    ) -> Result<(), AppStoreError> {
        let _alone = self.lock()?;
        let mut values = self.values_that_are_not_secret(workspace)?;
        if !values.insert(value) {
            return Ok(());
        }
        let file = self.not_secret_file(workspace);
        if let Some(folder) = file.parent() {
            create_private_directory(folder).in_app(folder)?;
        }
        let text = yaml::write(&NotSecretFile {
            pirap: Some(FormatVersion::CURRENT),
            workspace: workspace.as_path().to_owned(),
            values,
        })
        .map_err(|_| app_error(&file, io::ErrorKind::InvalidInput))?;
        self.replace(&file, text.as_bytes())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_environment_variable_moves_the_app_folder() {
        let home = Some(PathBuf::from("/Users/me"));
        let usual = Some(PathBuf::from("/Users/me/Library/Application Support/Pirap"));
        assert_eq!(chosen_path(None, home.clone()), usual);
        assert_eq!(chosen_path(Some(OsString::new()), home.clone()), usual);
        assert_eq!(
            chosen_path(Some("/tmp/x".into()), home),
            Some(PathBuf::from("/tmp/x"))
        );
        assert_eq!(chosen_path(None, None), None);
    }
}
