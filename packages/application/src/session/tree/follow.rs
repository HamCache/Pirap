use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::Arc;

use pirap_domain::{
    BranchKey, ContentHash, DocPath, Document, SecretValue, Variable, WorkspaceState,
};

use super::super::{EditPlace, LoadedEntry, Notice, OpenDraft, State, WorkspaceSession};
use super::plan::{Regrouped, Relocation, order_in};
use crate::document_fields::{with_other_names, with_other_names_in};

const MOST_MOVES: usize = 4096;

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
struct Departure {
    branch: BranchKey,
    from: DocPath,
    to: Option<DocPath>,
    with_other_names: BTreeSet<DocPath>,
}

impl Departure {
    fn takes_along(&self, path: &DocPath) -> bool {
        *path == self.from || self.from.holds(path)
    }

    fn for_the_window(&self) -> Option<MovedItem> {
        let to = self.to.clone().filter(|_| !self.from.is_unsaved())?;
        Some(MovedItem {
            branch: self.branch.clone(),
            from: self.from.clone(),
            to,
        })
    }
}

#[derive(Clone)]
pub(in crate::session) struct MovesSeen {
    list: Arc<()>,
    count: usize,
}

impl MovesSeen {
    pub(in crate::session) fn count(&self) -> usize {
        self.count
    }
}

#[derive(Default)]
pub(in crate::session) struct Moves {
    list: Arc<()>,
    kept: VecDeque<Departure>,
    dropped: usize,
    told: usize,
}

impl Moves {
    pub(in crate::session) fn count(&self) -> usize {
        self.dropped + self.kept.len()
    }

    fn add(&mut self, departure: Departure) {
        if self.kept.len() == MOST_MOVES {
            let oldest = MOST_MOVES / 2;
            self.kept.drain(..oldest);
            self.dropped += oldest;
        }
        self.kept.push_back(departure);
    }

    pub(in crate::session) fn follow_the_branch(&mut self, from: &BranchKey, to: &BranchKey) {
        for departure in &mut self.kept {
            if departure.branch == *from {
                departure.branch.clone_from(to);
            }
        }
    }

    fn untold(&self) -> impl Iterator<Item = MovedItem> {
        let heard = self.told.saturating_sub(self.dropped);
        let untold = self.kept.iter().skip(heard);
        untold.filter_map(Departure::for_the_window)
    }

    fn take_the_untold(&mut self) -> Vec<MovedItem> {
        let untold = self.untold().collect();
        self.told = self.count();
        untold
    }

    fn seen_at(&self, branch: &BranchKey, path: &DocPath) -> MovesSeen {
        let last = self
            .kept
            .iter()
            .rposition(|one| one.branch == *branch && one.takes_along(path));
        MovesSeen {
            list: self.list.clone(),
            count: self.dropped + last.map_or(0, |last| last + 1),
        }
    }

    fn seen_by(&self, place: &EditPlace) -> usize {
        let seen = place.moves_seen();
        let is_of_this_visit = Arc::ptr_eq(&seen.list, &self.list);
        if is_of_this_visit { seen.count } else { 0 }
    }

    fn follow(
        &self,
        branch: &BranchKey,
        path: &DocPath,
        moves_seen: usize,
        can_follow: impl Fn(&Departure, &DocPath) -> bool,
    ) -> Option<DocPath> {
        let seen = moves_seen.checked_sub(self.dropped)?;
        let later = self.kept.iter().skip(seen);
        let mut here = later.filter(|one| one.branch == *branch);
        here.try_fold(path.clone(), |path, one| {
            if !one.takes_along(&path) {
                return Some(path);
            }
            let to = one.to.as_ref().filter(|_| can_follow(one, &path))?;
            path.moved_with(&one.from, to)
        })
    }
}

impl State {
    pub(in crate::session) fn edit_place(&self, path: &DocPath) -> EditPlace {
        let branch = self.head.branch.clone();
        let moves_seen = self.moves.seen_at(&branch, path);
        EditPlace::new(branch, path.clone(), self.ready(path).cloned(), moves_seen)
    }

    pub(in crate::session) fn path_now(&self, place: &EditPlace) -> Option<DocPath> {
        let keeps_its_names =
            |one: &Departure, path: &DocPath| !one.with_other_names.contains(path);
        let branch = &self.head.branch;
        let seen = self.moves.seen_by(place);
        self.moves
            .follow(branch, place.path(), seen, keeps_its_names)
    }

    pub(in crate::session) fn path_after_the_moves(
        &self,
        asked_on: &BranchKey,
        path: &DocPath,
        moves_seen: usize,
    ) -> Option<DocPath> {
        let branch = self.followed.now(asked_on);
        self.moves.follow(&branch, path, moves_seen, |_, _| true)
    }

    pub(in crate::session) fn place_after_the_moves(&self, place: &EditPlace) -> Option<EditPlace> {
        let branch = self.followed.now(place.branch());
        let seen = self.moves.seen_by(place);
        let path = self
            .moves
            .follow(&branch, place.path(), seen, |_, _| true)?;
        let moves_seen = self.moves.seen_at(&branch, &path);
        Some(place.now_at(branch, path, moves_seen))
    }

    pub(in crate::session) fn follow_to(&mut self, from: &DocPath, to: Option<&DocPath>) {
        self.moves.add(Departure {
            branch: self.head.branch.clone(),
            from: from.clone(),
            to: to.cloned(),
            with_other_names: BTreeSet::new(),
        });
        self.left_secrets_follow(from, to);
    }

    fn left_secrets_follow(&mut self, from: &DocPath, to: Option<&DocPath>) {
        let is_taken = |(branch, path): &(BranchKey, DocPath)| {
            *branch == self.head.branch && (path == from || from.holds(path))
        };
        let taken: Vec<_> = self
            .left_with_auth
            .keys()
            .filter(|key| is_taken(key))
            .cloned()
            .collect();
        for key in taken {
            let left = self.left_with_auth.remove(&key);
            let target = to.and_then(|to| key.1.moved_with(from, to));
            if let (Some(left), Some(target)) = (left, target) {
                self.left_with_auth.insert((key.0, target), left);
            }
        }
        self.secrets_changed();
    }

    fn place_now(&self, logged: &DocPath, moves_seen: usize) -> Option<DocPath> {
        let branch = &self.head.branch;
        let now = self.moves.follow(branch, logged, moves_seen, |_, _| true)?;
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
            self.moves.add(Departure {
                branch: self.head.branch.clone(),
                from: relocation.item.clone(),
                to: Some(relocation.to.clone()),
                with_other_names: relocation.renames.keys().cloned().collect(),
            });
            self.left_secrets_follow(&relocation.item, Some(&relocation.to));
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
        self.state().moves.take_the_untold()
    }

    pub fn has_moves_to_tell(&self) -> bool {
        self.state().moves.untold().next().is_some()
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
