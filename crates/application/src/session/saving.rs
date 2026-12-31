use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use pirap_domain::history::Change;
use pirap_domain::{
    Actor, ContentHash, DocKind, DocPath, Document, Draft, Event, Globals, RedactedText, SecretMap,
    SecretSlot, SecretValue, VarName, Variable, VariableValue,
};

use super::secrets_in_drafts::labelled_in_a_draft;
use super::{
    Entry, Notice, OpenDraft, Page, ReadAgain, ReadyDocument, SessionError, State, WorkspaceSession,
};
use crate::document_fields::{TextField, text_leaves_outside_variables, variable_name_from};
use crate::ports::{LocalChanges, PrivateValues, SaveRequest, StoreError};
use crate::privacy::Privacy;
use crate::save_guard::{
    Answers, Finding, LabelledSecrets, Passed, Refusal, SaveGuard, SecretHolder, VariableHome,
    variable_home,
};
use crate::variables::{NOTHING_TYPED_OVER, Sheet, differences_in_the_file};

#[derive(Debug, Clone, PartialEq, Eq)]
#[must_use]
pub enum SaveOutcome {
    Saved {
        labelled: Vec<VarName>,
        moved_to: Vec<VarName>,
    },
    NothingToSave,
    NeedsAnswer(Vec<Finding>),
    EditByHand(Vec<Finding>),
    Conflict,
}

pub(super) struct Job {
    pub path: DocPath,
    pub document: Document,
    pub edited: SecretMap,
    pub typed_over_scripts: BTreeSet<VarName>,
    pub base: Option<ContentHash>,
    pub answers: Answers,
}

pub(super) struct Written {
    pub passed: Passed,
    pub scripts_left: BTreeSet<VarName>,
}

pub(super) enum Stopped {
    Outcome(SaveOutcome),
    Failed(SessionError),
}

impl<E: Into<SessionError>> From<E> for Stopped {
    fn from(error: E) -> Self {
        Self::Failed(error.into())
    }
}

const MOST_SINGLE_CHANGES: usize = 10;

impl WorkspaceSession {
    pub fn save(
        &self,
        path: &DocPath,
        answers: &Answers,
        actor: &Actor,
    ) -> Result<SaveOutcome, SessionError> {
        self.work(|notices| {
            if self.follow_git(notices) {
                return Err(SessionError::BranchMoved);
            }
            let open = {
                let state = self.state();
                let Some(open) = state.drafts.get(path).cloned() else {
                    return Ok(SaveOutcome::NothingToSave);
                };
                if state.is_in_conflict(path) {
                    return Ok(SaveOutcome::Conflict);
                }
                open
            };
            let before = self.state().ready(path).cloned();
            let answers = match actor {
                Actor::Mcp { .. } => {
                    let finder = self.state().finder.clone();
                    let labelled = self.labelled_secrets(path, open.sheet(before.as_deref()));
                    let saved = before.as_ref().map(|ready| &ready.loaded.document);
                    SaveGuard::new(&finder)
                        .with_labelled(&labelled)
                        .answer_without_asking(&open.draft.document, saved)
                }
                Actor::User | Actor::Git | Actor::Pirap | Actor::Unknown => answers.clone(),
            };
            let job = Job {
                path: path.clone(),
                document: open.draft.document.clone(),
                edited: open.edited.clone(),
                typed_over_scripts: open.draft.typed_over_scripts.clone(),
                base: open.draft.base,
                answers,
            };
            match self.put(job, notices) {
                Ok(written) => {
                    self.settle_draft(&open, before.as_deref(), &written, notices);
                    self.record_save(path, before.as_deref(), actor, notices);
                    let _ = self.write_what_waits(notices);
                    self.check_sources(notices);
                    Ok(SaveOutcome::Saved {
                        labelled: written.passed.labelled,
                        moved_to: written.passed.moved_to,
                    })
                }
                Err(Stopped::Outcome(outcome)) => {
                    let _ = self.write_what_waits(notices);
                    Ok(outcome)
                }
                Err(Stopped::Failed(error)) => Err(error),
            }
        })
    }

