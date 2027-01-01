use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use pirap_domain::{
    BranchKey, DocPath, LabelsOfBranches, LocalMap, SecretMap, SecretSlot, SecretValue, VarName,
};

use super::cookies::CookieValues;
use super::secrets_in_drafts::known_in_a_draft;
use super::vault::VaultSeen;
use super::{Entry, OpenDraft, ReadyDocument, State, secret_texts};
use crate::document_fields::variable_name_from;
use crate::draft_secrets::labelled_name;
use crate::ports::{DraftSecrets, PrivateValues};
use crate::privacy::SecretNames;
use crate::save_guard::SecretHolder;
use crate::secret_fields::{LeftWithAuth, typed_in};
use crate::secret_finder::SecretFinder;
use crate::variables::Sheet;

pub(super) struct SecretSources {
    shown_branch: BranchKey,
    ready: BTreeMap<DocPath, Arc<ReadyDocument>>,
    without_a_document: BTreeMap<DocPath, Arc<PrivateValues>>,
    drafts: BTreeMap<DocPath, OpenDraft>,
    waiting_elsewhere: Vec<OpenDraft>,
    left_with_auth: Vec<(DocPath, LeftWithAuth)>,
    in_closed_drafts: Vec<Arc<DraftSecrets>>,
    labels_of_branches: Arc<LabelsOfBranches>,
    cookies_seen: CookieValues,
    vault_seen: VaultSeen,
}

struct Label<'a> {
    document: &'a DocPath,
    variable: VarName,
    value: Option<SecretValue>,
}

impl State {
    pub(super) fn secret_sources(&self) -> SecretSources {
        let ready = self
            .documents
            .iter()
            .filter_map(|(path, entry)| match entry {
                Entry::Ready(ready) => Some((path.clone(), ready.clone())),
                Entry::Broken(_) => None,
            });
        let private = self.values_without_a_document.iter();
        let private = private.filter_map(|(path, read)| Some((path.clone(), read.clone().ok()?)));
        let waiting = self.waiting_elsewhere().map(|(_, open)| open.clone());
        let left_with_auth = self.left_with_auth.iter();
        let left_with_auth = left_with_auth.map(|((_, path), left)| (path.clone(), left.clone()));
        SecretSources {
            shown_branch: self.head.branch.clone(),
            ready: ready.collect(),
            without_a_document: private.collect(),
            drafts: self.drafts.clone(),
            waiting_elsewhere: waiting.collect(),
            left_with_auth: left_with_auth.collect(),
            in_closed_drafts: self.secrets_in_closed_drafts().cloned().collect(),
            labels_of_branches: self.labels.known(),
            cookies_seen: self.cookies_seen.clone(),
            vault_seen: self.vault_seen.clone(),
        }
    }
}

