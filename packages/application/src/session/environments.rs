use std::collections::BTreeSet;
use std::sync::Arc;

use pirap_domain::history::Change;
use pirap_domain::{
    Actor, DocKind, DocPath, Document, Environment, Event, FileStem, NameError, SecretMap,
    SecretSlot, SecretValue, VarName, clash_key, secret_set_by_a_script,
};

use super::saving::{Job, Stopped};
use super::{Notice, Page, ReadyDocument, SaveOutcome, SessionError, State, WorkspaceSession};
use crate::ports::{LocalChanges, PrivateFiles};
use crate::privacy::Privacy;
use crate::save_guard::{Answers, SaveGuard};
use crate::tabs;
use crate::variables::{
    Sheet, differences_in_effect, names_set_secretly_by_scripts, script_text_in,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewName(String);

impl NewName {
    pub fn parse(raw: &str) -> Result<Self, NameError> {
        let name = raw.trim();
        FileStem::from_name(name)?;
        Ok(Self(name.to_owned()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Deletion {
    pub has_secrets: bool,
    pub has_script_values: bool,
    pub keeps_private_files: bool,
}

impl WorkspaceSession {
    pub fn create_environment(
        &self,
        name: &NewName,
        actor: &Actor,
    ) -> Result<DocPath, SessionError> {
        let environment = Environment {
            name: name.0.clone(),
            ..Environment::default()
        };
        self.work_on_this_branch(|notices| {
            self.add_environment(name, environment, SecretMap::new(), None, actor, notices)
        })
    }

    pub fn duplicate_environment(
        &self,
        from: &DocPath,
        name: &NewName,
        actor: &Actor,
    ) -> Result<DocPath, SessionError> {
        self.work_on_this_branch(|notices| {
            let ready = self.state().expect_ready(from)?;
            let Document::Environment(environment) = &ready.loaded.document else {
                return Err(SessionError::NotOpen(from.clone()));
            };
            let copy = Environment {
                name: name.0.clone(),
                ..environment.clone()
            };
            let declared: BTreeSet<SecretSlot> = environment
                .variables
                .iter()
                .map(|variable| SecretSlot::variable(&variable.name))
                .collect();
            let mut secrets = ready.loaded.secrets.clone();
            secrets.retain(|slot, _| declared.contains(slot));
            let saved = Some(&ready.loaded.document);
            self.add_environment(name, copy, secrets, saved, actor, notices)
        })
    }

    fn add_environment(
        &self,
        name: &NewName,
        environment: Environment,
        secrets: SecretMap,
        copied_from: Option<&Document>,
        actor: &Actor,
        notices: &mut Vec<Notice>,
    ) -> Result<DocPath, SessionError> {
        if self.follow_git(notices) {
            return Err(SessionError::BranchMoved);
        }
        self.check_title_is_free(DocKind::Environment, name, None)?;
        let path = self.free_environment_path(name)?;
        self.put_unasked(
            Job {
                path: path.clone(),
                document: Document::Environment(environment),
                edited: secrets,
                typed_over_scripts: BTreeSet::new(),
                base: None,
                answers: Answers::default(),
            },
            copied_from,
            notices,
        )?;
        self.record_save(&path, None, actor, notices);
        Ok(path)
    }

    pub fn rename_environment(
        &self,
        path: &DocPath,
        name: &NewName,
        actor: &Actor,
    ) -> Result<(), SessionError> {
        self.work_on_this_branch(|notices| {
            if self.follow_git(notices) {
                return Err(SessionError::BranchMoved);
            }
            self.check_title_is_free(DocKind::Environment, name, Some(path))?;
            let ready = self.state().expect_ready(path)?;
            let mut document = ready.loaded.document.clone();
            set_title(&mut document, name)?;
            let base = Some(ready.loaded.hash);
            self.put_unasked(
                Job {
                    path: path.clone(),
                    document,
                    edited: SecretMap::new(),
                    typed_over_scripts: BTreeSet::new(),
                    base,
                    answers: Answers::default(),
                },
                Some(&ready.loaded.document),
                notices,
            )?;
            let mut state = self.state();
            let renamed = state.ready(path).map(|ready| ready.loaded.hash);
            state.change_draft(path, |open| {
                if open.draft.base == base && set_title(&mut open.draft.document, name).is_ok() {
                    open.draft.base = renamed;
                }
            });
            drop(state);
            self.record_save(path, Some(&ready), actor, notices);
            self.write_what_waits(notices)
        })
    }

    pub(super) fn put_unasked(
        &self,
        job: Job,
        saved_before: Option<&Document>,
        notices: &mut Vec<Notice>,
    ) -> Result<(), SessionError> {
        let finder = self.state().finder.clone();
        let labelled = {
            let ready = self.state().ready(&job.path).cloned();
            let sheet = Sheet {
                document: &job.document,
                edited: &job.edited,
                stored: ready.as_ref().map(|ready| &ready.loaded),
                typed_over_scripts: &job.typed_over_scripts,
            };
            self.labelled_secrets(&job.path, sheet)
        };
        let guard = SaveGuard::new(&finder).with_labelled(&labelled);
        let answers = saved_before.map_or_else(Answers::default, |saved| {
            Answers::default().keeping_what_is_saved(guard, saved)
        });
        let path = job.path.clone();
        let job = Job { answers, ..job };
        match self.put(job, notices) {
            Ok(_) => Ok(()),
            Err(Stopped::Failed(error)) => Err(error),
            Err(Stopped::Outcome(SaveOutcome::Conflict)) => {
                Err(crate::ports::StoreError::Conflict {
                    on_disk: self.state().ready(&path).map(|ready| ready.loaded.hash),
                    path,
                }
                .into())
            }
            Err(Stopped::Outcome(_)) => Err(SessionError::NameLooksSecret),
        }
    }

    pub(super) fn check_title_is_free(
        &self,
        kind: DocKind,
        name: &NewName,
        except: Option<&DocPath>,
    ) -> Result<(), SessionError> {
        let state = self.state();
        let wanted = name.0.to_lowercase();
        let is_taken = state
            .documents
            .keys()
            .filter(|path| path.kind() == kind && Some(*path) != except)
            .any(|path| {
                let title = state
                    .ready(path)
                    .map_or(path.file_stem(), |ready| ready.loaded.document.title(path));
                title.to_lowercase() == wanted
            });
        if is_taken {
            Err(SessionError::TitleTaken)
        } else {
            Ok(())
        }
    }

    fn free_environment_path(&self, name: &NewName) -> Result<DocPath, SessionError> {
        let taken = self.state().taken_files();
        let first = FileStem::from_name(&name.0)?;
        let path = numbered(&first)
            .map(|stem| DocPath::environment(&stem))
            .find(|path| !taken.contains(&clash_key(path.as_str())));
        Ok(path.expect("numbers never run out before file names do"))
    }

    pub fn preview_deletion(&self, path: &DocPath) -> Result<Deletion, SessionError> {
        let ready = self.state().expect_ready(path)?;
        Ok(Deletion {
            has_secrets: !ready.loaded.secrets.is_empty(),
            has_script_values: !ready.loaded.locals.is_empty()
                || names_set_secretly_by_scripts(&ready.loaded.secrets)
                    .next()
                    .is_some(),
            keeps_private_files: self.is_on_another_branch(path),
        })
    }

    pub fn delete_environment(&self, path: &DocPath, actor: &Actor) -> Result<(), SessionError> {
        self.work_on_this_branch(|notices| {
            if self.follow_git(notices) {
                return Err(SessionError::BranchMoved);
            }
            let ready = self.state().expect_ready(path)?;
            let private = if self.is_on_another_branch(path) {
                PrivateFiles::Keep
            } else {
                PrivateFiles::Remove
            };
            let deleted = self.documents.delete(path, &ready.loaded.hash, private);
            if let Err(error) = deleted {
                self.reload(std::slice::from_ref(path), notices);
                return Err(error.into());
            }
            let left = self.load_values_without_a_document(path);
            let mut state = self.state();
            state.documents.remove(path);
            state.labels_were_saved(path);
            state.put_values_without_a_document(path, left);
            state.drop_draft(path);
            state.secrets_changed();
            state.change_workspace(|workspace| {
                tabs::close_everywhere(workspace, path);
                workspace.seen_sources.remove(path);
                if workspace.active_environment.as_ref() == Some(path) {
                    workspace.active_environment = None;
                }
            });
            drop(state);
            notices.push(Notice::DocumentsChanged(vec![path.clone()]));
            notices.push(Notice::TabsChanged);
            let document = path.clone();
            self.record_now(actor, |_| Event::Deleted { document }, notices);
            let written = self.write_what_waits(notices);
            self.check_sources(notices);
            written
        })
    }

    pub fn switch_environment(
        &self,
        to: Option<&DocPath>,
        actor: &Actor,
    ) -> Result<(), SessionError> {
        self.work(|notices| {
            let mut state = self.state();
            if let Some(path) = to
                && !(path.kind() == DocKind::Environment && state.knows(path))
            {
                return Err(SessionError::NotOpen(path.clone()));
            }
            let from = state.active_environment().cloned();
            if from.as_ref() == to {
                return Ok(());
            }
            let page = |path: Option<&DocPath>| path.map(|path| state.page(path));
            let (before, after) = (page(from.as_ref()), page(to));
            let source = state.privacy_source();
            state.change_workspace(|workspace| workspace.active_environment = to.cloned());
            drop(state);
            let privacy = self.privacy_from(source);
            let before = before.as_ref().and_then(Page::sheet);
            let after = after.as_ref().and_then(Page::sheet);
            let differences = differences_in_effect(before, after)
                .into_iter()
                .map(|difference| {
                    let hide = |value| privacy.hide_value(difference.name.as_str(), value);
                    Change {
                        field: privacy.hide(None, difference.name.as_str()),
                        from: difference.from.map(hide),
                        to: difference.to.map(hide),
                    }
                })
                .collect();
            notices.push(Notice::EnvironmentSwitched(to.cloned()));
            let event = Event::EnvironmentSwitched {
                from,
                to: to.cloned(),
                differences,
            };
            self.record_now(actor, |_| event, notices);
            self.write_what_waits(notices)
        })
    }

    pub fn reveal_secret(
        &self,
        path: &DocPath,
        name: &VarName,
    ) -> Result<SecretValue, SessionError> {
        let read = |sheet: Sheet<'_>| sheet.secret_in_effect(name);
        self.hand_out(path, name, read, |document, slot| Event::SecretViewed {
            document,
            slot,
        })
    }

    pub fn reveal_written_secret(
        &self,
        path: &DocPath,
        name: &VarName,
    ) -> Result<SecretValue, SessionError> {
        let read = |sheet: Sheet<'_>| sheet.written_secret(name);
        self.hand_out(path, name, read, |document, slot| Event::SecretViewed {
            document,
            slot,
        })
    }

    pub fn copy_written_secret(
        &self,
        path: &DocPath,
        name: &VarName,
    ) -> Result<SecretValue, SessionError> {
        let read = |sheet: Sheet<'_>| sheet.written_secret(name);
        self.hand_out(path, name, read, |document, slot| Event::SecretCopied {
            document,
            slot,
        })
    }

    pub fn copy_secret(&self, path: &DocPath, name: &VarName) -> Result<SecretValue, SessionError> {
        let read = |sheet: Sheet<'_>| sheet.secret_in_effect(name);
        self.hand_out(path, name, read, |document, slot| Event::SecretCopied {
            document,
            slot,
        })
    }

    fn hand_out(
        &self,
        path: &DocPath,
        name: &VarName,
        read: impl FnOnce(Sheet<'_>) -> Option<SecretValue>,
        event: impl FnOnce(DocPath, SecretSlot) -> Event,
    ) -> Result<SecretValue, SessionError> {
        self.work_on_this_branch(|notices| {
            let value = {
                let state = self.state();
                let sheet = state.sheet(path);
                let sheet = sheet.ok_or_else(|| SessionError::NotOpen(path.clone()))?;
                read(sheet).ok_or_else(|| SessionError::NoValue(name.clone()))?
            };
            let slot = |privacy: &Privacy| SecretSlot::variable(&privacy.hide_name(name));
            let event = |privacy: &Privacy| event(path.clone(), slot(privacy));
            self.record_now(&Actor::User, event, notices);
            Ok(value)
        })
    }

    pub fn forget_script_value(
        &self,
        path: &DocPath,
        name: &VarName,
        actor: &Actor,
    ) -> Result<(), SessionError> {
        self.work_on_this_branch(|notices| {
            let ready: Arc<ReadyDocument> = self.state().expect_ready(path)?;
            let Some(before) = script_text_in(&ready.loaded, name) else {
                return Err(SessionError::NoValue(name.clone()));
            };
            if let Some((slot, _)) = secret_set_by_a_script(&ready.loaded.secrets, name) {
                let changes = SecretChanges {
                    remove: BTreeSet::from([slot.clone()]),
                    ..SecretChanges::default()
                };
                self.documents.change_secrets(path, changes)?;
            }
            if ready.loaded.locals.contains_key(name) {
                let changes = LocalChanges {
                    remove: BTreeSet::from([name.clone()]),
                    ..LocalChanges::default()
                };
                self.documents.change_locals(path, changes)?;
            }
            let event = {
                let privacy = self.privacy();
                Event::VariableChanged {
                    document: path.clone(),
                    name: privacy.hide_name(name),
                    from: Some(privacy.hide(Some(name.as_str()), before)),
                    to: None,
                }
            };
            self.record_now(actor, |_| event, notices);
            self.read_after_save(path, notices);
            Ok(())
        })
    }
}

pub(super) fn numbered(first: &FileStem) -> impl Iterator<Item = FileStem> {
    let mut start = first.to_string();
    while start.len() > FileStem::MAX_BYTES - ROOM_FOR_A_NUMBER {
        start.pop();
    }
    let others = (2_u32..).filter_map(move |n| FileStem::from_name(&format!("{start}-{n}")).ok());
    std::iter::once(first.clone()).chain(others)
}

impl State {
    pub(super) fn taken_files(&self) -> BTreeSet<String> {
        let skipped = self.skipped.iter().map(|file| clash_key(&file.file));
        let known = self.documents.keys().chain(self.drafts.keys());
        known
            .chain(self.values_without_a_document.keys())
            .map(|path| clash_key(path.as_str()))
            .chain(skipped)
            .collect()
    }
}

pub(super) fn set_title(document: &mut Document, name: &NewName) -> Result<(), SessionError> {
    match document {
        Document::Workspace(workspace) => name.0.clone_into(&mut workspace.name),
        Document::Collection(group) | Document::Folder(group) => {
            name.0.clone_into(&mut group.name);
        }
        Document::Request(request) => name.0.clone_into(&mut request.name),
        Document::Environment(environment) => name.0.clone_into(&mut environment.name),
        Document::Globals(_) => return Err(SessionError::NotOpen(DocPath::globals())),
    }
    Ok(())
}
