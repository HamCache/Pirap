use std::collections::BTreeMap;
use std::sync::Arc;

use pirap_domain::{BranchKey, DocPath, LocalMap, SecretMap, SecretValue};

use super::{OpenDraft, State, WorkspaceSession};
use crate::draft_secrets::{hint_of, labelled_name};
use crate::ports::{DraftSecrets, StoreError};
use crate::save_guard::SecretHolder;
use crate::secret_finder::SecretFinder;

#[derive(Default)]
pub(super) struct SecretsInDrafts {
    files: Vec<Arc<DraftSecrets>>,
    unlisted: Option<StoreError>,
}

impl SecretsInDrafts {
    pub fn read(listed: Result<Vec<DraftSecrets>, StoreError>) -> Self {
        match listed {
            Ok(files) => Self {
                files: files.into_iter().map(Arc::new).collect(),
                unlisted: None,
            },
            Err(error) => Self {
                files: Vec::new(),
                unlisted: Some(error),
            },
        }
    }

    fn forget(&mut self, branch: &BranchKey, document: &DocPath) -> bool {
        let before = self.files.len();
        self.files.retain(|file| {
            file.branch.as_ref() != Some(branch) || file.document.as_ref() != Some(document)
        });
        self.files.len() != before
    }
}

impl State {
    pub(super) fn secrets_in_closed_drafts(&self) -> impl Iterator<Item = &Arc<DraftSecrets>> {
        self.secrets_in_drafts.files.iter().filter(|file| {
            let (Some(branch), Some(document)) = (&file.branch, &file.document) else {
                return true;
            };
            let is_open_here = *branch == self.head.branch && self.drafts.contains_key(document);
            let key = (branch.clone(), document.clone());
            let elsewhere = self.drafts_elsewhere.get(&key);
            !is_open_here && elsewhere.is_none_or(OpenDraft::is_written)
        })
    }

    pub(super) fn script_values_labelled_in_closed_drafts(
        &self,
    ) -> impl Iterator<Item = (SecretValue, SecretHolder)> {
        self.secrets_in_closed_drafts().flat_map(move |file| {
            let document = file.document.as_ref();
            let labels = file.secrets.iter().flat_map(BTreeMap::keys);
            labels
                .filter_map(labelled_name)
                .filter_map(move |variable| {
                    let document = document?;
                    let value = self.locals_of(document)?.get(&variable)?;
                    let holder = SecretHolder {
                        document: document.clone(),
                        variable,
                    };
                    Some((SecretValue::new(value), holder))
                })
        })
    }

    pub(super) fn locals_of(&self, document: &DocPath) -> Option<&LocalMap> {
        let private = self.values_without_a_document.get(document);
        match self.ready(document) {
            Some(ready) => Some(&ready.loaded.locals),
            None => private?.as_ref().ok().map(|private| &private.locals),
        }
    }

    pub(super) fn unread_secrets_in_drafts(&self) -> Option<&StoreError> {
        let unread = self
            .secrets_in_closed_drafts()
            .filter_map(|file| file.secrets.as_ref().err());
        let unlisted = self.secrets_in_drafts.unlisted.as_ref().into_iter();
        unlisted.chain(unread).next()
    }

    pub(super) fn draft_was_written(
        &mut self,
        branch: &BranchKey,
        document: &DocPath,
        secrets: SecretMap,
    ) {
        self.secrets_in_drafts.forget(branch, document);
        if !secrets.is_empty() {
            self.secrets_in_drafts.files.push(Arc::new(DraftSecrets {
                document: Some(document.clone()),
                branch: Some(branch.clone()),
                secrets: Ok(secrets),
            }));
        }
        if *branch != self.head.branch {
            self.secrets_changed();
        }
    }

    pub(super) fn draft_was_removed(&mut self, branch: &BranchKey, document: &DocPath) {
        if self.secrets_in_drafts.forget(branch, document) {
            self.secrets_changed();
        }
    }
}

impl WorkspaceSession {
    pub(super) fn reload_secrets_in_drafts(&self) {
        let read = SecretsInDrafts::read(self.documents.list_draft_secrets());
        let mut state = self.state();
        state.secrets_in_drafts = read;
        state.secrets_changed();
    }
}

pub(super) fn known_in_a_draft(file: &DraftSecrets, finder: &SecretFinder) -> Vec<SecretValue> {
    let secrets = file.secrets.iter().flatten();
    secrets
        .flat_map(|(slot, value)| {
            if slot.as_variable().is_some() {
                return vec![value.clone()];
            }
            let text = value.expose();
            let hint = hint_of(slot);
            let parts = finder.parts(hint.as_deref(), text).into_iter();
            parts.map(|part| SecretValue::new(&text[part])).collect()
        })
        .collect()
}

pub(super) fn labelled_in_a_draft(
    file: &DraftSecrets,
) -> impl Iterator<Item = (SecretValue, SecretHolder)> + '_ {
    file.secrets.iter().flatten().filter_map(|(slot, value)| {
        let holder = SecretHolder {
            document: file.document.clone()?,
            variable: slot.as_variable()?,
        };
        Some((value.clone(), holder))
    })
}