impl SecretSources {
    pub(super) fn labelled(
        &self,
        saving: Option<(&DocPath, Sheet<'_>)>,
    ) -> Vec<(SecretValue, SecretHolder)> {
        let holder = |document: &DocPath, variable| SecretHolder {
            document: document.clone(),
            variable,
        };
        let mut found = Vec::new();
        for label in self.labels(saving) {
            let locals = self.locals_of(label.document);
            let from_a_script = locals.and_then(|locals| locals.get(&label.variable));
            let from_a_script = from_a_script.map(|value| SecretValue::new(value.text()));
            let holder = holder(label.document, label.variable);
            let values = label.value.into_iter().chain(from_a_script);
            found.extend(values.map(|value| (value, holder.clone())));
        }
        for (document, sheet) in self.sheets(saving) {
            let in_use = sheet
                .field_secrets_in_use()
                .into_iter()
                .chain(sheet.token())
                .chain(typed_in(sheet.document))
                .chain(sheet.secrets_from_scripts_in_use());
            let secret = in_use.filter(|(slot, _)| slot.holds_a_secret());
            found.extend(secret.map(|(slot, value)| {
                let from_a_script = slot.as_set_by_a_script();
                let name = from_a_script.unwrap_or_else(|| variable_name_from(slot.as_str()));
                (value, holder(document, name))
            }));
        }
        let closed = self.in_closed_drafts.iter().filter_map(|file| {
            let document = file.document.as_ref()?;
            Some((document, file.secrets.as_ref().ok()?))
        });
        for (document, secrets) in closed {
            let of_fields = secrets.iter().filter(|(slot, _)| {
                (slot.is_of_a_field() || slot.is_of_a_token()) && slot.holds_a_secret()
            });
            found.extend(of_fields.map(|(slot, value)| {
                let name = variable_name_from(slot.as_str());
                (value.clone(), holder(document, name))
            }));
        }
        found.extend(self.left_secrets().map(|(document, slot, value)| {
            let name = variable_name_from(slot.as_str());
            (value.clone(), holder(document, name))
        }));
        let kept = self.kept_for_others(saving);
        found.extend(kept.map(|(document, variable, value)| (value, holder(document, variable))));
        found
    }

    fn left_secrets(&self) -> impl Iterator<Item = (&DocPath, &SecretSlot, &SecretValue)> {
        let drafts = self.drafts.values().chain(&self.waiting_elsewhere);
        let in_drafts = drafts.map(|open| (&open.draft.path, &open.left_with_auth));
        let beside = self.left_with_auth.iter().map(|(path, left)| (path, left));
        in_drafts.chain(beside).flat_map(|(path, left)| {
            let values = left.edits().flatten();
            let secret = values.filter(|(slot, _)| slot.is_of_a_field() && slot.holds_a_secret());
            secret.map(move |(slot, value)| (path, slot, value))
        })
    }

    pub(super) fn names(&self) -> SecretNames {
        let labels = self.labels(None).into_iter();
        let labelled = labels.map(|label| (label.variable, label.document.clone()));
        let kept = self.ready.iter().flat_map(|(document, ready)| {
            let names = ready.loaded.secrets.keys();
            let names = names.filter_map(SecretSlot::as_variable);
            names.map(|name| (name, document.clone()))
        });
        labelled.chain(kept).collect()
    }

    pub(super) fn documents_where_it_is_secret(&self, name: &VarName) -> BTreeSet<DocPath> {
        self.names().documents_with(name)
    }

    pub(super) fn secrets(&self, finder: &SecretFinder) -> Vec<SecretValue> {
        let labelled = self.labelled(None).into_iter().map(|(value, _)| value);
        let in_files = self.ready.values().flat_map(|ready| {
            let kept = values_that_are_secret(&ready.loaded.secrets);
            kept.chain(&ready.secrets_in_plain_text).cloned()
        });
        let drafts = self.drafts.values().chain(&self.waiting_elsewhere);
        let in_drafts = drafts.flat_map(|open| {
            let kept = values_that_are_secret(&open.edited).chain(open.without_a_place.values());
            let typed = secret_texts(&open.draft.document, finder);
            kept.cloned().chain(typed)
        });
        let without_a_document = self.without_a_document.values().flat_map(|private| {
            let guessed = secret_script_values(&private.locals, &private.secrets, finder);
            let kept = values_that_are_secret(&private.secrets);
            kept.cloned().chain(guessed)
        });
        let in_closed_drafts = self.in_closed_drafts.iter();
        labelled
            .chain(in_files)
            .chain(in_drafts)
            .chain(without_a_document)
            .chain(in_closed_drafts.flat_map(|file| known_in_a_draft(file, finder)))
            .chain(self.cookies_seen.secrets(finder))
            .chain(self.vault_seen.secrets(finder))
            .collect()
    }

    fn sheets<'a>(
        &'a self,
        saving: Option<(&'a DocPath, Sheet<'a>)>,
    ) -> impl Iterator<Item = (&'a DocPath, Sheet<'a>)> {
        let is_saved_now = move |path: &DocPath| saving.is_some_and(|(saved, _)| saved == path);
        let files = self.ready.iter().map(|(path, ready)| (path, ready.sheet()));
        let files = files.filter(move |(path, _)| !is_saved_now(path));
        let drafts = self.drafts.values().chain(&self.waiting_elsewhere);
        let drafts = drafts.map(|open| {
            let path = &open.draft.path;
            (path, open.sheet(self.ready.get(path).map(Arc::as_ref)))
        });
        saving.into_iter().chain(files).chain(drafts)
    }

