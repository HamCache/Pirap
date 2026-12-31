use std::fmt;

use pirap_domain::history::Change;
use pirap_domain::{Actor, BranchKey, DocPath, Document, Event};

use super::super::saving::variable_changes;
use super::super::{Notice, SessionError, WorkspaceSession};
use super::plan::{Plan, Relocation, Task, with_removals};
use super::{MovePreview, Place, Step, TreeError};
use crate::ports::{ManyChanges, SharedFilesBefore, StoreError};
use crate::privacy::Privacy;

#[derive(Clone)]
pub struct MoveUndo {
    files: SharedFilesBefore,
    branch: BranchKey,
    relocation: Relocation,
    documents: Vec<DocPath>,
    order_changed: Option<(usize, usize)>,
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
        let plan = self.state().plan(Task::Move, item, Some(place))?;
        Ok(plan.map(|plan| plan.told).unwrap_or_default())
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
        let plan = self.state().plan(Task::Move, item, Some(place))?;
        let Some(plan) = plan else {
            return Ok(Moved {
                path: item.clone(),
                told: MovePreview::default(),
                undo: None,
            });
        };
        let known_hosts = self.known_hosts_after(&plan);
        let Plan {
            relocation,
            documents,
            changes,
            told,
            order_changed,
            ..
        } = plan;
        let stay = self.git.on_other_branches(&documents);
        let stay = stay.unwrap_or_else(|_| documents.iter().cloned().collect());
        let changes = with_removals(changes, &documents, &stay);
        let files = self.change_many(changes, notices)?;
        self.follow_relocation(&relocation, &documents, notices);
        self.remember_deliveries(&known_hosts, notices);
        let undo = MoveUndo {
            files,
            branch: self.state().head.branch.clone(),
            relocation,
            documents,
            order_changed,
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
            self.record_move(&back, actor, notices);
            Ok(undo.relocation.item.clone())
        })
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
            let renames: std::collections::BTreeSet<_> = renames.collect();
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

fn changed_variables(
    before: &Document,
    after: &Document,
    privacy: &Privacy,
) -> Vec<Change<pirap_domain::RedactedText>> {
    use crate::variables::Sheet;
    use pirap_domain::SecretMap;
    let nothing = SecretMap::new();
    let sheet = |document| Sheet {
        document,
        edited: &nothing,
        stored: None,
        typed_over_scripts: &crate::variables::NOTHING_TYPED_OVER,
    };
    variable_changes(sheet(before), sheet(after), privacy)
}