    pub(super) fn put(&self, job: Job, notices: &mut Vec<Notice>) -> Result<Written, Stopped> {
        self.reload_unread_secrets(notices);
        if let Some(error) = self.state().unread_secrets() {
            return Err(SessionError::SecretsUnread(error.clone()).into());
        }
        let (ready, finder) = {
            let state = self.state();
            (state.ready(&job.path).cloned(), state.finder.clone())
        };
        let sheet_document = job.document.clone();
        let sheet = Sheet {
            document: &sheet_document,
            edited: &job.edited,
            stored: ready.as_ref().map(|ready| &ready.loaded),
            typed_over_scripts: &job.typed_over_scripts,
        };
        let labelled = self.labelled_secrets(&job.path, sheet);
        let guard = SaveGuard::new(&finder).with_labelled(&labelled);
        let home_path = variable_home(&job.path);
        let is_this_document = home_path == job.path;
        let (names_in_use, secrets) = self
            .state()
            .names_and_secrets_of(&home_path, is_this_document.then_some(sheet));
        let home = VariableHome {
            is_this_document,
            names_in_use,
            secrets: &secrets,
        };
        let passed =
            guard
                .pass(job.document, &job.answers, &home)
                .map_err(|refusal| match refusal {
                    Refusal::Unanswered(findings) => {
                        Stopped::Outcome(SaveOutcome::NeedsAnswer(findings))
                    }
                    Refusal::CannotMove(findings) => {
                        Stopped::Outcome(SaveOutcome::EditByHand(findings))
                    }
                    Refusal::TwoVariablesShareAName(name) => {
                        Stopped::Failed(SessionError::TwoVariablesShareAName(name))
                    }
                })?;
        self.remember_not_secret(&passed.not_secret)?;
        if !passed.for_the_home.is_empty() {
            self.add_secrets_to(&home_path, &passed.for_the_home, notices)?;
        }
        let mut secrets = sheet.secret_changes(passed.document.get(), passed.secrets.clone());
        let mut locals = sheet.local_changes();
        let removes_a_value = !(secrets.remove.is_empty() && locals.remove.is_empty());
        if removes_a_value && self.is_on_another_branch(&job.path) {
            secrets.remove.clear();
            locals.remove.retain(|name| sheet.has_a_new_value(name));
        }
        let request = SaveRequest {
            path: job.path.clone(),
            document: passed.document.clone(),
            secrets,
            base: job.base,
        };
        match self.documents.save(request) {
            Ok(_) => {}
            Err(StoreError::Conflict { path, .. }) => {
                self.reload(&[path], notices);
                return Err(Stopped::Outcome(SaveOutcome::Conflict));
            }
            Err(error) => return Err(error.into()),
        }
        let mut scripts_left = BTreeSet::new();
        if locals != LocalChanges::default()
            && let Err(error) = self.documents.change_locals(&job.path, locals.clone())
        {
            notices.push(Notice::Trouble(error.into()));
            scripts_left = locals.remove;
        }
        self.read_after_save(&job.path, notices);
        Ok(Written {
            passed,
            scripts_left,
        })
    }

    pub(super) fn is_on_another_branch(&self, path: &DocPath) -> bool {
        self.git.is_on_another_branch(path).unwrap_or(true)
    }

    pub(super) fn remember_not_secret(
        &self,
        values: &BTreeSet<ContentHash>,
    ) -> Result<(), SessionError> {
        if values.is_empty() {
            return Ok(());
        }
        for value in values {
            self.app.store.remember_not_secret(&self.root, *value)?;
        }
        let (finder, ready) = {
            let state = self.state();
            let finder = state.finder.with_not_secret(values.iter().copied());
            let paths = state.documents.keys();
            let ready = paths.filter_map(|path| Some((path.clone(), state.ready(path)?.clone())));
            (Arc::new(finder), ready.collect::<Vec<_>>())
        };
        let read_again = ready.into_iter().map(|(path, before)| {
            let after = Arc::new(ReadyDocument::new(before.loaded.clone(), &finder));
            ReadAgain {
                path,
                before,
                after,
            }
        });
        let read_again = read_again.collect();
        self.state().use_finder(finder, read_again);
        Ok(())
    }

    pub(super) fn read_after_save(&self, path: &DocPath, notices: &mut Vec<Notice>) {
        let finder = self.state().finder.clone();
        let loaded = self.load_entry(path, &finder);
        let mut state = self.state();
        state.put_values_without_a_document(path, loaded.without_a_document);
        match loaded.entry {
            Some(entry) => state.documents.insert(path.clone(), entry),
            None => state.documents.remove(path),
        };
        state.labels_were_saved(path);
        state.secrets_changed();
        notices.push(Notice::DocumentsChanged(vec![path.clone()]));
    }