    fn labels<'a>(&'a self, saving: Option<(&'a DocPath, Sheet<'a>)>) -> Vec<Label<'a>> {
        let in_sheets = self.sheets(saving).flat_map(|(document, sheet)| {
            let labelled = sheet.document.variables().iter().filter(|v| v.is_secret());
            labelled.map(move |variable| Label {
                document,
                variable: variable.name.clone(),
                value: sheet.secret(&variable.name).cloned(),
            })
        });
        let without_a_document = self.without_a_document.iter();
        let without_a_document = without_a_document.flat_map(|(document, private)| {
            private.secrets.iter().filter_map(move |(slot, value)| {
                Some(Label {
                    document,
                    variable: slot.as_variable()?,
                    value: Some(value.clone()),
                })
            })
        });
        let in_closed_drafts = self.in_closed_drafts.iter().flat_map(|file| {
            let secrets = file.secrets.iter().flatten();
            secrets.filter_map(|(slot, value)| {
                Some(Label {
                    document: file.document.as_ref()?,
                    variable: labelled_name(slot)?,
                    value: slot.as_variable().map(|_| value.clone()),
                })
            })
        });
        let of_branches = self.labels_of_branches.iter();
        let of_branches = of_branches.filter(|(branch, document, _)| {
            **branch != self.shown_branch || !self.ready.contains_key(*document)
        });
        let of_branches = of_branches.map(|(_, document, variable)| Label {
            document,
            variable: variable.clone(),
            value: None,
        });
        in_sheets
            .chain(without_a_document)
            .chain(in_closed_drafts)
            .chain(of_branches)
            .collect()
    }

    fn kept_for_others<'a>(
        &'a self,
        saving: Option<(&'a DocPath, Sheet<'a>)>,
    ) -> impl Iterator<Item = (&'a DocPath, VarName, SecretValue)> {
        let of_another_branch = self.ready.iter().flat_map(move |(document, ready)| {
            let sheet = saving.filter(|(saved, _)| *saved == document);
            let sheet = sheet.map_or(ready.sheet(), |(_, sheet)| sheet);
            let kept = sheet.secrets_labelled_elsewhere();
            kept.map(move |(variable, value)| (document, variable, value))
        });
        let without_a_variable = self.without_a_document.iter();
        let without_a_variable = without_a_variable.flat_map(|(document, private)| {
            let slots = private.secrets.iter();
            let slots =
                slots.filter(|(slot, _)| slot.as_variable().is_none() && slot.holds_a_secret());
            slots.map(move |(slot, value)| {
                let name = variable_name_from(slot.as_str());
                (document, name, value.clone())
            })
        });
        of_another_branch.chain(without_a_variable)
    }

    fn locals_of(&self, document: &DocPath) -> Option<&LocalMap> {
        let ready = self.ready.get(document).map(|ready| &ready.loaded.locals);
        ready.or_else(|| Some(&self.without_a_document.get(document)?.locals))
    }
}

fn values_that_are_secret(secrets: &SecretMap) -> impl Iterator<Item = &SecretValue> {
    let secret = secrets.iter().filter(|(slot, _)| slot.holds_a_secret());
    secret.map(|(_, value)| value)
}

pub(super) fn secret_parts_of(name: &str, text: &str, finder: &SecretFinder) -> Vec<SecretValue> {
    let parts = finder.parts(Some(name), text).into_iter();
    parts.map(|part| SecretValue::new(&text[part])).collect()
}

pub(super) fn secret_script_values(
    locals: &LocalMap,
    secrets: &SecretMap,
    finder: &SecretFinder,
) -> Vec<SecretValue> {
    let plain = locals.iter();
    let plain =
        plain.flat_map(|(name, value)| secret_parts_of(name.as_str(), value.text(), finder));
    let secret = secrets.iter().filter_map(|(slot, value)| {
        let name = slot.as_set_by_a_script()?;
        Some(secret_parts_of(name.as_str(), value.expose(), finder))
    });
    plain.chain(secret.flatten()).collect()
}
