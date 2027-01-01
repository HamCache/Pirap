use std::collections::BTreeSet;
use std::fmt;

use pirap_domain::history::Change;
use pirap_domain::{
    Actor, BranchKey, ContentHash, Delivery, DocKind, DocPath, Document, Event, RedactedText,
    SecretMap, VarName,
};

use super::super::saving::variable_changes;
use super::super::{NewName, Notice, SessionError, State, WorkspaceSession};
use super::carry::{Reading, names_in_values};
use super::plan::{Plan, Relocation, Task, readings_for, with_removals};
use super::{MovePreview, Place, Step, TreeError};
use crate::document_fields::names_used;
use crate::ports::{GitError, ManyChanges, SharedFilesBefore, StoreError};
use crate::privacy::Privacy;
use crate::variables::{NO_NAMES, Sheet};

#[derive(Clone)]
pub struct MoveUndo {
    files: SharedFilesBefore,
    branch: BranchKey,
    relocation: Relocation,
    documents: Vec<DocPath>,
    order_changed: Option<(usize, usize)>,
    brought: Brought,
    agreed: Vec<ContentHash>,
    old_name: Option<NewName>,
}

#[derive(Clone, Default)]
struct Brought {
    into: Option<DocPath>,
    names: BTreeSet<VarName>,
    used_before: BTreeSet<VarName>,
}

impl Brought {
    fn with(told: &MovePreview) -> Self {
        let new = told.carried.iter().filter(|one| one.is_new_there);
        Self {
            into: told.into.clone(),
            names: new.map(|one| one.to.clone()).collect(),
            used_before: BTreeSet::new(),
        }
    }
}

impl fmt::Debug for MoveUndo {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("MoveUndo")
            .field("from", &self.relocation.to)
            .field("to", &self.relocation.item)
            .finish_non_exhaustive()
    }
}

#[derive(Debug, Clone)]
pub struct Moved {
    pub path: DocPath,
    pub told: MovePreview,
    pub undo: Option<MoveUndo>,
}

impl WorkspaceSession {
    pub fn preview_move(&self, item: &DocPath, place: &Place) -> Result<MovePreview, TreeError> {
        self.preview_move_as(item, None, place)
    }

    pub fn preview_move_as(
        &self,
        item: &DocPath,
        name: Option<&NewName>,
        place: &Place,
    ) -> Result<MovePreview, TreeError> {
        let plan = self.state().plan_a_move(item, place, name)?;
        Ok(plan.map(|plan| plan.told).unwrap_or_default())
    }

    pub fn free_name_for_a_move(&self, item: &DocPath, place: &Place) -> Option<NewName> {
        self.state().free_name_in_both(item, place.into.as_ref())
    }

    pub fn free_name_for_a_copy(&self, item: &DocPath, into: &DocPath) -> Option<NewName> {
        self.state().free_name_of_a_copy(item, into)
    }

    pub fn move_in_tree(
        &self,
        item: &DocPath,
        place: &Place,
        actor: &Actor,
    ) -> Result<Moved, TreeError> {
        self.work_on_this_branch(|notices| {
            if self.follow_git(notices) {
                return Err(SessionError::BranchMoved.into());
            }
            self.move_now(item, place, actor, notices)
        })
    }

    pub fn move_in_tree_as(
        &self,
        item: &DocPath,
        name: &NewName,
        place: &Place,
        actor: &Actor,
    ) -> Result<Moved, TreeError> {
        self.work_on_this_branch(|notices| {
            if self.follow_git(notices) {
                return Err(SessionError::BranchMoved.into());
            }
            let old_name = {
                let state = self.state();
                state.plan_a_move(item, place, Some(name))?;
                let here = item.enclosing_group();
                state.check_name_is_free(item.kind(), here.as_ref(), name.as_str(), Some(item))?;
                NewName::parse(&state.title_in_the_file(item)).map_err(SessionError::from)?
            };
            self.rename_document(item, name, actor, notices)?;
            match self.move_now(item, place, actor, notices) {
                Ok(mut moved) => {
                    if let Some(undo) = &mut moved.undo {
                        undo.old_name = Some(old_name);
                    }
                    Ok(moved)
                }
                Err(error) => {
                    self.rename_document(item, &old_name, actor, notices)?;
                    Err(error)
                }
            }
        })
    }

    pub fn step_in_tree(
        &self,
        item: &DocPath,
        step: Step,
        actor: &Actor,
    ) -> Result<Moved, TreeError> {
        self.work_on_this_branch(|notices| {
            if self.follow_git(notices) {
                return Err(SessionError::BranchMoved.into());
            }
            let into = item.enclosing_group();
            let siblings = self.state().children_of(into.as_ref());
            let at = siblings.iter().position(|one| one == item);
            let at = at.ok_or_else(|| SessionError::NotOpen(item.clone()))?;
            let is_at_the_edge = match step {
                Step::Up => at == 0,
                Step::Down => at + 1 == siblings.len(),
            };
            let before = match step {
                Step::Up => at.checked_sub(1).and_then(|above| siblings.get(above)),
                Step::Down => siblings.get(at + 2),
            };
            let before = if is_at_the_edge { Some(item) } else { before };
            let place = Place {
                before: before.cloned(),
                into,
            };
            self.move_now(item, &place, actor, notices)
        })
    }