    pub(super) fn labelled_secrets(&self, path: &DocPath, saving: Sheet<'_>) -> LabelledSecrets {
        let privacy = self.privacy();
        let home = variable_home(path);
        let secrets: Vec<(SecretValue, SecretHolder)> = {
            let state = self.state();
            let first = [(path, Some(saving)), (&home, state.sheet(&home))];
            let files = state.documents.keys();
            let files = files.map(|other| (other, state.ready(other).map(|ready| ready.sheet())));
            let drafts = state.drafts.keys().map(|other| (other, state.sheet(other)));
            let others = files.chain(drafts).filter(|(other, _)| *other != path);
            let elsewhere = state.waiting_elsewhere().map(|((_, other), open)| {
                let ready = state.ready(other).map(Arc::as_ref);
                (other, Some(open.sheet(ready)))
            });
            let without_a_document = state
                .values_without_a_document
                .iter()
                .filter_map(|(other, read)| Some((other, read.as_ref().ok()?)))
                .flat_map(|(other, private)| labelled_without_a_document(other, private));
            let labelled_elsewhere = state.documents.keys().flat_map(|other| {
                let ready = state.ready(other).map(|ready| ready.sheet());
                let sheet = if *other == *path { Some(saving) } else { ready };
                sheet.into_iter().flat_map(|sheet| {
                    sheet.secrets_labelled_elsewhere().map(|(variable, value)| {
                        (
                            value,
                            SecretHolder {
                                document: other.clone(),
                                variable,
                            },
                        )
                    })
                })
            });
            let in_closed_drafts = state.secrets_in_closed_drafts();
            let in_closed_drafts = in_closed_drafts.flat_map(|file| labelled_in_a_draft(file));
            first
                .into_iter()
                .chain(others)
                .chain(elsewhere)
                .filter_map(|(document, sheet)| Some((document, sheet?)))
                .flat_map(|(document, sheet)| {
                    let from_scripts = sheet.labelled_script_values();
                    let from_scripts = from_scripts.map(|(name, value)| (name.clone(), value));
                    let secrets = sheet.secrets_in_use().into_iter();
                    secrets
                        .filter_map(|(slot, value)| Some((slot.as_variable()?, value)))
                        .chain(from_scripts)
                        .map(|(variable, value)| {
                            let holder = SecretHolder {
                                document: document.clone(),
                                variable,
                            };
                            (value, holder)
                        })
                })
                .chain(labelled_elsewhere)
                .chain(without_a_document)
                .chain(in_closed_drafts)
                .chain(state.script_values_labelled_in_closed_drafts())
                .chain(state.script_values_labelled_on_other_branches())
                .collect()
        };
        LabelledSecrets::new(&privacy.finder, privacy.known, secrets)
    }

    fn add_secrets_to(
        &self,
        home: &DocPath,
        values: &[(VarName, SecretValue)],
        notices: &mut Vec<Notice>,
    ) -> Result<(), Stopped> {
        let ready = self.state().ready(home).cloned();
        let (saved, base) = match &ready {
            Some(ready) => (ready.loaded.document.clone(), Some(ready.loaded.hash)),
            None if home.kind() == DocKind::Globals => {
                (Document::Globals(Globals::default()), None)
            }
            None => {
                self.state().expect_ready(home)?;
                return Ok(());
            }
        };
        let mut document = saved.clone();
        declare_secrets(&mut document, values.iter().map(|(name, _)| name));
        let finder = self.state().finder.clone();
        let guard = SaveGuard::new(&finder);
        let nothing = SecretMap::new();
        let passed = guard
            .pass(
                document,
                &Answers::default().keeping_what_is_saved(guard, &saved),
                &VariableHome {
                    is_this_document: true,
                    names_in_use: BTreeSet::new(),
                    secrets: &nothing,
                },
            )
            .map_err(|_| SessionError::NameLooksSecret)?;
        let set = values
            .iter()
            .map(|(name, value)| (SecretSlot::variable(name), value.clone()))
            .collect();
        let request = SaveRequest {
            path: home.clone(),
            document: passed.document,
            secrets: crate::ports::SecretChanges {
                set,
                remove: BTreeSet::new(),
            },
            base,
        };
        let hash = match self.documents.save(request) {
            Ok(hash) => hash,
            Err(StoreError::Conflict { path, .. }) => {
                self.reload(&[path], notices);
                return Err(Stopped::Outcome(SaveOutcome::Conflict));
            }
            Err(error) => return Err(error.into()),
        };
        self.read_after_save(home, notices);
        self.state().change_draft(home, |open| {
            if open.draft.base == base {
                open.draft.base = Some(hash);
                let names = values.iter().map(|(name, _)| name);
                declare_secrets(&mut open.draft.document, names);
            }
        });
        Ok(())
    }

