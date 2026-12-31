use std::collections::BTreeSet;

use pirap_domain::{
    BranchInfo, BranchKey, DocPath, LabelledNames, LabelsOfBranches, SecretValue, VarName,
};

use super::{Entry, Notice, ReadyDocument, State, WorkspaceSession};
use crate::ports::StoreError;
use crate::save_guard::SecretHolder;

#[derive(Default)]
pub(super) struct Labels {
    known: LabelsOfBranches,
    to_write: BTreeSet<BranchKey>,
    stay_in_memory: bool,
}

impl Labels {
    fn put(&mut self, branch: &BranchKey, names: LabelledNames) {
        let before = self.known.clone();
        self.known.put(branch.clone(), names);
        if self.known != before {
            self.to_write.insert(branch.clone());
        }
    }

    fn take_from_disk(&mut self, mut on_disk: LabelsOfBranches) -> bool {
        for branch in &self.to_write {
            let names = self.known.of(branch).cloned().unwrap_or_default();
            on_disk.put(branch.clone(), names);
        }
        let is_changed = self.known != on_disk;
        self.known = on_disk;
        is_changed
    }
}

fn labelled_in(ready: &ReadyDocument) -> BTreeSet<VarName> {
    let variables = ready.loaded.document.variables().iter();
    let labelled = variables.filter(|variable| variable.is_secret());
    labelled.map(|variable| variable.name.clone()).collect()
}

impl State {
    pub(super) fn labels_were_loaded(&mut self, is_complete: bool) {
        let branch = self.head.branch.clone();
        let mut before = self.labels.known.of(&branch).cloned().unwrap_or_default();
        let mut names = LabelledNames::new();
        for (path, entry) in &self.documents {
            let labelled = match entry {
                Entry::Ready(ready) => labelled_in(ready),
                Entry::Broken(_) => before.remove(path).unwrap_or_default(),
            };
            before.remove(path);
            names.insert(path.clone(), labelled);
        }
        if !is_complete {
            names.extend(before);
        }
        self.labels.put(&branch, names);
    }

    pub(super) fn labels_were_saved(&mut self, path: &DocPath) {
        self.change_labels(path, |names, now| *names = now);
    }

    pub(super) fn labels_were_seen(&mut self, path: &DocPath) {
        self.change_labels(path, |names, now| names.extend(now));
    }

    fn change_labels(
        &mut self,
        path: &DocPath,
        change: impl FnOnce(&mut BTreeSet<VarName>, BTreeSet<VarName>),
    ) {
        let now = match self.documents.get(path) {
            Some(Entry::Ready(ready)) => labelled_in(ready),
            Some(Entry::Broken(_)) => return,
            None => BTreeSet::new(),
        };
        let branch = self.head.branch.clone();
        let known = self.labels.known.of(&branch);
        let before = known.and_then(|names| names.get(path));
        let before = before.cloned().unwrap_or_default();
        let mut after = before.clone();
        change(&mut after, now);
        if after != before {
            let mut names = known.cloned().unwrap_or_default();
            names.insert(path.clone(), after);
            self.labels.put(&branch, names);
        }
    }

    pub(super) fn forget_labels_of_gone_branches(&mut self, there: &[BranchInfo]) {
        let is_there = |branch: &BranchKey| match branch {
            BranchKey::Named(name) => there.iter().any(|found| found.name == *name),
            BranchKey::Detached(_) | BranchKey::NoGit => true,
        };
        if there.is_empty() || !is_there(&self.head.branch) {
            return;
        }
        let known = self.labels.known.branches();
        let gone: Vec<BranchKey> = known.filter(|branch| !is_there(branch)).cloned().collect();
        for branch in &gone {
            self.labels.put(branch, LabelledNames::new());
        }
        if !gone.is_empty() {
            self.secrets_changed();
        }
    }

    fn labels_failed(&mut self, error: StoreError, notices: &mut Vec<Notice>) {
        let is_newer = matches!(error, StoreError::NewerFormat { .. });
        if !(is_newer && self.labels.stay_in_memory) {
            notices.push(Notice::Trouble(error.into()));
        }
        self.labels.stay_in_memory |= is_newer;
    }

    pub(super) fn script_values_labelled_on_other_branches(
        &self,
    ) -> impl Iterator<Item = (SecretValue, SecretHolder)> {
        let labels = self.labels.known.iter();
        labels.filter_map(|(branch, document, variable)| {
            if *branch == self.head.branch && self.ready(document).is_some() {
                return None;
            }
            let value = self.locals_of(document)?.get(variable)?;
            let holder = SecretHolder {
                document: document.clone(),
                variable: variable.clone(),
            };
            Some((SecretValue::new(value), holder))
        })
    }
}

impl WorkspaceSession {
    pub(super) fn read_labels(&self, notices: &mut Vec<Notice>) {
        let on_disk = self.documents.load_labels();
        let mut state = self.state();
        match on_disk {
            Ok(on_disk) => {
                if state.labels.take_from_disk(on_disk) {
                    state.secrets_changed();
                }
            }
            Err(error) => state.labels_failed(error, notices),
        }
    }

    pub(super) fn write_labels(&self, notices: &mut Vec<Notice>) -> Result<(), StoreError> {
        let changed: Vec<(BranchKey, LabelledNames)> = {
            let mut state = self.state();
            if state.labels.stay_in_memory {
                return Ok(());
            }
            let to_write = std::mem::take(&mut state.labels.to_write).into_iter();
            to_write
                .map(|branch| {
                    let names = state.labels.known.of(&branch).cloned();
                    (branch, names.unwrap_or_default())
                })
                .collect()
        };
        if changed.is_empty() {
            return Ok(());
        }
        let written = self.documents.change_labels(&|labels| {
            for (branch, names) in &changed {
                labels.put(branch.clone(), names.clone());
            }
        });
        let mut state = self.state();
        match written {
            Ok(on_disk) => {
                if state.labels.take_from_disk(on_disk) {
                    state.secrets_changed();
                }
                Ok(())
            }
            Err(error) => {
                let branches = changed.into_iter().map(|(branch, _)| branch);
                state.labels.to_write.extend(branches);
                if matches!(error, StoreError::NewerFormat { .. }) {
                    state.labels_failed(error, notices);
                    return Ok(());
                }
                Err(error)
            }
        }
    }
}
