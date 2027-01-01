use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use pirap_domain::history::Change;
use pirap_domain::{
    Actor, BranchKey, ContentHash, DocKind, DocPath, Document, Draft, Event, Globals, RedactedText,
    SecretMap, SecretSlot, SecretValue, VarName, Variable, VariableValue,
};

use super::{
    Entry, Notice, OpenDraft, Page, ReadAgain, ReadyDocument, SessionError, State, WorkspaceSession,
};
use crate::document_fields::{TextField, text_leaves_outside_variables};
use crate::ports::{LocalChanges, SaveRequest, StoreError};
use crate::privacy::Privacy;
use crate::save_guard::{
    Answers, Finding, LabelledSecrets, Passed, Refusal, SaveGuard, VariableHome, variable_home,
};
use crate::secret_fields::{is_cleared, keep_apart};
use crate::variables::{NO_NAMES, Sheet, differences_in_the_file, names_set_secretly_by_scripts};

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

#[derive(Debug, Clone, PartialEq, Eq)]
#[must_use]
pub enum MoveOutcome {
    Moved(Vec<VarName>),
    NeedsAnswer(Vec<Finding>),
    Conflict,
}

pub(super) struct Job {
    pub path: DocPath,
    pub document: Document,
    pub edited: SecretMap,
    pub typed_over_scripts: BTreeSet<VarName>,
    pub scripts_wrote_last: BTreeSet<VarName>,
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

enum TakenOut {
    MovedTo(Vec<VarName>),
    EditedMeanwhile,
}

const MOST_SINGLE_CHANGES: usize = 10;

fn keep_the_secrets_apart(
    document: &mut Document,
    edited: &mut SecretMap,
    ready: Option<&ReadyDocument>,
) {
    let nothing = SecretMap::new();
    let stored = ready.map(|ready| &ready.loaded.secrets);
    let before = document.clone();
    keep_apart(document, &before, edited, stored.unwrap_or(&nothing));
}

impl WorkspaceSession {
    pub fn save(
        &self,
        path: &DocPath,
        answers: &Answers,
        actor: &Actor,
    ) -> Result<SaveOutcome, SessionError> {
        self.save_on(&self.current_branch(), path, answers, actor)
    }

