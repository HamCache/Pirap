use std::collections::BTreeSet;
use std::sync::Arc;

use pirap_domain::{Actor, DocPath, Document, HeaderEntry, HeaderSet, SecretMap, Workspace};

use super::saving::{Job, SaveOutcome, Stopped};
use super::{Notice, ReadyDocument, SessionError, WorkspaceSession};
use crate::save_guard::{Answers, SaveGuard};
use crate::variables::Sheet;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HeaderSetAt {
    pub position: usize,
    pub name: String,
}

impl WorkspaceSession {
    pub fn save_header_set(
        &self,
        name: &str,
        headers: Vec<HeaderEntry>,
        answers: &Answers,
        actor: &Actor,
    ) -> Result<SaveOutcome, SessionError> {
        self.change_header_sets(answers, actor, |sets| {
            let name = free_name(sets, name, None)?;
            sets.push(HeaderSet {
                name,
                headers,
                extra: Default::default(),
            });
            Ok(())
        })
    }

    pub fn replace_header_set(
        &self,
        at: &HeaderSetAt,
        headers: Vec<HeaderEntry>,
        answers: &Answers,
        actor: &Actor,
    ) -> Result<SaveOutcome, SessionError> {
        self.change_header_sets(answers, actor, |sets| {
            let position = position_of(sets, at)?;
            let set = &mut sets[position];
            set.headers = keeping_unknown_fields(headers, &set.headers);
            Ok(())
        })
    }

    pub fn rename_header_set(
        &self,
        at: &HeaderSetAt,
        new_name: &str,
        answers: &Answers,
        actor: &Actor,
    ) -> Result<SaveOutcome, SessionError> {
        self.change_header_sets(answers, actor, |sets| {
            let renamed = position_of(sets, at)?;
            sets[renamed].name = free_name(sets, new_name, Some(renamed))?;
            Ok(())
        })
    }

    pub fn delete_header_set(
        &self,
        at: &HeaderSetAt,
        answers: &Answers,
        actor: &Actor,
    ) -> Result<SaveOutcome, SessionError> {
        self.change_header_sets(answers, actor, |sets| {
            sets.remove(position_of(sets, at)?);
            Ok(())
        })
    }

    fn change_header_sets(
        &self,
        answers: &Answers,
        actor: &Actor,
        change: impl FnOnce(&mut Vec<HeaderSet>) -> Result<(), SessionError>,
    ) -> Result<SaveOutcome, SessionError> {
        self.work_on_this_branch(|notices| {
            if self.follow_git(notices) {
                return Err(SessionError::BranchMoved);
            }
            let path = DocPath::workspace();
            let before = self.workspace_file(&path)?;
            let stored = before.as_ref().map(|ready| &ready.loaded);
            let blank = Document::Workspace(Workspace::default());
            let saved = stored.map_or(&blank, |loaded| &loaded.document);
            let mut document = saved.clone();
            let Document::Workspace(Workspace { header_sets, .. }) = &mut document else {
                return Err(SessionError::NotOpen(path));
            };
            change(header_sets)?;
            if document == *saved {
                return Ok(SaveOutcome::NothingToSave);
            }
            let job = Job {
                path: path.clone(),
                base: stored.map(|loaded| loaded.hash),
                answers: self.answers_for_workspace(&document, stored, answers, actor),
                document,
                edited: SecretMap::new(),
                typed_over_scripts: BTreeSet::new(),
                scripts_wrote_last: BTreeSet::new(),
            };
            let outcome = self.put_header_sets(job, notices)?;
            if matches!(outcome, SaveOutcome::Saved { .. }) {
                self.record_save(&path, before.as_deref(), actor, notices);
            }
            let _ = self.write_what_waits(notices);
            Ok(outcome)
        })
    }

    fn workspace_file(&self, path: &DocPath) -> Result<Option<Arc<ReadyDocument>>, SessionError> {
        match self.state().expect_ready(path) {
            Ok(ready) => Ok(Some(ready)),
            Err(SessionError::NotOpen(_)) => Ok(None),
            Err(error) => Err(error),
        }
    }

    fn answers_for_workspace(
        &self,
        document: &Document,
        stored: Option<&crate::ports::LoadedDocument>,
        given: &Answers,
        actor: &Actor,
    ) -> Answers {
        let finder = self.state().finder.clone();
        let (nothing, no_names) = (SecretMap::new(), BTreeSet::new());
        let sheet = Sheet {
            document,
            edited: &nothing,
            stored,
            typed_over_scripts: &no_names,
            scripts_wrote_last: &no_names,
        };
        let labelled = self.secrets_beside(&DocPath::workspace(), sheet);
        let guard = SaveGuard::new(&finder).with_labelled(&labelled);
        match actor {
            Actor::Mcp { .. } => {
                guard.answer_without_asking(document, stored.map(|loaded| &loaded.document))
            }
            Actor::User | Actor::Git | Actor::Pirap | Actor::Unknown => {
                let blank = Document::Workspace(Workspace::default());
                let saved = stored.map_or(&blank, |loaded| &loaded.document);
                given.clone().keeping_what_is_saved(guard, saved)
            }
        }
    }

    fn put_header_sets(
        &self,
        job: Job,
        notices: &mut Vec<Notice>,
    ) -> Result<SaveOutcome, SessionError> {
        match self.put(job, notices) {
            Ok(written) => Ok(SaveOutcome::Saved {
                labelled: written.passed.labelled,
                moved_to: written.passed.moved_to,
            }),
            Err(Stopped::Outcome(outcome)) => Ok(outcome),
            Err(Stopped::Failed(error)) => Err(error),
        }
    }
}

fn free_name(
    sets: &[HeaderSet],
    name: &str,
    own_position: Option<usize>,
) -> Result<String, SessionError> {
    let name = name.trim();
    if name.is_empty() {
        return Err(SessionError::HeaderSetNameEmpty);
    }
    let is_used = sets
        .iter()
        .enumerate()
        .any(|(position, set)| Some(position) != own_position && set.name.trim() == name);
    if is_used {
        return Err(SessionError::HeaderSetNameTaken);
    }
    Ok(name.to_owned())
}

fn position_of(sets: &[HeaderSet], at: &HeaderSetAt) -> Result<usize, SessionError> {
    let found = sets.get(at.position).filter(|set| set.name == at.name);
    found
        .map(|_| at.position)
        .ok_or(SessionError::NoSuchHeaderSet)
}

fn keeping_unknown_fields(mut headers: Vec<HeaderEntry>, old: &[HeaderEntry]) -> Vec<HeaderEntry> {
    let mut unclaimed: Vec<&HeaderEntry> = old.iter().collect();
    for header in &mut headers {
        let Some(position) = unclaimed.iter().position(|old| old.name == header.name) else {
            continue;
        };
        for (key, value) in &unclaimed.remove(position).extra {
            header
                .extra
                .entry(key.clone())
                .or_insert_with(|| value.clone());
        }
    }
    headers
}
