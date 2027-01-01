use std::collections::{BTreeMap, BTreeSet};

use pirap_domain::{
    BranchKey, ContentHash, DocPath, Document, SecretValue, Variable, WorkspaceState,
};

use super::super::{LoadedEntry, Notice, OpenDraft, State, WorkspaceSession};
use super::plan::{Regrouped, Relocation, order_in};
use crate::document_fields::{with_other_names, with_other_names_in};

type Hashes = BTreeMap<DocPath, ContentHash>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MovedItem {
    pub branch: BranchKey,
    from: DocPath,
    to: DocPath,
}

impl MovedItem {
    pub fn target_of(&self, path: &DocPath) -> Option<DocPath> {
        path.moved_with(&self.from, &self.to)
    }
}

#[derive(Debug, Clone)]
pub(in crate::session) struct Departure {
    branch: BranchKey,
    from: DocPath,
    to: Option<DocPath>,
}

impl State {
    pub(in crate::session) fn follow_to(&mut self, from: &DocPath, to: Option<&DocPath>) {
        self.moves_followed.push(Departure {
            branch: self.head.branch.clone(),
            from: from.clone(),
            to: to.cloned(),
        });
    }

    fn place_now(&self, logged: &DocPath, moves_seen: usize) -> Option<DocPath> {
        let later = self.moves_followed.iter().skip(moves_seen);
        let mut here = later.filter(|one| one.branch == self.head.branch);
        let now = here.try_fold(logged.clone(), |path, one| {
            if path != one.from && !one.from.holds(&path) {
                return Some(path);
            }
            path.moved_with(&one.from, one.to.as_ref()?)
        })?;
        self.knows(&now).then_some(now)
    }

    fn hashes_of(&self, paths: &BTreeSet<DocPath>) -> Hashes {
        let ready = paths
            .iter()
            .filter_map(|path| Some((path.clone(), self.ready(path)?.loaded.hash)));
        ready.collect()
    }

    fn move_drafts(&mut self, relocation: &Relocation, before: &Hashes) -> Vec<DocPath> {
        let moving = self.drafts.keys();
        let moving: Vec<(DocPath, DocPath)> = moving
            .filter_map(|path| Some((path.clone(), relocation.target_of(path)?)))
            .filter(|(from, to)| from != to)
            .collect();
        for (from, to) in &moving {
            if let Some(open) = self.drafts.remove(from) {
                let mut open = open.with_names_of(relocation, from);
                open.draft.path = to.clone();
                if open.draft.base.as_ref() == before.get(from) {
                    open.draft.base = self.ready(to).map(|ready| ready.loaded.hash);
                }
                self.put_draft(open);
            }
        }
        moving.into_iter().map(|(from, _)| from).collect()
    }

    fn change_drafts_of_groups(&mut self, relocation: &Relocation, before: &Hashes) {
        for (path, change) in &relocation.groups {
            let now = self.ready(path).map(|ready| ready.loaded.hash);
            let was = before.get(path);
            let is_of_the_file = |open: &OpenDraft| open.draft.base.as_ref() == was;
            if self.drafts.get(path).is_some_and(is_of_the_file) {
                self.change_draft(path, |open| {
                    open.draft.base = now;
                    change.apply_to(&mut open.draft.document);
                });
            }
        }
    }

    fn put_entries(&mut self, loaded: Vec<(DocPath, LoadedEntry)>) {
        for (path, loaded) in loaded {
            self.put_values_without_a_document(&path, loaded.without_a_document);
            match loaded.entry {
                Some(entry) => self.documents.insert(path.clone(), entry),
                None => self.documents.remove(&path),
            };
            self.labels_were_saved(&path);
        }
        self.secrets_changed();
    }

    fn remember_the_move(&mut self, relocation: &Relocation) {
        if !relocation.is_only_the_order() {
            self.follow_to(&relocation.item, Some(&relocation.to));
            self.moves_to_tell.push(MovedItem {
                branch: self.head.branch.clone(),
                from: relocation.item.clone(),
                to: relocation.to.clone(),
            });
        }
    }

    fn move_places(&mut self, relocation: &Relocation) -> bool {
        self.change_workspace(|workspace| {
            for path in places_in(workspace) {
                if let Some(to) = relocation.target_of(path) {
                    *path = to;
                }
            }
        })
    }
}

