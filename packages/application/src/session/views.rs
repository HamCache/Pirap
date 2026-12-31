use std::collections::BTreeMap;
use std::sync::Arc;

use pirap_domain::{
    BranchInfo, BranchKey, DocKind, DocPath, Head, ImportKind, SecretValue, TabMenu, TabSet,
    Timestamp,
};

use super::place::EditPlace;
use super::saving::count_other_changes;
use super::{Entry, HistoryWaiting, SessionError, SourceState, State, WorkspaceSession};
use crate::ports::{SkippedFile, StoreError};
use crate::variables::{Sheet, VariableRow, differences_in_the_file};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Conflict {
    ChangedElsewhere,
    DeletedElsewhere,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DraftView {
    pub changes: usize,
    pub changed_at: Timestamp,
    pub conflict: Option<Conflict>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceView {
    pub key: String,
    pub kind: ImportKind,
    pub path: String,
    pub group: Option<String>,
    pub state: SourceState,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DocumentSummary {
    pub path: DocPath,
    pub title: String,
    pub variables: usize,
    pub draft: Option<DraftView>,
    pub changed_sources: usize,
    pub unconfirmed_sources: usize,
    pub problem: Option<StoreError>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DocumentView {
    pub place: EditPlace,
    pub summary: DocumentSummary,
    pub rows: Vec<VariableRow>,
    pub sources: Vec<SourceView>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Overview {
    pub head: Head,
    pub environments: Vec<DocumentSummary>,
    pub active_environment: Option<DocPath>,
    pub tabs: BTreeMap<TabMenu, TabSet>,
    pub drafts_by_branch: BTreeMap<BranchKey, usize>,
    pub skipped: Vec<SkippedFile>,
    pub history_waiting: Option<HistoryWaiting>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BranchPanel {
    pub head: Head,
    pub branches: Vec<BranchInfo>,
    pub drafts_by_branch: BTreeMap<BranchKey, usize>,
    pub must_commit_ignore_line: bool,
}

impl WorkspaceSession {
    pub fn overview(&self) -> Overview {
        let state = self.state();
        let mut environments: Vec<DocumentSummary> = state
            .documents
            .keys()
            .chain(state.drafts.keys())
            .filter(|path| path.kind() == DocKind::Environment)
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter()
            .map(|path| state.summary(path))
            .collect();
        environments.sort_by_key(|summary| (summary.title.to_lowercase(), summary.path.clone()));
        Overview {
            head: state.head.clone(),
            environments,
            active_environment: state.active_environment().cloned(),
            tabs: state.workspace.open_tabs.clone(),
            drafts_by_branch: state.drafts_by_branch(),
            skipped: state.skipped.clone(),
            history_waiting: state.history_waiting,
        }
    }

    pub fn document(&self, path: &DocPath) -> Option<DocumentView> {
        let state = self.state();
        if !state.knows(path) {
            return None;
        }
        let ready = state.ready(path).cloned();
        Some(DocumentView {
            place: EditPlace::new(state.head.branch.clone(), path.clone(), ready),
            summary: state.summary(path),
            rows: state
                .sheet(path)
                .map(|sheet| sheet.rows(&state.finder))
                .unwrap_or_default(),
            sources: state.sources.get(path).cloned().unwrap_or_default(),
        })
    }

    pub fn texts_without_a_place(&self, path: &DocPath) -> Vec<SecretValue> {
        let state = self.state();
        let texts = state.drafts.get(path).map(|open| &open.without_a_place);
        texts
            .into_iter()
            .flat_map(|texts| texts.values().cloned())
            .collect()
    }

    pub fn branch_panel(&self) -> Result<BranchPanel, SessionError> {
        let branches = self.git.branches()?;
        let must_commit_ignore_line = self.git.has_uncommitted_ignore_line()?;
        let mut state = self.state();
        state.forget_labels_of_gone_branches(&branches);
        Ok(BranchPanel {
            head: state.head.clone(),
            branches,
            drafts_by_branch: state.drafts_by_branch(),
            must_commit_ignore_line,
        })
    }
}

impl State {
    fn summary(&self, path: &DocPath) -> DocumentSummary {
        let sheet = self.sheet(path);
        let sources = self.sources.get(path).into_iter().flatten();
        let title = sheet.map_or(path.file_stem(), |sheet| sheet.document.title(path));
        DocumentSummary {
            path: path.clone(),
            title: title.to_owned(),
            variables: sheet.map_or(0, |sheet| sheet.document.variables().len()),
            draft: self.draft_view(path),
            changed_sources: sources
                .clone()
                .filter(|source| matches!(source.state, SourceState::Changed { .. }))
                .count(),
            unconfirmed_sources: sources
                .filter(|source| source.state == SourceState::Unconfirmed)
                .count(),
            problem: match self.documents.get(path) {
                Some(Entry::Broken(error)) => Some(error.clone()),
                Some(Entry::Ready(_)) | None => None,
            },
        }
    }

    pub(super) fn draft_view(&self, path: &DocPath) -> Option<DraftView> {
        let open = self.drafts.get(path)?;
        let ready = self.ready(path).map(Arc::as_ref);
        let after = open.sheet(ready);
        let changes = ready.map_or(after.document.variables().len(), |ready| {
            let before = Sheet::of_the_file(&ready.loaded);
            differences_in_the_file(before, after).len()
                + count_other_changes(before.document, after.document)
        });
        let conflict = self.is_in_conflict(path).then_some(match ready {
            Some(_) => Conflict::ChangedElsewhere,
            None => Conflict::DeletedElsewhere,
        });
        Some(DraftView {
            changes: changes.max(1),
            changed_at: open.draft.changed_at,
            conflict,
        })
    }

    fn drafts_by_branch(&self) -> BTreeMap<BranchKey, usize> {
        let on_disk = self
            .drafts_on_disk
            .keys()
            .filter(|(branch, _)| *branch != self.head.branch);
        let here = self
            .drafts
            .keys()
            .map(|path| (self.head.branch.clone(), path.clone()));
        let keys: std::collections::BTreeSet<_> = on_disk
            .chain(self.waiting_elsewhere().map(|(key, _)| key))
            .cloned()
            .chain(here)
            .collect();
        keys.into_iter()
            .fold(BTreeMap::new(), |mut counts, (branch, _)| {
                *counts.entry(branch).or_default() += 1;
                counts
            })
    }
}