    fn settle_draft(
        &self,
        saved: &OpenDraft,
        before: Option<&ReadyDocument>,
        written: &Written,
        notices: &mut Vec<Notice>,
    ) {
        let scripts_left = &written.scripts_left;
        let path = &saved.draft.path;
        let mut state = self.state();
        state.keep_sources_read_in_draft(path);
        let hash = state.ready(path).map(|ready| ready.loaded.hash);
        match state.drafts.get(path).map(|open| open.revision) {
            Some(revision) if revision == saved.revision => match state.ready(path).cloned() {
                Some(ready) if !(saved.without_a_place.is_empty() && scripts_left.is_empty()) => {
                    state.change_draft(path, |open| {
                        open.draft.base = hash;
                        open.draft.document = ready.loaded.document.clone();
                        open.draft.typed_over_scripts.clone_from(scripts_left);
                        open.edited.clear();
                    });
                }
                Some(_) | None => {
                    state.drop_draft(path);
                }
            },
            Some(_) => state.change_draft(path, |open| {
                open.draft.base = hash;
                let is_new = |name: &VarName| !saved.draft.typed_over_scripts.contains(name);
                open.draft.typed_over_scripts.retain(is_new);
                let left = scripts_left.iter().cloned();
                open.draft.typed_over_scripts.extend(left);
                label_what_was_labelled(&mut open.draft.document, &written.passed.secrets);
            }),
            None => {
                let undone = before.map(|before| saved.undone_to(before, hash));
                let is_the_file = |open: &OpenDraft| {
                    let ready = state.ready(path).map(Arc::as_ref);
                    open.sheet(ready).is_the_same_as_the_file()
                };
                if let Some(open) = undone.filter(|open| !is_the_file(open)) {
                    state.put_draft(open);
                }
            }
        }
        notices.push(Notice::DraftChanged(path.clone()));
    }

    pub(super) fn record_save(
        &self,
        path: &DocPath,
        before: Option<&ReadyDocument>,
        actor: &Actor,
        notices: &mut Vec<Notice>,
    ) {
        let Some(after) = self.state().ready(path).cloned() else {
            return;
        };
        let events = events_of_a_save(path, before, &after, &self.privacy());
        for event in events {
            self.record_now(actor, |_| event, notices);
        }
    }

    pub fn discard_draft(&self, path: &DocPath, actor: &Actor) -> Result<(), SessionError> {
        self.work(|notices| {
            if self.state().drop_draft(path).is_none() {
                return Ok(());
            }
            notices.push(Notice::DraftChanged(path.clone()));
            let document = path.clone();
            self.record_now(actor, |_| Event::DraftDiscarded { document }, notices);
            let is_gone = !self.state().knows(path);
            if is_gone {
                self.state()
                    .change_workspace(|state| crate::tabs::close_everywhere(state, path));
                notices.push(Notice::TabsChanged);
            }
            let written = self.write_what_waits(notices);
            self.check_sources(notices);
            written
        })
    }

    pub fn keep_mine(&self, path: &DocPath) {
        let mut state = self.state();
        let on_disk = state.ready(path).map(|ready| ready.loaded.hash);
        let is_broken = matches!(state.documents.get(path), Some(Entry::Broken(_)));
        if !is_broken {
            state.change_draft(path, |open| open.draft.base = on_disk);
        }
        drop(state);
        self.tell(Notice::DraftChanged(path.clone()));
    }

    pub fn draft_differences(&self, path: &DocPath) -> Vec<Change<RedactedText>> {
        let (page, source) = {
            let state = self.state();
            (state.page(path), state.privacy_source())
        };
        let Page {
            open: Some(open),
            ready,
        } = page
        else {
            return Vec::new();
        };
        let privacy = self.privacy_from(source);
        let empty = SecretMap::new();
        let nothing = blank(&open.draft.document);
        let before = ready.as_deref().map_or(
            Sheet {
                document: &nothing,
                edited: &empty,
                stored: None,
                typed_over_scripts: &NOTHING_TYPED_OVER,
            },
            ReadyDocument::sheet,
        );
        let after = open.sheet(ready.as_deref());
        let mut changes = variable_changes(before, after, &privacy);
        changes.extend(other_changes(before.document, after.document, &privacy));
        changes
    }
}

