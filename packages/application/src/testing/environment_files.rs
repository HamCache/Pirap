use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use pirap_domain::env_file::{
    BrokenReason, ExportFormat, ExportRow, ExportedFile, ImportError, ImportWarning, ImportedFile,
    ImportedGroup, ImportedVariable, LeftOut, LeftOutReason, SecretsInExport, WarningReason,
};
use pirap_domain::{ImportKind, SecretValue, VarName, WorkspaceRoot};

use super::lock;
use crate::ports::{EnvironmentFiles, ExternalFileError, ExternalFiles, FileReaders};

#[derive(Default)]
pub struct MemoryFiles {
    files: Mutex<BTreeMap<PathBuf, String>>,
    links: Mutex<BTreeMap<PathBuf, PathBuf>>,
    last_readers: Mutex<Option<FileReaders>>,
    fail_next: Mutex<Option<ExternalFileError>>,
    read: Mutex<Vec<PathBuf>>,
    saved: Mutex<BTreeMap<PathBuf, Vec<u8>>>,
    before_each_look: Mutex<Option<Watch>>,
}

type Watch = Arc<dyn Fn() + Send + Sync>;

impl MemoryFiles {
    pub fn before_each_look(&self, watch: impl Fn() + Send + Sync + 'static) {
        *lock(&self.before_each_look) = Some(Arc::new(watch));
    }

    pub fn put(&self, path: impl Into<PathBuf>, text: impl Into<String>) {
        lock(&self.files).insert(path.into(), text.into());
    }

    pub fn link(&self, from: impl Into<PathBuf>, to: impl Into<PathBuf>) {
        lock(&self.links).insert(from.into(), to.into());
    }

    pub fn remove(&self, path: &Path) {
        lock(&self.files).remove(path);
    }

    pub fn text(&self, path: &Path) -> Option<String> {
        lock(&self.files).get(path).cloned()
    }

    pub fn reads_of(&self, path: &Path) -> usize {
        let read = lock(&self.read);
        read.iter().filter(|read| *read == path).count()
    }

    pub fn bytes_saved_at(&self, path: &Path) -> Option<Vec<u8>> {
        lock(&self.saved).get(path).cloned()
    }

    pub fn last_readers(&self) -> Option<FileReaders> {
        *lock(&self.last_readers)
    }

    pub fn fail_next(&self, error: ExternalFileError) {
        *lock(&self.fail_next) = Some(error);
    }

    fn take_failure(&self) -> Result<(), ExternalFileError> {
        lock(&self.fail_next).take().map_or(Ok(()), Err)
    }
}

impl ExternalFiles for MemoryFiles {
    fn read_text(
        &self,
        path: &Path,
        _workspace: &WorkspaceRoot,
    ) -> Result<SecretValue, ExternalFileError> {
        lock(&self.read).push(path.to_owned());
        self.take_failure()?;
        self.text(path)
            .map(SecretValue::new)
            .ok_or_else(|| ExternalFileError::NotFound(path.to_owned()))
    }

    fn real_file(&self, path: &Path) -> Result<PathBuf, ExternalFileError> {
        let watch = lock(&self.before_each_look).clone();
        if let Some(watch) = watch {
            watch();
        }
        self.take_failure()?;
        let target = lock(&self.links).get(path).cloned();
        let real = target.unwrap_or_else(|| path.to_owned());
        if self.text(&real).is_some() {
            Ok(real)
        } else {
            Err(ExternalFileError::NotFound(path.to_owned()))
        }
    }

    fn write_whole_bytes(
        &self,
        path: &Path,
        bytes: &[u8],
        readers: FileReaders,
    ) -> Result<(), ExternalFileError> {
        self.take_failure()?;
        *lock(&self.last_readers) = Some(readers);
        lock(&self.saved).insert(path.to_owned(), bytes.to_vec());
        if let Ok(text) = std::str::from_utf8(bytes) {
            self.put(path, text);
        }
        Ok(())
    }
}

#[derive(Default)]
pub struct LineCodec;

impl EnvironmentFiles for LineCodec {
    fn kind_of(&self, _path: &Path) -> Option<ImportKind> {
        Some(ImportKind::Dotenv)
    }

    fn import(
        &self,
        kind: &ImportKind,
        _path: &Path,
        text: &str,
    ) -> Result<ImportedFile, ImportError> {
        let mut groups: Vec<ImportedGroup> = Vec::new();
        let mut warnings = Vec::new();
        for (index, text) in text.lines().enumerate() {
            let line = index + 1;
            if let Some(title) = text.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
                groups.push(ImportedGroup {
                    title: Some(title.to_owned()),
                    variables: Vec::new(),
                });
                continue;
            }
            let broken = || ImportError::Broken {
                line,
                column: 1,
                reason: BrokenReason::NotAnAssignment,
            };
            let (name, value) = text.split_once('=').ok_or_else(broken)?;
            let name = VarName::parse(name).map_err(|_| broken())?;
            if value.starts_with("$(") {
                warnings.push(ImportWarning {
                    line,
                    name: Some(name.clone()),
                    reason: WarningReason::CommandKeptAsText,
                });
            }
            if groups.is_empty() {
                groups.push(ImportedGroup {
                    title: None,
                    variables: Vec::new(),
                });
            }
            if let Some(group) = groups.last_mut() {
                group.variables.push(ImportedVariable {
                    name,
                    value: SecretValue::new(value),
                    line,
                });
            }
        }
        Ok(ImportedFile {
            kind: kind.clone(),
            groups,
            warnings,
        })
    }

    fn export(
        &self,
        _format: ExportFormat,
        _environment_name: &str,
        rows: &[ExportRow],
        secrets: SecretsInExport,
    ) -> ExportedFile {
        let (written, switched_off): (Vec<&ExportRow>, Vec<_>) =
            rows.iter().partition(|row| row.enabled);
        let lines = written
            .iter()
            .map(|row| format!("{}={}\n", row.name, row.text_in_file(secrets)));
        ExportedFile {
            text: SecretValue::new(lines.collect::<String>()),
            left_out: switched_off
                .into_iter()
                .map(|row| LeftOut {
                    name: row.name.clone(),
                    reason: LeftOutReason::SwitchedOff,
                })
                .collect(),
        }
    }
}
