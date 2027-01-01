use std::collections::BTreeSet;
use std::env;
use std::ffi::OsString;
use std::fs;
use std::io;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use pirap_application::ports::{
    AppStore, AppStoreError, FileReaders, PageAnswer, PageHost, PageScript, SettingsProblem,
    SettingsUpdate,
};
use pirap_domain::{ContentHash, DocPath, FormatVersion, Settings, WorkspaceRoot};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::disk::{Disk, RealDisk, app_error, if_present};
use crate::format::version_of;
use crate::lock::FileLock;
use crate::regular_file::Links;
use crate::replace::{Replacer, create_private_directory};
use crate::yaml::{self, NotReadable};

const SETTINGS: &str = "settings.yaml";
const WORKSPACES: &str = "workspaces";
const NOT_SECRET: &str = "not-secret.yaml";
const CONFIRMED_SOURCES: &str = "confirmed-sources.yaml";
const DELIVERIES: &str = "known-hosts.yaml";
const CHOSEN_FILES: &str = "chosen-files.yaml";
const COLLECTIONS_WITH_THE_VAULT: &str = "collections-with-the-vault.yaml";
const HOSTS_OF_PAGES: &str = "hosts-of-pages.yaml";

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

#[derive(Serialize, Deserialize)]
#[serde(bound(deserialize = "T: Ord + DeserializeOwned"))]
struct AnswersFile<T> {
    #[serde(default)]
    pirap: Option<FormatVersion>,
    #[serde(default)]
    workspace: PathBuf,
    #[serde(default)]
    values: BTreeSet<T>,
}

impl AppFolder {
    pub const VARIABLE: &str = "PIRAP_DATA_DIR";

    pub fn at(path: impl Into<PathBuf>) -> Self {
        Self::on_disk(path, Arc::new(RealDisk))
    }

    pub fn on_disk(path: impl Into<PathBuf>, disk: Arc<dyn Disk>) -> Self {
        let path = path.into();
        Self {
            replacer: Replacer::new(disk, path.join("tmp"), Links::Follow),
            path,
        }
    }

    pub fn default_path() -> Option<PathBuf> {
        chosen_path(env::var_os(Self::VARIABLE), env::home_dir())
    }

    pub(crate) fn path(&self) -> &Path {
        &self.path
    }

    fn settings_file(&self) -> PathBuf {
        self.path.join(SETTINGS)
    }

    fn answers_file(&self, workspace: &WorkspaceRoot, name: &str) -> PathBuf {
        let id = ContentHash::of(workspace.as_path().as_os_str().as_bytes());
        self.path.join(WORKSPACES).join(id.to_string()).join(name)
    }

    fn answers<T: Ord + DeserializeOwned>(
        &self,
        workspace: &WorkspaceRoot,
        name: &str,
    ) -> Result<BTreeSet<T>, AppStoreError> {
        let file = self.answers_file(workspace, name);
        let bytes = if_present(fs::read(&file)).in_app(&file)?;
        let read = |bytes: Vec<u8>| {
            let read = yaml::text(&bytes).and_then(yaml::read::<AnswersFile<T>>);
            read.map(|file| file.values).ok()
        };
        Ok(bytes.and_then(read).unwrap_or_default())
    }

    fn remember_answer<T: Ord + Serialize + DeserializeOwned>(
        &self,
        workspace: &WorkspaceRoot,
        name: &str,
        value: T,
    ) -> Result<(), AppStoreError> {
        self.change_answers(workspace, name, |values| values.insert(value))
    }