fn labelled_without_a_document<'a>(
    document: &'a DocPath,
    private: &'a PrivateValues,
) -> impl Iterator<Item = (SecretValue, SecretHolder)> + 'a {
    private.secrets.iter().flat_map(move |(slot, value)| {
        let variable = slot.as_variable();
        let from_script = variable.as_ref().and_then(|name| private.locals.get(name));
        let holder = SecretHolder {
            document: document.clone(),
            variable: variable.unwrap_or_else(|| variable_name_from(slot.as_str())),
        };
        let values = [Some(value.clone()), from_script.map(SecretValue::new)];
        values
            .into_iter()
            .flatten()
            .map(move |value| (value, holder.clone()))
    })
}

fn label_what_was_labelled(document: &mut Document, labelled: &SecretMap) {
    for variable in document.variables_mut().into_iter().flatten() {
        let slot = SecretSlot::variable(&variable.name);
        let is_the_labelled_value = match (&variable.value, labelled.get(&slot)) {
            (VariableValue::Plain(text), Some(secret)) => text == secret.expose(),
            (VariableValue::Plain(_) | VariableValue::Secret, _) => false,
        };
        if is_the_labelled_value {
            variable.value = VariableValue::Secret;
        }
    }
}

impl OpenDraft {
    fn undone_to(&self, before: &ReadyDocument, base: Option<ContentHash>) -> Self {
        Self {
            draft: Draft {
                base,
                document: before.loaded.document.clone(),
                typed_over_scripts: BTreeSet::new(),
                ..self.draft.clone()
            },
            edited: before.sheet().secrets_in_use(),
            ..self.clone()
        }
    }
}

fn declare_secrets<'a>(document: &mut Document, names: impl Iterator<Item = &'a VarName>) {
    let Some(variables) = document.variables_mut() else {
        return;
    };
    for name in names {
        if !variables.iter().any(|variable| variable.name == *name) {
            variables.push(Variable::secret(name.clone()));
        }
    }
}

fn blank(like: &Document) -> Document {
    match like {
        Document::Workspace(_) => Document::Workspace(Default::default()),
        Document::Globals(_) => Document::Globals(Default::default()),
        Document::Collection(_) => Document::Collection(Default::default()),
        Document::Folder(_) => Document::Folder(Default::default()),
        Document::Environment(_) => Document::Environment(Default::default()),
    }
}

fn events_of_a_save(
    path: &DocPath,
    before: Option<&ReadyDocument>,
    after: &Arc<ReadyDocument>,
    privacy: &Privacy,
) -> Vec<Event> {
    let document = path.clone();
    let Some(before) = before else {
        let title = after.loaded.document.title(path);
        return vec![Event::Saved {
            document,
            changes: vec![Change {
                field: privacy.hide(None, "name"),
                from: None,
                to: Some(privacy.hide(None, title)),
            }],
        }];
    };
    let differences = differences_in_the_file(before.sheet(), after.sheet());
    let others = other_changes(&before.loaded.document, &after.loaded.document, privacy);
    if differences.len() > MOST_SINGLE_CHANGES {
        let mut changes = variable_changes(before.sheet(), after.sheet(), privacy);
        changes.extend(others);
        return vec![Event::Saved { document, changes }];
    }
    let mut events: Vec<Event> = differences
        .iter()
        .map(|difference| {
            let hide = |value| privacy.hide_value(difference.name.as_str(), value);
            Event::VariableChanged {
                document: document.clone(),
                name: privacy.hide_name(difference.name),
                from: difference.from.map(hide),
                to: difference.to.map(hide),
            }
        })
        .collect();
    if !others.is_empty() || events.is_empty() {
        events.push(Event::Saved {
            document,
            changes: others,
        });
    }
    events
}

pub(super) fn variable_changes(
    before: Sheet<'_>,
    after: Sheet<'_>,
    privacy: &Privacy,
) -> Vec<Change<RedactedText>> {
    differences_in_the_file(before, after)
        .into_iter()
        .map(|difference| {
            let hide = |value| privacy.hide_value(difference.name.as_str(), value);
            Change {
                field: privacy.hide(None, difference.name.as_str()),
                from: difference.from.map(hide),
                to: difference.to.map(hide),
            }
        })
        .collect()
}

struct ChangedText {
    pointer: String,
    from: Option<TextField>,
    to: Option<TextField>,
}