    fn move_now(
        &self,
        item: &DocPath,
        place: &Place,
        actor: &Actor,
        notices: &mut Vec<Notice>,
    ) -> Result<Moved, TreeError> {
        let plan = self.state().plan_a_move(item, place, None)?;
        let Some(plan) = plan else {
            return Ok(Moved {
                path: item.clone(),
                told: MovePreview::default(),
                undo: None,
            });
        };
        let known_hosts = self.known_hosts_after(&plan);
        let mut brought = Brought::with(&plan.told);
        brought.used_before = self.state().used_by_others(&brought, &plan.documents);
        let Plan {
            relocation,
            documents,
            changes,
            told,
            order_changed,
            ..
        } = plan;
        let stay = self.still_in_git(&documents);
        let stay = stay.unwrap_or_else(|_| documents.iter().cloned().collect());
        let changes = with_removals(changes, &documents, &stay);
        let files = self.change_many(changes, notices)?;
        self.follow_relocation(&relocation, &documents, notices);
        let agreed = self.not_known_yet(&known_hosts);
        self.remember_deliveries(&known_hosts, notices);
        let undo = MoveUndo {
            files,
            branch: self.state().head.branch.clone(),
            relocation,
            documents,
            order_changed,
            brought,
            agreed,
            old_name: None,
        };
        self.record_move(&undo, actor, notices);
        Ok(Moved {
            path: undo.relocation.to.clone(),
            told,
            undo: Some(undo),
        })
    }

    pub fn undo_move(&self, undo: &MoveUndo, actor: &Actor) -> Result<DocPath, TreeError> {
        self.work_on_this_branch(|notices| {
            let is_followed = self.follow_git(notices);
            let is_here = {
                let state = self.state();
                state.head.branch == state.followed.now(&undo.branch)
            };
            if is_followed || !is_here {
                return Err(SessionError::BranchMoved.into());
            }
            let documents = undo.documents.iter();
            let moved = documents.filter_map(|path| undo.relocation.target_of(path));
            let moved: Vec<DocPath> = moved.collect();
            self.state().check_nothing_came_since(undo, &moved)?;
            let item = &undo.relocation.item;
            if let Some(name) = &undo.old_name {
                let home = item.enclosing_group();
                self.state()
                    .check_name_is_free(item.kind(), home.as_ref(), name.as_str(), None)?;
                self.check_that_secrets_are_read(notices)?;
            }
            if let Err(error) = undo.files.put_back() {
                let groups = undo.relocation.groups.keys();
                let touched = moved.iter().chain(&undo.documents).chain(groups);
                self.reload(&touched.cloned().collect::<Vec<_>>(), notices);
                return Err(error.into());
            }
            let back = MoveUndo {
                relocation: undo.relocation.reversed(),
                documents: moved,
                order_changed: undo.order_changed.map(|(from, to)| (to, from)),
                ..undo.clone()
            };
            self.follow_relocation(&back.relocation, &back.documents, notices);
            self.forget_deliveries(&undo.agreed, notices);
            self.record_move(&back, actor, notices);
            if let Some(name) = &undo.old_name
                && let Err(error) = self.rename_document(item, name, actor, notices)
            {
                notices.push(Notice::Trouble(error));
            }
            Ok(item.clone())
        })
    }

    fn still_in_git(&self, documents: &[DocPath]) -> Result<BTreeSet<DocPath>, GitError> {
        let mut found = self.git.on_other_branches(documents)?;
        found.extend(self.git.in_the_last_commit(documents)?);
        Ok(found)
    }

    fn not_known_yet(&self, deliveries: &[Delivery]) -> Vec<ContentHash> {
        let known = self.app.store.known_deliveries(&self.root);
        let known = known.unwrap_or_default();
        let keys = deliveries.iter().map(Delivery::key);
        keys.filter(|key| !known.contains(key)).collect()
    }

    fn forget_deliveries(&self, keys: &[ContentHash], notices: &mut Vec<Notice>) {
        let store = &self.app.store;
        let mut keys = keys.iter();
        let forgotten = keys.try_for_each(|key| store.forget_delivery(&self.root, *key));
        if let Err(error) = forgotten {
            notices.push(Notice::Trouble(error.into()));
        }
    }