    fn change_answers<T: Ord + Serialize + DeserializeOwned>(
        &self,
        workspace: &WorkspaceRoot,
        name: &str,
        change: impl FnOnce(&mut BTreeSet<T>) -> bool,
    ) -> Result<(), AppStoreError> {
        let _alone = self.lock()?;
        let file = self.answers_file(workspace, name);
        let before = if_present(fs::read(&file)).in_app(&file)?;
        let mut values = match before.as_deref().map(readable::<AnswersFile<T>>) {
            Some(Ok(file)) => file.values,
            Some(Err(problem @ SettingsProblem::NewerFormat { .. })) => {
                return Err(AppStoreError::BrokenSettings {
                    path: file,
                    problem,
                });
            }
            Some(Err(SettingsProblem::Unreadable { .. })) => {
                self.keep_aside(&file, before.as_deref().unwrap_or_default())?;
                BTreeSet::new()
            }
            None => BTreeSet::new(),
        };
        if !change(&mut values) {
            return Ok(());
        }
        if let Some(folder) = file.parent() {
            create_private_directory(folder).in_app(folder)?;
        }
        let text = yaml::write(&AnswersFile {
            pirap: Some(FormatVersion::CURRENT),
            workspace: workspace.as_path().to_owned(),
            values,
        })
        .map_err(|_| app_error(&file, io::ErrorKind::InvalidInput))?;
        self.replace(&file, text.as_bytes())
    }

    pub(crate) fn lock(&self) -> Result<FileLock, AppStoreError> {
        let path = self.path.join("app.lock");
        create_private_directory(&self.path)
            .and_then(|()| FileLock::exclusive(&path, Links::Follow))
            .in_app(&path)
    }

    pub(crate) fn replace(&self, file: &Path, bytes: &[u8]) -> Result<(), AppStoreError> {
        self.replacer
            .remove_leftovers()
            .and_then(|()| {
                self.replacer
                    .replace(file, bytes, FileReaders::OnlyTheOwner)
            })
            .in_app(file)
    }

