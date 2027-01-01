use std::collections::BTreeSet;
use std::sync::Arc;

use pirap_domain::{
    Actor, ContentHash, DocPath, Document, Event, RedactedText, SecretMap, SecretSlot, SecretValue,
    VarName,
};

use super::place::EditPlace;
use super::{Notice, OpenDraft, ReadyDocument, SessionError, State, WorkspaceSession};
use crate::one_variable::put_variable;
use crate::ports::{LocalChanges, SaveRequest, SecretChanges, StoreError, UndoableSave};
use crate::privacy::Privacy;
use crate::save_guard::{
    Answer, Answers, Finding, Passed, Refusal, Remedy, SaveGuard, SecretHolder, VariableHome,
};
use crate::variables::{SeenValue, VariableEdit};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WhyAsk {
    LooksSecret { copy_of: Option<SecretHolder> },
    SecretElsewhere(DocPath),
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[must_use]
pub enum VariableSaved {
    Saved(VariableUndo),
    NothingToSave,
    NeedsAnswer(WhyAsk),
    ChangedElsewhere,
    IsInADraft,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VariableUndo {
    place: EditPlace,
    name: VarName,
    files: Box<UndoableSave>,
}

impl VariableUndo {
    pub fn document(&self) -> &DocPath {
        self.place.path()
    }

    pub fn name(&self) -> &VarName {
        &self.name
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[must_use]
pub enum VariableUndone {
    Undone,
    ChangedElsewhere,
}

enum Judged {
    Ask(WhyAsk),
    Go(Box<Passed>),
}

struct Typed<'a> {
    name: &'a VarName,
    value: &'a SecretValue,
    answer: Option<Answer>,
}

impl WorkspaceSession {
    pub fn save_variable(
        &self,
        place: &EditPlace,
        name: &VarName,
        value: &SecretValue,
        answer: Option<Answer>,
        actor: &Actor,
    ) -> Result<VariableSaved, SessionError> {
        let typed = Typed {
            name,
            value,
            answer: match actor {
                Actor::Mcp { .. } => Some(Answer::KeepSecret),
                Actor::User | Actor::Git | Actor::Pirap | Actor::Unknown => answer,
            },
        };
        self.work(|notices| {
            self.read_the_place_again(place, notices)?;
            self.check_that_secrets_are_read(notices)?;
            self.save_what_was_typed(place, &typed, actor, notices)
        })
    }

    fn read_the_place_again(
        &self,
        place: &EditPlace,
        notices: &mut Vec<Notice>,
    ) -> Result<(), SessionError> {
        let has_moved = self.follow_git(notices);
        let is_still_here = {
            let state = self.state();
            state.head.branch == state.followed.now(place.branch())
        };
        if has_moved || !is_still_here {
            return Err(SessionError::BranchMoved);
        }
        self.check_that_the_disk_answers(place.path())?;
        self.reload(std::slice::from_ref(place.path()), notices);
        Ok(())
    }

    fn check_that_the_disk_answers(&self, path: &DocPath) -> Result<(), StoreError> {
        match self.documents.load(path) {
            Err(error @ (StoreError::DiskFull | StoreError::Io { .. })) => Err(error),
            Ok(_) | Err(_) => Ok(()),
        }
    }

    fn save_what_was_typed(
        &self,
        place: &EditPlace,
        typed: &Typed<'_>,
        actor: &Actor,
        notices: &mut Vec<Notice>,
    ) -> Result<VariableSaved, SessionError> {
        let path = place.path();
        let now = self.app.clock.now();
        let (before, mut open) = {
            let state = self.state();
            let before = state.ready(path).cloned();
            if before.is_none() && state.documents.contains_key(path) {
                state.expect_ready(path)?;
            }
            if state.a_draft_changes(typed.name, path, before.as_deref()) {
                return Ok(VariableSaved::IsInADraft);
            }
            let open = OpenDraft::new(&state.head.branch, path, before.as_deref(), now)?;
            (before, open)
        };
        if !place.saw_the_same(typed.name, &open, before.as_deref()) {
            return Ok(VariableSaved::ChangedElsewhere);
        }
        let is_new = open.sheet(before.as_deref()).written(typed.name).is_none();
        if is_new && typed.value.expose().is_empty() {
            return Ok(VariableSaved::NothingToSave);
        }
        let (name, value) = (typed.name.clone(), typed.value.clone());
        let edit = if is_new {
            VariableEdit::Add { name, value }
        } else {
            VariableEdit::SetValue { name, value }
        };
        open.edit_variable(before.as_deref(), edit)?;
        if open.sheet(before.as_deref()).is_the_same_as_the_file() {
            return Ok(VariableSaved::NothingToSave);
        }
        let passed = match self.judge(&mut open, before.as_deref(), is_new, typed)? {
            Judged::Ask(why) => return Ok(VariableSaved::NeedsAnswer(why)),
            Judged::Go(passed) => *passed,
        };
        self.remember_not_secret(&passed.not_secret)?;
        let of_the_file = before.as_deref().map(|ready| &ready.loaded.secrets);
        let mut no_longer_used: BTreeSet<_> = of_the_file
            .into_iter()
            .flatten()
            .map(|(slot, _)| slot.clone())
            .collect();
        no_longer_used.retain(|slot: &SecretSlot| {
            let from_a_script = slot.as_set_by_a_script();
            from_a_script.is_some_and(|name| open.draft.typed_over_scripts.contains(&name))
        });
        let request = SaveRequest {
            path: path.clone(),
            document: passed.document,
            secrets: SecretChanges {
                set: open.edited,
                remove: no_longer_used,
            },
            base: open.draft.base,
        };
        let locals = LocalChanges {
            remove: open.draft.typed_over_scripts,
            ..LocalChanges::default()
        };
        let saved = self.documents.save_undoable(request, locals);
        let Some(files) = self.unless_changed_elsewhere(path, saved, notices)? else {
            return Ok(VariableSaved::ChangedElsewhere);
        };
        self.after_a_change(path, typed.name, before.as_deref(), actor, notices);
        Ok(VariableSaved::Saved(VariableUndo {
            place: place.clone(),
            name: typed.name.clone(),
            files: Box::new(files),
        }))
    }

    fn judge(
        &self,
        open: &mut OpenDraft,
        before: Option<&ReadyDocument>,
        is_new: bool,
        typed: &Typed<'_>,
    ) -> Result<Judged, SessionError> {
        let is_plain = |open: &OpenDraft| {
            let written = open.sheet(before).written(typed.name);
            written.is_some_and(|(_, value)| !value.is_secret())
        };
        let label = |open: &mut OpenDraft| {
            open.edit_variable(before, VariableEdit::LabelSecret(typed.name.clone()))
        };
        if is_plain(open)
            && let Some(elsewhere) = self.where_the_name_is_secret(typed.name, &open.draft.path)
        {
            match typed.answer {
                _ if is_new => label(open)?,
                Some(Answer::KeepSecret) => label(open)?,
                Some(Answer::SaveAsItIs | Answer::NotASecret) => {}
                None => return Ok(Judged::Ask(WhyAsk::SecretElsewhere(elsewhere))),
            }
        }
        let mut answers = Answers::default();
        if is_plain(open) {
            let findings = self.findings_in(open, before, typed);
            if let Some(finding) = findings.first() {
                match typed.answer {
                    Some(Answer::KeepSecret) => label(open)?,
                    Some(answer @ (Answer::SaveAsItIs | Answer::NotASecret)) => {
                        answers = Answers::the_same_for(&findings, answer);
                    }
                    None => {
                        let copy_of = finding.copy_of.clone();
                        return Ok(Judged::Ask(WhyAsk::LooksSecret { copy_of }));
                    }
                }
            }
        }
        let passed = self.pass_one_variable(open, before, answers)?;
        Ok(Judged::Go(Box::new(passed)))
    }

    fn where_the_name_is_secret(&self, name: &VarName, here: &DocPath) -> Option<DocPath> {
        let sources = self.state().secret_sources();
        let documents = sources.documents_where_it_is_secret(name);
        let elsewhere = documents.iter().find(|document| *document != here);
        elsewhere.or(documents.first()).cloned()
    }

    fn findings_in(
        &self,
        open: &OpenDraft,
        before: Option<&ReadyDocument>,
        typed: &Typed<'_>,
    ) -> Vec<Finding> {
        let finder = self.state().finder.clone();
        let labelled = self.secrets_beside(&open.draft.path, open.sheet(before));
        let guard = SaveGuard::new(&finder).with_labelled(&labelled);
        let mut findings = guard.inspect(&open.draft.document);
        findings.retain(|finding| {
            finding.remedy == Remedy::LabelAsSecret
                && finding.place == crate::FieldPlace::Variable(typed.name.to_string())
                && finding.text() == *typed.value
        });
        findings
    }

    fn pass_one_variable(
        &self,
        open: &OpenDraft,
        before: Option<&ReadyDocument>,
        answers: Answers,
    ) -> Result<Passed, SessionError> {
        let finder = self.state().finder.clone();
        let labelled = self.secrets_beside(&open.draft.path, open.sheet(before));
        let guard = SaveGuard::new(&finder).with_labelled(&labelled);
        let answers = match before {
            Some(before) => answers.keeping_what_is_saved(guard, &before.loaded.document),
            None => answers,
        };
        let nothing = SecretMap::new();
        let home = VariableHome {
            is_this_document: true,
            names_in_use: BTreeSet::new(),
            secrets: &nothing,
        };
        guard
            .pass(open.draft.document.clone(), &answers, &home)
            .map_err(|refusal| match refusal {
                Refusal::Unanswered(_) | Refusal::CannotMove(_) => SessionError::NameLooksSecret,
                Refusal::TwoVariablesShareAName(name) => SessionError::TwoVariablesShareAName(name),
            })
    }

    fn unless_changed_elsewhere<T>(
        &self,
        path: &DocPath,
        done: Result<T, StoreError>,
        notices: &mut Vec<Notice>,
    ) -> Result<Option<T>, SessionError> {
        match done {
            Ok(done) => Ok(Some(done)),
            Err(error) => {
                if self.check_that_the_disk_answers(path).is_ok() {
                    self.reload(std::slice::from_ref(path), notices);
                }
                match error {
                    StoreError::Conflict { .. } => Ok(None),
                    error => Err(error.into()),
                }
            }
        }
    }

    pub fn undo_variable(
        &self,
        undo: &VariableUndo,
        actor: &Actor,
    ) -> Result<VariableUndone, SessionError> {
        self.work(|notices| {
            self.read_the_place_again(&undo.place, notices)?;
            let path = undo.document();
            let before = self.state().ready(path).cloned();
            let undone = self.documents.undo(&undo.files);
            let undone = self.unless_changed_elsewhere(path, undone, notices)?;
            if undone.is_none() {
                return Ok(VariableUndone::ChangedElsewhere);
            }
            self.after_a_change(path, &undo.name, before.as_deref(), actor, notices);
            Ok(VariableUndone::Undone)
        })
    }

    fn after_a_change(
        &self,
        path: &DocPath,
        name: &VarName,
        before: Option<&ReadyDocument>,
        actor: &Actor,
        notices: &mut Vec<Notice>,
    ) {
        self.read_after_save(path, notices);
        if self.state().carry_into_the_draft(path, name, before) {
            notices.push(Notice::DraftChanged(path.clone()));
        }
        let after = self.state().ready(path).cloned();
        self.record_variable(path, name, before, after.as_deref(), actor, notices);
        let _ = self.write_what_waits(notices);
        self.check_sources(notices);
    }

    fn record_variable(
        &self,
        path: &DocPath,
        name: &VarName,
        before: Option<&ReadyDocument>,
        after: Option<&ReadyDocument>,
        actor: &Actor,
        notices: &mut Vec<Notice>,
    ) {
        let from = before.and_then(|ready| ready.sheet().shown(name));
        let to = after.and_then(|ready| ready.sheet().shown(name));
        let sources = self.state().secret_sources();
        let is_secret = [from, to].into_iter().flatten().any(SeenValue::is_secret)
            || !sources.documents_where_it_is_secret(name).is_empty();
        let event = |privacy: &Privacy| {
            let hide = |value| {
                if is_secret {
                    RedactedText::hidden()
                } else {
                    privacy.hide_value(name, value)
                }
            };
            Event::VariableChanged {
                document: path.clone(),
                name: privacy.hide_name(name),
                from: from.map(hide),
                to: to.map(hide),
            }
        };
        self.record_now(actor, event, notices);
    }
}

fn hash_of(ready: Option<&ReadyDocument>) -> Option<ContentHash> {
    ready.map(|ready| ready.loaded.hash)
}

impl State {
    fn a_draft_changes(
        &self,
        name: &VarName,
        path: &DocPath,
        ready: Option<&ReadyDocument>,
    ) -> bool {
        let open = self.drafts.get(path);
        open.is_some_and(|open| open.sheet(ready).changes_the_variable(name))
    }

    fn carry_into_the_draft(
        &mut self,
        path: &DocPath,
        name: &VarName,
        before: Option<&ReadyDocument>,
    ) -> bool {
        if !self.drafts.contains_key(path) {
            return false;
        }
        let is_changed_there = self.a_draft_changes(name, path, before);
        let after = self.ready(path).cloned();
        self.change_draft(path, |open| {
            if open.draft.base == hash_of(before) {
                open.draft.base = hash_of(after.as_deref());
            }
            let in_the_file = after.as_ref().map(|after: &Arc<ReadyDocument>| {
                let document: &Document = &after.loaded.document;
                document.variables()
            });
            if !is_changed_there && let Some(variables) = open.draft.document.variables_mut() {
                put_variable(variables, name, in_the_file.unwrap_or_default());
            }
        });
        let is_the_file = |open| self.is_the_file(open, after.as_deref());
        if self.drafts.get(path).is_some_and(is_the_file) {
            self.drop_draft(path);
        }
        true
    }
}