    pub(super) fn change_many(
        &self,
        changes: ManyChanges,
        notices: &mut Vec<Notice>,
    ) -> Result<SharedFilesBefore, StoreError> {
        let read = changes.as_read.iter().map(|read| read.path.clone());
        let written = changes.writes.iter().map(|new| new.path.clone());
        let touched: Vec<DocPath> = read.chain(written).collect();
        self.documents.change_many(changes).inspect_err(|_| {
            self.reload(&touched, notices);
        })
    }

    fn record_move(&self, done: &MoveUndo, actor: &Actor, notices: &mut Vec<Notice>) {
        let relocation = &done.relocation;
        self.record_new_variables(relocation, actor, notices);
        let event = |privacy: &Privacy| {
            let change = |field: &str, from: &str, to: &str| Change {
                field: privacy.hide(None, field),
                from: Some(privacy.hide(None, from)),
                to: Some(privacy.hide(None, to)),
            };
            let mut changes = Vec::new();
            if !relocation.is_only_the_order() {
                let (from, to) = (relocation.item.as_str(), relocation.to.as_str());
                changes.push(change("place", from, to));
            } else if let Some((from, to)) = done.order_changed {
                let (from, to) = ((from + 1).to_string(), (to + 1).to_string());
                changes.push(change("order", &from, &to));
            }
            let renames = relocation.renames.values().flatten();
            let renames: BTreeSet<_> = renames.collect();
            let renames = renames.into_iter();
            changes
                .extend(renames.map(|(old, new)| change("variable", old.as_str(), new.as_str())));
            Event::Saved {
                document: relocation.to.clone(),
                changes,
            }
        };
        self.record_now(actor, event, notices);
    }

    pub(super) fn record_new_variables(
        &self,
        relocation: &Relocation,
        actor: &Actor,
        notices: &mut Vec<Notice>,
    ) {
        for (path, change) in &relocation.groups {
            let (Some(before), Some(after)) = (&change.before, &change.after) else {
                continue;
            };
            if before.variables() == after.variables() {
                continue;
            }
            let event = |privacy: &Privacy| Event::Saved {
                document: path.clone(),
                changes: changed_variables(before, after, privacy),
            };
            self.record_now(actor, event, notices);
        }
    }
}

impl State {
    fn check_nothing_came_since(
        &self,
        undo: &MoveUndo,
        moved: &[DocPath],
    ) -> Result<(), TreeError> {
        let there = &undo.relocation.to;
        if !undo.relocation.is_only_the_order() {
            let inside = self.documents.keys().filter(|path| there.holds(path));
            let known: BTreeSet<&DocPath> = moved.iter().collect();
            if let Some(new) = inside.into_iter().find(|path| !known.contains(path)) {
                return Err(TreeError::AddedSince(new.clone()));
            }
        }
        let used = self.used_by_others(&undo.brought, moved);
        let mut used_since = used.difference(&undo.brought.used_before);
        used_since
            .next()
            .map_or(Ok(()), |name| Err(TreeError::UsedSince(name.clone())))
    }

    fn used_by_others(&self, brought: &Brought, moved: &[DocPath]) -> BTreeSet<VarName> {
        let Some(home) = brought.into.as_ref().filter(|_| !brought.names.is_empty()) else {
            return BTreeSet::new();
        };
        let moved: BTreeSet<&DocPath> = moved.iter().collect();
        let all: BTreeSet<&DocPath> = self.documents.keys().chain(self.drafts.keys()).collect();
        let others = all.into_iter().filter(|path| {
            let is_around = matches!(path.kind(), DocKind::Environment | DocKind::Globals);
            (is_around || *path == home || home.holds(path)) && !moved.contains(path)
        });
        let mut used = BTreeSet::new();
        for path in others {
            for reading in self.readings_that_differ(path, readings_for(Task::Move)) {
                used.extend(self.names_used_without(path, &brought.names, *reading));
            }
        }
        used.retain(|name| brought.names.contains(name));
        used
    }

    fn names_used_without(
        &self,
        path: &DocPath,
        variables: &BTreeSet<VarName>,
        reading: Reading,
    ) -> BTreeSet<VarName> {
        let Some(sheet) = self.sheet_of(path, reading) else {
            return BTreeSet::new();
        };
        let mut document = sheet.document.clone();
        if let Some(all) = document.variables_mut() {
            all.retain(|one| !variables.contains(&one.name));
        }
        let mut names = names_in_values(Sheet {
            document: &document,
            ..sheet
        });
        names.extend(names_used(&document).names);
        names
    }
}

fn changed_variables(
    before: &Document,
    after: &Document,
    privacy: &Privacy,
) -> Vec<Change<RedactedText>> {
    let nothing = SecretMap::new();
    let sheet = |document| Sheet {
        document,
        edited: &nothing,
        stored: None,
        typed_over_scripts: &NO_NAMES,
        scripts_wrote_last: &NO_NAMES,
    };
    variable_changes(sheet(before), sheet(after), privacy)
}