    pub fn save_on(
        &self,
        asked_on: &BranchKey,
        path: &DocPath,
        answers: &Answers,
        actor: &Actor,
    ) -> Result<SaveOutcome, SessionError> {
        self.work_on(asked_on, |notices| {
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
                    let labelled = self.secrets_beside(path, open.sheet(before.as_deref()));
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
                scripts_wrote_last: open.draft.scripts_wrote_last.clone(),
                base: open.draft.base,
                answers,
            };
            match self.put(job, notices) {
                Ok(written) => {
                    self.settle_draft(&open, before.as_deref(), &written, notices);
                    self.record_save(path, before.as_deref(), actor, notices);
                    if let Some(before) = &before {
                        let before = &before.loaded.document;
                        let _ = self.forget_certificates_gone_since(before, path);
                    }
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

    pub fn move_out_of_the_draft(
        &self,
        path: &DocPath,
        answers: &Answers,
    ) -> Result<MoveOutcome, SessionError> {
        self.move_out_of_the_draft_on(&self.current_branch(), path, answers)
    }

    pub fn move_out_of_the_draft_on(
        &self,
        asked_on: &BranchKey,
        path: &DocPath,
        answers: &Answers,
    ) -> Result<MoveOutcome, SessionError> {
        self.work_on(asked_on, |notices| {
            if self.follow_git(notices) {
                return Err(SessionError::BranchMoved);
            }
            let taken_out = loop {
                let open = {
                    let state = self.state();
                    let Some(open) = state.drafts.get(path).cloned() else {
                        return Ok(MoveOutcome::Moved(Vec::new()));
                    };
                    if state.is_in_conflict(path) {
                        return Ok(MoveOutcome::Conflict);
                    }
                    open
                };
                match self.take_out(path, open, answers, notices) {
                    Ok(TakenOut::EditedMeanwhile) => {}
                    Ok(TakenOut::MovedTo(names)) => break Ok(names),
                    Err(stopped) => break Err(stopped),
                }
            };
            match taken_out {
                Ok(moved_to) => {
                    notices.push(Notice::DraftChanged(path.clone()));
                    let _ = self.write_what_waits(notices);
                    self.check_sources(notices);
                    Ok(MoveOutcome::Moved(moved_to))
                }
                Err(Stopped::Outcome(outcome)) => {
                    let _ = self.write_what_waits(notices);
                    Ok(match outcome {
                        SaveOutcome::NeedsAnswer(findings) | SaveOutcome::EditByHand(findings) => {
                            MoveOutcome::NeedsAnswer(findings)
                        }
                        SaveOutcome::Saved { .. }
                        | SaveOutcome::NothingToSave
                        | SaveOutcome::Conflict => MoveOutcome::Conflict,
                    })
                }
                Err(Stopped::Failed(error)) => Err(error),
            }
        })
    }

    fn take_out(
        &self,
        path: &DocPath,
        mut open: OpenDraft,
        answers: &Answers,
        notices: &mut Vec<Notice>,
    ) -> Result<TakenOut, Stopped> {
        self.check_that_secrets_are_read(notices)?;
        let ready = self.state().ready(path).cloned();
        let mut document = open.draft.document.clone();
        keep_the_secrets_apart(&mut document, &mut open.edited, ready.as_deref());
        let sheet_document = document.clone();
        let sheet = Sheet {
            document: &sheet_document,
            edited: &open.edited,
            stored: ready.as_ref().map(|ready| &ready.loaded),
            typed_over_scripts: &open.draft.typed_over_scripts,
            scripts_wrote_last: &open.draft.scripts_wrote_last,
        };
        let passed = self.pass_the_guard(path, document, sheet, answers)?;
        self.remember_not_secret(&passed.not_secret)?;
        if !passed.for_the_home.is_empty() {
            self.add_secrets_to(&variable_home(path), &passed.for_the_home, notices)?;
        }
        let document = passed.document.into_inner();
        let mut state = self.state();
        let now = state.drafts.get(path).map(|now| now.revision);
        if now != Some(open.revision) {
            return Ok(TakenOut::EditedMeanwhile);
        }
        state.change_draft(path, |draft| {
            draft.draft.document = document;
            draft.edited = open.edited;
            draft.edited.extend(passed.secrets);
        });
        Ok(TakenOut::MovedTo(passed.moved_to))
    }

    fn pass_the_guard(
        &self,
        path: &DocPath,
        document: Document,
        sheet: Sheet<'_>,
        answers: &Answers,
    ) -> Result<Passed, Stopped> {
        let finder = self.state().finder.clone();
        let labelled = self.secrets_beside(path, sheet);
        let guard = SaveGuard::new(&finder).with_labelled(&labelled);
        let home_path = variable_home(path);
        let is_this_document = home_path == *path;
        let (names_in_use, secrets) = self
            .state()
            .names_and_secrets_of(&home_path, is_this_document.then_some(sheet));
        let home = VariableHome {
            is_this_document,
            names_in_use,
            secrets: &secrets,
        };
        guard
            .pass(document, answers, &home)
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
            })
    }

    pub fn names_of_the_moves(&self, path: &DocPath, findings: &[Finding]) -> Vec<Vec<VarName>> {
        let home_path = variable_home(path);
        let (names_in_use, secrets) = self.state().names_and_secrets_of(&home_path, None);
        let home = VariableHome {
            is_this_document: home_path == *path,
            names_in_use,
            secrets: &secrets,
        };
        SaveGuard::names_of_the_moves(findings, &home)
    }

    pub(super) fn put(&self, mut job: Job, notices: &mut Vec<Notice>) -> Result<Written, Stopped> {
        self.check_that_secrets_are_read(notices)?;
        let ready = self.state().ready(&job.path).cloned();
        keep_the_secrets_apart(&mut job.document, &mut job.edited, ready.as_deref());
        let sheet_document = job.document.clone();
        let sheet = Sheet {
            document: &sheet_document,
            edited: &job.edited,
            stored: ready.as_ref().map(|ready| &ready.loaded),
            typed_over_scripts: &job.typed_over_scripts,
            scripts_wrote_last: &job.scripts_wrote_last,
        };
        let passed = self.pass_the_guard(&job.path, job.document, sheet, &job.answers)?;
        let home_path = variable_home(&job.path);
        self.documents
            .check_writable(&job.path, &passed.document, job.base.as_ref())?;
        self.remember_not_secret(&passed.not_secret)?;
        if !passed.for_the_home.is_empty() {
            self.add_secrets_to(&home_path, &passed.for_the_home, notices)?;
        }
        let mut secrets = sheet.secret_changes(passed.document.get(), passed.secrets.clone());
        let mut locals = sheet.local_changes();
        let removes_a_value = !(secrets.remove.is_empty() && locals.remove.is_empty());
        if removes_a_value && self.is_on_another_branch(&job.path) {
            let removed = std::mem::take(&mut secrets.remove);
            for slot in removed {
                let from_a_script = slot.as_set_by_a_script();
                if from_a_script.is_some_and(|name| sheet.was_changed_by_the_user(&name)) {
                    secrets.remove.insert(slot);
                } else if is_cleared(&slot, sheet.edited) {
                    secrets.set.insert(slot, SecretValue::new(""));
                }
            }
            locals
                .remove
                .retain(|name| sheet.was_changed_by_the_user(name));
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

    pub(super) fn check_that_secrets_are_read(
        &self,
        notices: &mut Vec<Notice>,
    ) -> Result<(), SessionError> {
        self.reload_unread_secrets(notices);
        match self.state().unread_secrets() {
            Some(error) => Err(SessionError::SecretsUnread(error.clone())),
            None => Ok(()),
        }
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
        let sources = self.state().secret_sources();
        let secrets = sources.labelled(Some((path, saving)));
        LabelledSecrets::new(&privacy.finder, privacy.known, secrets)
    }

    pub(super) fn secrets_beside(&self, path: &DocPath, saving: Sheet<'_>) -> LabelledSecrets {
        let elsewhere = self.privacy().secret_names.outside(path);
        self.labelled_secrets(path, saving)
            .with_names_of_others(elsewhere)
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
        let ready = state.ready(path).cloned();
        let hash = ready.as_ref().map(|ready| ready.loaded.hash);
        let not_taken_over = saved.sheet(ready.as_deref()).values_not_taken_over();
        let is_done = saved.without_a_place.is_empty()
            && scripts_left.is_empty()
            && not_taken_over.is_empty();
        match state.drafts.get(path).map(|open| open.revision) {
            Some(revision) if revision == saved.revision => match ready {
                Some(ready) if !is_done => {
                    state.change_draft(path, |open| {
                        open.draft.base = hash;
                        open.draft.document = ready.loaded.document.clone();
                        open.draft.typed_over_scripts.clone_from(scripts_left);
                        open.edited = not_taken_over;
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
        self.work_on_this_branch(|notices| {
            if self.state().drop_draft(path).is_none() {
                return Ok(());
            }
            notices.push(Notice::DraftChanged(path.clone()));
            let document = path.clone();
            self.record_now(actor, |_| Event::DraftDiscarded { document }, notices);
            let is_gone = !self.state().knows(path);
            if is_gone {
                let mut state = self.state();
                state.follow_to(path, None);
                state.change_workspace(|state| crate::tabs::close_everywhere(state, path));
                drop(state);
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
        let differences = page.compare_with_the_file(|before, after| {
            let privacy = self.privacy_from(source);
            let mut changes = variable_changes(before, after, &privacy);
            changes.extend(other_changes(before.document, after.document, &privacy));
            changes.extend(secret_field_changes(before, after, &privacy));
            changes
        });
        differences.unwrap_or_default()
    }

    pub fn changed_variables(&self, path: &DocPath) -> BTreeSet<VarName> {
        let page = self.state().page(path);
        let names = page.compare_with_the_file(|before, after| {
            let differences = differences_in_the_file(before, after).into_iter();
            differences
                .map(|difference| difference.name.into_owned())
                .collect()
        });
        names.unwrap_or_default()
    }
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
            edited: before
                .sheet()
                .secrets_in_use()
                .into_iter()
                .chain(before.sheet().field_secrets_in_use())
                .collect(),
            ..self.clone()
        }
    }
}

impl Page {
    fn compare_with_the_file<T>(
        &self,
        compare: impl FnOnce(Sheet<'_>, Sheet<'_>) -> T,
    ) -> Option<T> {
        let open = self.open.as_ref()?;
        let empty = SecretMap::new();
        let nothing = blank(&open.draft.document);
        let before = self.ready.as_deref().map_or(
            Sheet {
                document: &nothing,
                edited: &empty,
                stored: None,
                typed_over_scripts: &NO_NAMES,
                scripts_wrote_last: &NO_NAMES,
            },
            ReadyDocument::sheet,
        );
        Some(compare(before, open.sheet(self.ready.as_deref())))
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
        Document::Request(_) => Document::Request(Default::default()),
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
    let mut others = other_changes(&before.loaded.document, &after.loaded.document, privacy);
    others.extend(secret_field_changes(before.sheet(), after.sheet(), privacy));
    if differences.len() > MOST_SINGLE_CHANGES {
        let mut changes = variable_changes(before.sheet(), after.sheet(), privacy);
        changes.extend(others);
        return vec![Event::Saved { document, changes }];
    }
    let mut events: Vec<Event> = differences
        .iter()
        .map(|difference| {
            let hide = |value| privacy.hide_value(&difference.name, value);
            Event::VariableChanged {
                document: document.clone(),
                name: privacy.hide_name(&difference.name),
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
            let hide = |value| privacy.hide_value(&difference.name, value);
            Change {
                field: privacy.hide(None, difference.name.as_str()),
                from: difference.from.map(hide),
                to: difference.to.map(hide),
            }
        })
        .collect()
}

fn secret_field_changes(
    before: Sheet<'_>,
    after: Sheet<'_>,
    privacy: &Privacy,
) -> Vec<Change<RedactedText>> {
    let (before, after) = (before.field_secrets_in_use(), after.field_secrets_in_use());
    let slots: BTreeSet<&SecretSlot> = before.keys().chain(after.keys()).collect();
    let changed = slots
        .into_iter()
        .filter(|slot| before.get(*slot) != after.get(*slot));
    changed
        .map(|slot| Change {
            field: privacy.hide(None, slot.as_str()),
            from: before.get(slot).map(|_| RedactedText::hidden()),
            to: after.get(slot).map(|_| RedactedText::hidden()),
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
            names.extend(names_set_secretly_by_scripts(&ready.loaded.secrets));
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