    fn write_settings(&self, settings: &Settings, _alone: &FileLock) -> Result<(), AppStoreError> {
        let file = self.settings_file();
        if let Some(before) = if_present(fs::read(&file)).in_app(&file)? {
            match parsed(&before) {
                Ok(_) => {}
                Err(SettingsProblem::Unreadable { .. }) => self.keep_aside(&file, &before)?,
                Err(problem @ SettingsProblem::NewerFormat { .. }) => {
                    return Err(AppStoreError::BrokenSettings {
                        path: file,
                        problem,
                    });
                }
            }
        }
        let text = yaml::write(&SettingsFile {
            pirap: FormatVersion::CURRENT,
            settings,
        })
        .map_err(|_| app_error(&file, io::ErrorKind::InvalidInput))?;
        self.replace(&file, text.as_bytes())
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

pub(crate) trait InApp<T> {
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

fn readable<T: DeserializeOwned>(bytes: &[u8]) -> Result<T, SettingsProblem> {
    let text = yaml::text(bytes)?;
    let needed = version_of(text)?;
    if !needed.is_readable() {
        return Err(SettingsProblem::NewerFormat { needed });
    }
    Ok(yaml::read(text)?)
}

fn parsed(bytes: &[u8]) -> Result<Settings, SettingsProblem> {
    let mut settings: Settings = readable(bytes)?;
    settings.extra.shift_remove(FormatVersion::KEY);
    settings.history = settings.history.clamped();
    Ok(settings)
}

impl AppStore for AppFolder {
    fn load_settings(&self) -> Result<Settings, AppStoreError> {
        let file = self.settings_file();
        match if_present(fs::read(&file)).in_app(&file)? {
            Some(bytes) => parsed(&bytes).map_err(|problem| AppStoreError::BrokenSettings {
                path: file,
                problem,
            }),
            None => Ok(Settings::default()),
        }
    }

    fn save_settings(&self, settings: &Settings) -> Result<(), AppStoreError> {
        let alone = self.lock()?;
        self.write_settings(settings, &alone)
    }

    fn update_settings(&self, change: SettingsUpdate<'_>) -> Result<Settings, AppStoreError> {
        let alone = self.lock()?;
        let before = match self.load_settings() {
            Ok(settings) => Some(settings),
            Err(AppStoreError::BrokenSettings {
                problem: SettingsProblem::Unreadable { .. },
                ..
            }) => None,
            Err(error) => return Err(error),
        };
        let after = change(before);
        self.write_settings(&after, &alone)?;
        Ok(after)
    }

    fn values_that_are_not_secret(
        &self,
        workspace: &WorkspaceRoot,
    ) -> Result<BTreeSet<ContentHash>, AppStoreError> {
        self.answers(workspace, NOT_SECRET)
    }

    fn remember_not_secret(
        &self,
        workspace: &WorkspaceRoot,
        value: ContentHash,
    ) -> Result<(), AppStoreError> {
        self.remember_answer(workspace, NOT_SECRET, value)
    }

    fn confirmed_sources(
        &self,
        workspace: &WorkspaceRoot,
    ) -> Result<BTreeSet<ContentHash>, AppStoreError> {
        self.answers(workspace, CONFIRMED_SOURCES)
    }

    fn confirm_source(
        &self,
        workspace: &WorkspaceRoot,
        source: ContentHash,
    ) -> Result<(), AppStoreError> {
        self.remember_answer(workspace, CONFIRMED_SOURCES, source)
    }

    fn known_deliveries(
        &self,
        workspace: &WorkspaceRoot,
    ) -> Result<BTreeSet<ContentHash>, AppStoreError> {
        self.answers(workspace, DELIVERIES)
    }

    fn remember_delivery(
        &self,
        workspace: &WorkspaceRoot,
        delivery: ContentHash,
    ) -> Result<(), AppStoreError> {
        self.remember_answer(workspace, DELIVERIES, delivery)
    }

    fn forget_delivery(
        &self,
        workspace: &WorkspaceRoot,
        delivery: ContentHash,
    ) -> Result<(), AppStoreError> {
        self.change_answers(
            workspace,
            DELIVERIES,
            |known: &mut BTreeSet<ContentHash>| known.remove(&delivery),
        )
    }

    fn chosen_files(
        &self,
        workspace: &WorkspaceRoot,
    ) -> Result<BTreeSet<ContentHash>, AppStoreError> {
        self.answers(workspace, CHOSEN_FILES)
    }

    fn choose_file(
        &self,
        workspace: &WorkspaceRoot,
        file: ContentHash,
    ) -> Result<(), AppStoreError> {
        self.remember_answer(workspace, CHOSEN_FILES, file)
    }

    fn collections_with_the_vault(
        &self,
        workspace: &WorkspaceRoot,
    ) -> Result<BTreeSet<DocPath>, AppStoreError> {
        self.answers(workspace, COLLECTIONS_WITH_THE_VAULT)
    }

    fn allow_the_vault(
        &self,
        workspace: &WorkspaceRoot,
        collection: &DocPath,
    ) -> Result<(), AppStoreError> {
        self.remember_answer(workspace, COLLECTIONS_WITH_THE_VAULT, collection.clone())
    }

    fn forbid_the_vault(
        &self,
        workspace: &WorkspaceRoot,
        collection: &DocPath,
    ) -> Result<(), AppStoreError> {
        self.change_answers(
            workspace,
            COLLECTIONS_WITH_THE_VAULT,
            |allowed: &mut BTreeSet<DocPath>| allowed.remove(collection),
        )
    }

    fn page_answers(
        &self,
        workspace: &WorkspaceRoot,
    ) -> Result<BTreeSet<PageAnswer>, AppStoreError> {
        self.answers(workspace, HOSTS_OF_PAGES)
    }

    fn answer_for_a_page(
        &self,
        workspace: &WorkspaceRoot,
        answer: PageAnswer,
    ) -> Result<(), AppStoreError> {
        self.change_answers(workspace, HOSTS_OF_PAGES, |answers| answer.join(answers))
    }

    fn take_back_a_page_answer(
        &self,
        workspace: &WorkspaceRoot,
        script: &PageScript,
        host: &PageHost,
    ) -> Result<(), AppStoreError> {
        self.change_answers(
            workspace,
            HOSTS_OF_PAGES,
            |answers: &mut BTreeSet<PageAnswer>| {
                let before = answers.len();
                answers.retain(|kept| !kept.is_for(script, host));
                answers.len() != before
            },
        )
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