fn changed_texts(before: &Document, after: &Document) -> Vec<ChangedText> {
    let texts = |document: &Document| -> BTreeMap<String, TextField> {
        let outside_variables = text_leaves_outside_variables(document).into_iter();
        outside_variables
            .chain(variable_settings(document))
            .map(|field| (field.pointer.trim_start_matches('/').to_owned(), field))
            .collect()
    };
    let (mut before, mut after) = (texts(before), texts(after));
    let pointers: BTreeSet<String> = before.keys().chain(after.keys()).cloned().collect();
    pointers
        .into_iter()
        .map(|pointer| ChangedText {
            from: before.remove(&pointer),
            to: after.remove(&pointer),
            pointer,
        })
        .filter(|changed| {
            let text = |field: &Option<TextField>| field.as_ref().map(|field| field.text.clone());
            text(&changed.from) != text(&changed.to)
        })
        .collect()
}

pub(super) fn count_other_changes(before: &Document, after: &Document) -> usize {
    changed_texts(before, after).len()
}

fn other_changes(
    before: &Document,
    after: &Document,
    privacy: &Privacy,
) -> Vec<Change<RedactedText>> {
    let hide = |field: &TextField| privacy.hide(field.hint.as_deref(), &field.text);
    changed_texts(before, after)
        .iter()
        .map(|changed| Change {
            field: privacy.hide(None, &changed.pointer),
            from: changed.from.as_ref().map(hide),
            to: changed.to.as_ref().map(hide),
        })
        .collect()
}

fn variable_settings(document: &Document) -> Vec<TextField> {
    let setting = |variable: &Variable, setting: &str, text: String| TextField {
        pointer: format!("{}.{setting}", variable.name),
        earlier_of_this_name: 0,
        is_a_number: false,
        place: crate::document_fields::FieldPlace::Variable(variable.name.to_string()),
        kind: crate::document_fields::FieldKind::Prose,
        hint: None,
        text,
    };
    document
        .variables()
        .iter()
        .flat_map(|variable| {
            let enabled = (!variable.enabled)
                .then(|| setting(variable, "enabled", variable.enabled.to_string()));
            let description = (!variable.description.is_empty())
                .then(|| setting(variable, "description", variable.description.clone()));
            enabled.into_iter().chain(description)
        })
        .collect()
}

impl State {
    fn names_and_secrets_of(
        &self,
        home: &DocPath,
        saving: Option<Sheet<'_>>,
    ) -> (BTreeSet<VarName>, SecretMap) {
        let mut names = BTreeSet::new();
        for (path, entry) in &self.documents {
            let Entry::Ready(ready) = entry else {
                continue;
            };
            names.extend(ready.loaded.locals.keys().cloned());
            if path != home {
                let secret_names = ready.loaded.secrets.keys();
                names.extend(secret_names.filter_map(SecretSlot::as_variable));
                names.extend(names_of(&ready.loaded.document));
            }
        }
        for (path, open) in &self.drafts {
            if path != home {
                names.extend(names_of(&open.draft.document));
            }
        }

        let file = self.ready(home).map(|ready| ready.sheet());
        let mut secrets = file
            .and_then(|file| file.stored)
            .map(|stored| stored.secrets.clone())
            .unwrap_or_default();
        let Some(after) = saving.or(file) else {
            names.extend(
                self.sheet(home)
                    .into_iter()
                    .flat_map(|s| names_of(s.document)),
            );
            return (names, secrets);
        };
        let declared: BTreeSet<VarName> = names_of(after.document).collect();
        for name in &declared {
            let slot = SecretSlot::variable(name);
            match after.secret(name) {
                Some(value) => secrets.insert(slot, value.clone()),
                None => secrets.remove(&slot),
            };
        }
        for sheet in [Some(after), self.sheet(home)].into_iter().flatten() {
            for variable in sheet.document.variables() {
                let value = secrets.get(&SecretSlot::variable(&variable.name));
                let can_be_used = variable.is_secret()
                    && variable.enabled
                    && value.is_some()
                    && sheet.secret(&variable.name) == value
                    && declared.contains(&variable.name);
                if !can_be_used {
                    names.insert(variable.name.clone());
                }
            }
        }
        for variable in file
            .map(|file| file.document.variables())
            .unwrap_or_default()
        {
            if !variable.is_secret() {
                names.insert(variable.name.clone());
            }
        }
        (names, secrets)
    }
}

fn names_of(document: &Document) -> impl Iterator<Item = VarName> + '_ {
    let variables = document.variables().iter();
    variables.map(|variable| variable.name.clone())
}