fn places_in(workspace: &mut WorkspaceState) -> impl Iterator<Item = &mut DocPath> {
    let tabs = workspace.open_tabs.values_mut();
    let tabs = tabs.flat_map(|set| {
        let on_screen = set.tabs.iter_mut().chain(&mut set.active);
        on_screen.chain(&mut set.preview)
    });
    tabs.chain(&mut workspace.open_folders)
        .chain(&mut workspace.opened_last_first)
}

impl OpenDraft {
    fn with_names_of(mut self, relocation: &Relocation, path: &DocPath) -> Self {
        if let Some(renames) = relocation.renames.get(path) {
            self.draft.document = with_other_names(&self.draft.document, renames);
            for (slot, value) in &mut self.edited {
                if slot.is_of_a_field()
                    && let Some(changed) = with_other_names_in(value.expose(), renames)
                {
                    *value = SecretValue::new(changed);
                }
            }
        }
        self
    }
}

impl Regrouped {
    fn apply_to(&self, draft: &mut Document) {
        let mut after = self.after.clone();
        let order = after.as_mut().and_then(order_in).map(std::mem::take);
        if let Some(there) = order_in(draft) {
            *there = order.unwrap_or_default();
        }
        let before = self.before.as_ref().map_or(&[][..], Document::variables);
        let after = self.after.as_ref().map_or(&[][..], Document::variables);
        if let Some(variables) = draft.variables_mut() {
            let is_taken_back = |one: &Variable| before.contains(one) && !after.contains(one);
            variables.retain(|variable| !is_taken_back(variable));
            for variable in after.iter().filter(|one| !before.contains(one)) {
                if !variables.iter().any(|one| one.name == variable.name) {
                    variables.push(variable.clone());
                }
            }
        }
    }
}

impl WorkspaceSession {
    pub(super) fn follow_relocation(
        &self,
        relocation: &Relocation,
        documents: &[DocPath],
        notices: &mut Vec<Notice>,
    ) {
        let new = documents
            .iter()
            .filter_map(|path| relocation.target_of(path));
        let groups = relocation.groups.keys().cloned();
        let touched: BTreeSet<DocPath> =
            documents.iter().cloned().chain(new).chain(groups).collect();
        let before = self.state().hashes_of(&touched);
        let loaded = self.load_again(&touched);
        let (left, tabs_changed) = {
            let mut state = self.state();
            state.put_entries(loaded);
            state.remember_the_move(relocation);
            let left = state.move_drafts(relocation, &before);
            state.change_drafts_of_groups(relocation, &before);
            (left, state.move_places(relocation))
        };
        notices.push(Notice::DocumentsChanged(touched.into_iter().collect()));
        let drafts = left.iter().filter_map(|path| relocation.target_of(path));
        notices.extend(drafts.map(Notice::DraftChanged));
        if tabs_changed {
            notices.push(Notice::TabsChanged);
        }
        let _ = self.write_what_waits(notices);
        self.forget_drafts_that_moved(&left, relocation);
        let _ = self.write_what_waits(notices);
    }

    pub(super) fn read_again(&self, paths: &BTreeSet<DocPath>) {
        let loaded = self.load_again(paths);
        self.state().put_entries(loaded);
    }

    fn load_again(&self, paths: &BTreeSet<DocPath>) -> Vec<(DocPath, LoadedEntry)> {
        let finder = self.state().finder.clone();
        let paths: Vec<DocPath> = paths.iter().cloned().collect();
        let loaded = self.load_entries(&paths, &finder).into_iter();
        loaded
            .map(|(path, loaded)| (path.clone(), loaded))
            .collect()
    }

    pub fn place_now(&self, logged: &DocPath, moves_seen: usize) -> Option<DocPath> {
        self.state().place_now(logged, moves_seen)
    }

    pub fn take_the_moves(&self) -> Vec<MovedItem> {
        std::mem::take(&mut self.state().moves_to_tell)
    }

    pub fn has_moves_to_tell(&self) -> bool {
        !self.state().moves_to_tell.is_empty()
    }

    fn forget_drafts_that_moved(&self, left: &[DocPath], relocation: &Relocation) {
        let mut state = self.state();
        let branch = state.head.branch.clone();
        for from in left {
            let to = relocation.target_of(from);
            let moved = to.and_then(|to| state.drafts.get(&to));
            if moved.is_none_or(OpenDraft::is_written) {
                state.forget_draft(branch.clone(), from);
            }
        }
    }
}
