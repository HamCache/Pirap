use std::collections::{BTreeMap, BTreeSet};
use std::path::{Component, Path, PathBuf};

use pirap_domain::env_file::{
    Change, ExportFormat, ExportRow, ExportedFile, ImportError, ImportRow, ImportWarning,
    ImportedFile, ImportedVariable, LeftOut, SecretsInExport, Sensitivity, export_rows,
    import_rows, source_changes,
};
use pirap_domain::lookup::LevelValues;
use pirap_domain::{
    Actor, ContentHash, DocPath, Document, Environment, Event, Extra, ImportKind, ImportSource,
    SecretMap, VarName,
};

use super::{Notice, SessionError, SourceView, State, WorkspaceSession};
use crate::ports::{ExternalFileError, FileReaders};
use crate::secret_finder::SecretFinder;
use crate::variables::{IncomingVariable, Sheet, hashes_of_secret_parts, merge};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SourceProblem {
    ExternalFile(ExternalFileError),
    Import(ImportError),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SourceState {
    Unconfirmed,
    UpToDate,
    Changed { variables: usize },
    Missing,
    Unreadable(SourceProblem),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportGroup {
    pub title: Option<String>,
    pub variables: usize,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ImportPreview {
    pub source: ImportSource,
    pub groups: Vec<ImportGroup>,
    pub rows: Vec<ImportRow>,
    pub gone: Vec<VarName>,
    pub warnings: Vec<ImportWarning>,
    hash: ContentHash,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChosenRow {
    pub name: VarName,
    pub is_secret: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ImportSummary {
    pub added: u32,
    pub changed: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExportPreview {
    pub title: String,
    pub rows: Vec<ExportRow>,
    pub left_out: Vec<LeftOut>,
}

impl ExportPreview {
    pub fn secrets(&self) -> usize {
        let is_hidden = |row: &&ExportRow| row.sensitivity != Sensitivity::Plain;
        self.rows.iter().filter(is_hidden).count()
    }
}

struct SourceText {
    hash: ContentHash,
    file: ImportedFile,
}

impl SourceText {
    fn variables(&self, group: Option<&str>) -> &[ImportedVariable] {
        let mut groups = self.file.groups.iter();
        groups
            .find(|found| found.title.as_deref() == group)
            .map_or(&[], |found| &found.variables)
    }
}

impl WorkspaceSession {
    pub fn kind_of_source(&self, file: &Path) -> Option<ImportKind> {
        self.app.codec.kind_of(file)
    }

    pub fn preview_import(
        &self,
        into: &DocPath,
        kind: &ImportKind,
        file: &Path,
        group: Option<&str>,
    ) -> Result<ImportPreview, SessionError> {
        self.preview(Some(into), kind, file, group)
    }

    pub fn preview_first_import(
        &self,
        kind: &ImportKind,
        file: &Path,
        group: Option<&str>,
    ) -> Result<ImportPreview, SessionError> {
        self.preview(None, kind, file, group)
    }

    fn preview(
        &self,
        into: Option<&DocPath>,
        kind: &ImportKind,
        file: &Path,
        group: Option<&str>,
    ) -> Result<ImportPreview, SessionError> {
        let read = self
            .read_source(kind, file)
            .map_err(|problem| match problem {
                SourceProblem::ExternalFile(error) => SessionError::ExternalFile(error),
                SourceProblem::Import(error) => SessionError::Import(error),
            })?;
        let first_group = || read.file.groups.first()?.title.clone();
        let source = ImportSource {
            kind: kind.clone(),
            path: path_from(self.root.as_path(), file),
            group: group.map(str::to_owned).or_else(first_group),
            extra: Extra::new(),
        };
        let (page, finder) = {
            let state = self.state();
            (into.map(|into| state.page(into)), state.finder.clone())
        };
        let nothing_yet = Environment::default();
        let (secrets, environment) = match into.zip(page.as_ref()) {
            Some((into, page)) => {
                let (sheet, environment) = environment_in(page.sheet(), into)?;
                (sheet.secrets_in_use(), environment)
            }
            None => (SecretMap::new(), &nothing_yet),
        };
        let incoming = read.variables(source.group.as_deref());
        let is_not_secret = is_not_secret(&finder);
        let gone = source_changes(&source, incoming, environment, &secrets, &is_not_secret).gone;
        Ok(ImportPreview {
            rows: import_rows(incoming, environment, &secrets, &is_not_secret),
            gone,
            groups: read
                .file
                .groups
                .iter()
                .map(|group| ImportGroup {
                    title: group.title.clone(),
                    variables: group.variables.len(),
                })
                .collect(),
            source,
            warnings: read.file.warnings,
            hash: read.hash,
        })
    }

    pub fn import(
        &self,
        into: &DocPath,
        preview: &ImportPreview,
        chosen: &[ChosenRow],
        actor: &Actor,
    ) -> Result<ImportSummary, SessionError> {
        self.work_on_this_branch(|notices| {
            if self.follow_git(notices) {
                return Err(SessionError::BranchMoved);
            }
            self.state().environment(into)?;
            let labels: BTreeMap<&VarName, bool> = chosen
                .iter()
                .map(|row| (&row.name, row.is_secret))
                .collect();
            let rows: Vec<(&ImportRow, bool)> = preview
                .rows
                .iter()
                .filter_map(|row| Some((row, *labels.get(&row.variable.name)?)))
                .collect();
            let finder = self.state().finder.clone();
            let not_secret: BTreeSet<ContentHash> = rows
                .iter()
                .filter(|(_, is_secret)| !is_secret)
                .flat_map(|(row, _)| {
                    hashes_of_secret_parts(&finder, &row.variable.name, &row.variable.value)
                })
                .collect();
            if *actor == Actor::User {
                self.remember_not_secret(&not_secret)?;
                self.remember_confirmed(&preview.source.key())?;
            }
            let incoming: Vec<IncomingVariable> = rows
                .iter()
                .map(|(row, is_secret)| IncomingVariable {
                    name: row.variable.name.clone(),
                    value: row.variable.value.clone(),
                    is_secret: *is_secret,
                })
                .collect();
            {
                let mut state = self.state();
                let branch = state.head.branch.clone();
                state.change_workspace(|workspace| {
                    workspace
                        .sources_read_in_drafts
                        .entry(branch)
                        .or_default()
                        .entry(into.clone())
                        .or_default()
                        .insert(preview.source.key(), preview.hash);
                });
            }
            self.edit_draft(into, |open, ready| {
                merge(
                    &mut open.draft.document,
                    &mut open.edited,
                    &mut open.draft.typed_over_scripts,
                    ready.map(|ready| &ready.loaded),
                    &incoming,
                    &preview.source,
                )?;
                remember_source(&mut open.draft.document, &preview.source);
                Ok(())
            })?;
            notices.push(Notice::DraftChanged(into.clone()));
            let count = |wanted: Change| {
                let matching = rows.iter().filter(|(row, _)| row.change == wanted).count();
                u32::try_from(matching).unwrap_or(u32::MAX)
            };
            let summary = ImportSummary {
                added: count(Change::Added),
                changed: count(Change::Changed),
            };
            self.record_now(
                actor,
                |privacy| Event::Imported {
                    source: preview.source.kind.clone(),
                    file: privacy.hide(None, &preview.source.path),
                    into: into.clone(),
                    added: summary.added,
                    changed: summary.changed,
                },
                notices,
            );
            let written = self.write_what_waits(notices);
            self.check_sources(notices);
            written.map(|()| summary)
        })
    }

    fn remember_confirmed(&self, source: &str) -> Result<(), SessionError> {
        let source = ContentHash::of(source.as_bytes());
        Ok(self.app.store.confirm_source(&self.root, source)?)
    }

    pub fn confirm_source(&self, document: &DocPath, key: &str) -> Result<(), SessionError> {
        self.work_on_this_branch(|notices| {
            let is_named = {
                let state = self.state();
                let (_, environment) = state.environment(document)?;
                environment.sources.iter().any(|source| source.key() == key)
            };
            if !is_named {
                return Err(SessionError::NoSuchSource(document.clone()));
            }
            self.remember_confirmed(key)?;
            self.check_sources(notices);
            Ok(())
        })
    }

    fn confirmed_sources(&self, notices: &mut Vec<Notice>) -> BTreeSet<ContentHash> {
        let confirmed = self.app.store.confirmed_sources(&self.root);
        confirmed.unwrap_or_else(|error| {
            notices.push(Notice::Trouble(error.into()));
            BTreeSet::new()
        })
    }

    pub fn preview_export(
        &self,
        path: &DocPath,
        format: ExportFormat,
        secrets: SecretsInExport,
    ) -> Result<ExportPreview, SessionError> {
        let is_one_unread = self.state().unread_secrets().is_some();
        if is_one_unread {
            self.work(|notices| self.reload_unread_secrets(notices));
        }
        self.prepare_export(path, format, secrets)
            .map(|(preview, _)| preview)
    }

    fn prepare_export(
        &self,
        path: &DocPath,
        format: ExportFormat,
        secrets: SecretsInExport,
    ) -> Result<(ExportPreview, ExportedFile), SessionError> {
        let (page, holders, finder) = {
            let state = self.state();
            if let Some(error) = state.unread_secrets() {
                return Err(SessionError::SecretsUnread(error.clone()));
            }
            (
                state.page(path),
                state.secret_sources(),
                state.finder.clone(),
            )
        };
        let sheet = page
            .sheet()
            .ok_or_else(|| SessionError::NotOpen(path.clone()))?;
        let mut secrets_in_use = sheet.secrets_in_use();
        secrets_in_use.extend(sheet.secrets_from_scripts_in_use());
        let values = LevelValues {
            variables: sheet.document.variables(),
            locals: &sheet.locals_in_use(),
            secrets: &secrets_in_use,
        };
        let rows = export_rows(values, &holders.secrets(&finder), is_not_secret(&finder));
        let title = sheet.document.title(path).to_owned();
        let file = self.app.codec.export(format, &title, &rows, secrets);
        let left_out = file.left_out.clone();
        let preview = ExportPreview {
            title,
            rows,
            left_out,
        };
        Ok((preview, file))
    }

    pub fn export(
        &self,
        path: &DocPath,
        format: ExportFormat,
        secrets: SecretsInExport,
        to: &Path,
        actor: &Actor,
    ) -> Result<ExportPreview, SessionError> {
        self.work_on_this_branch(|notices| {
            self.reload_unread_secrets(notices);
            let (preview, file) = self.prepare_export(path, format, secrets)?;
            let with_secrets = secrets == SecretsInExport::Write;
            let readers = if with_secrets && preview.secrets() > 0 {
                FileReaders::OnlyTheOwner
            } else {
                FileReaders::AsTheUserSet
            };
            self.app.files.write_whole_file(to, &file.text, readers)?;
            let document = path.clone();
            self.record_now(
                actor,
                |_| Event::Exported {
                    document,
                    format,
                    with_secrets,
                },
                notices,
            );
            Ok(preview)
        })
    }

    pub fn save_bytes_to(&self, bytes: &[u8], to: &Path) -> Result<(), SessionError> {
        let readers = FileReaders::OnlyTheOwner;
        self.app.files.write_whole_bytes(to, bytes, readers)?;
        Ok(())
    }

    pub(super) fn check_sources(&self, notices: &mut Vec<Notice>) {
        let documents: Vec<(DocPath, Vec<ImportSource>)> = {
            let state = self.state();
            let known: BTreeSet<&DocPath> =
                state.documents.keys().chain(state.drafts.keys()).collect();
            known
                .into_iter()
                .filter_map(|path| match state.sheet(path)?.document {
                    Document::Environment(environment) if !environment.sources.is_empty() => {
                        Some((path.clone(), environment.sources.clone()))
                    }
                    _ => None,
                })
                .collect()
        };
        let confirmed = if documents.is_empty() {
            BTreeSet::new()
        } else {
            self.confirmed_sources(notices)
        };
        let is_confirmed = |source: &ImportSource| {
            let key = source.key();
            confirmed.contains(&ContentHash::of(key.as_bytes()))
        };
        let files: BTreeSet<PathBuf> = documents
            .iter()
            .flat_map(|(_, sources)| sources)
            .filter(|source| is_confirmed(source))
            .map(|source| self.root.as_path().join(&source.path))
            .collect();
        if let Some(handle) = crate::lock(&self.watch).as_ref() {
            let files: Vec<PathBuf> = files.into_iter().collect();
            if let Err(error) = handle.watch_source_files(&files) {
                notices.push(Notice::Trouble(error.into()));
            }
        }
        let views: BTreeMap<DocPath, Vec<SourceView>> = documents
            .into_iter()
            .map(|(path, sources)| {
                let views = sources
                    .into_iter()
                    .map(|source| SourceView {
                        key: source.key(),
                        state: if is_confirmed(&source) {
                            self.state_of(&path, &source)
                        } else {
                            SourceState::Unconfirmed
                        },
                        group: source.group,
                        kind: source.kind,
                        path: source.path,
                    })
                    .collect();
                (path, views)
            })
            .collect();
        let mut state = self.state();
        if state.sources != views {
            state.sources = views;
            notices.push(Notice::SourcesChanged);
        }
    }

    fn state_of(&self, document: &DocPath, source: &ImportSource) -> SourceState {
        let key = source.key();
        let file = self.root.as_path().join(&source.path);
        let read = match self.read_source(&source.kind, &file) {
            Ok(read) => read,
            Err(SourceProblem::ExternalFile(ExternalFileError::NotFound(_))) => {
                return SourceState::Missing;
            }
            Err(problem) => return SourceState::Unreadable(problem),
        };
        let (is_new_here, page, finder) = {
            let state = self.state();
            let in_draft = state
                .workspace
                .sources_read_in_drafts
                .get(&state.head.branch)
                .and_then(|documents| documents.get(document)?.get(&key));
            let seen = in_draft.or_else(|| state.workspace.seen_sources.get(document)?.get(&key));
            if seen == Some(&read.hash) {
                return SourceState::UpToDate;
            }
            (seen.is_none(), state.page(document), state.finder.clone())
        };
        let variables = environment_in(page.sheet(), document).map_or(0, |(sheet, environment)| {
            let incoming = read.variables(source.group.as_deref());
            let secrets = sheet.secrets_in_use();
            let changes = source_changes(
                source,
                incoming,
                environment,
                &secrets,
                is_not_secret(&finder),
            );
            changes.rows.len() + changes.gone.len()
        });
        if variables > 0 && !is_new_here {
            return SourceState::Changed { variables };
        }
        self.state().change_workspace(|workspace| {
            workspace
                .seen_sources
                .entry(document.clone())
                .or_default()
                .insert(key, read.hash);
        });
        SourceState::UpToDate
    }

    fn read_source(&self, kind: &ImportKind, file: &Path) -> Result<SourceText, SourceProblem> {
        let text =
            (self.app.files.read_text(file, &self.root)).map_err(SourceProblem::ExternalFile)?;
        let text = text.expose();
        let read = self.app.codec.import(kind, file, text);
        Ok(SourceText {
            hash: ContentHash::of(text.as_bytes()),
            file: read.map_err(SourceProblem::Import)?,
        })
    }
}

impl State {
    fn environment(&self, path: &DocPath) -> Result<(Sheet<'_>, &Environment), SessionError> {
        environment_in(self.sheet(path), path)
    }
}

fn environment_in<'a>(
    sheet: Option<Sheet<'a>>,
    path: &DocPath,
) -> Result<(Sheet<'a>, &'a Environment), SessionError> {
    match sheet.map(|sheet| (sheet, sheet.document)) {
        Some((sheet, Document::Environment(environment))) => Ok((sheet, environment)),
        Some(_) | None => Err(SessionError::NotOpen(path.clone())),
    }
}

fn is_not_secret(finder: &SecretFinder) -> impl Fn(&VarName, &str) -> bool + '_ {
    |name, text| finder.was_marked_not_secret(name.as_str(), text)
}

fn remember_source(document: &mut Document, source: &ImportSource) {
    if let Document::Environment(environment) = document
        && !(environment.sources.iter()).any(|known| known.key() == source.key())
    {
        environment.sources.push(source.clone());
    }
}

fn path_from(root: &Path, file: &Path) -> String {
    let file = root.join(file);
    let shared = root
        .components()
        .zip(file.components())
        .take_while(|(a, b)| a == b)
        .count();
    let steps_up = root.components().skip(shared).map(|_| Component::ParentDir);
    let relative: PathBuf = steps_up.chain(file.components().skip(shared)).collect();
    relative.to_string_lossy().into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_source_is_written_from_the_workspace_folder() {
        let root = Path::new("/work/shop");
        for (file, written) in [
            ("/work/shop/.env", ".env"),
            ("/work/shop/api/.env", "api/.env"),
            ("/work/other/.env", "../other/.env"),
            ("/etc/env", "../../etc/env"),
            (".env.local", ".env.local"),
        ] {
            assert_eq!(path_from(root, Path::new(file)), written);
        }
    }
}
