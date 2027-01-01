use std::fmt;
use std::sync::Arc;

use pirap_domain::request::Request;
use pirap_domain::{
    BranchKey, ContentHash, DocPath, Document, SecretSlot, SecretValue, Timestamp, VarName,
};

use super::tree::MovesSeen;
use super::{Notice, OpenDraft, ReadyDocument, SessionError, State, WorkspaceSession};
use crate::variables::{Sheet, VariableEdit};

#[derive(Clone)]
pub struct EditPlace {
    branch: BranchKey,
    path: DocPath,
    ready: Option<Arc<ReadyDocument>>,
    moves_seen: MovesSeen,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Landed {
    OnTheShownBranch,
    OnTheBranchItCameFrom,
}

impl EditPlace {
    pub(super) fn new(
        branch: BranchKey,
        path: DocPath,
        ready: Option<Arc<ReadyDocument>>,
        moves_seen: MovesSeen,
    ) -> Self {
        Self {
            branch,
            path,
            ready,
            moves_seen,
        }
    }

    pub fn branch(&self) -> &BranchKey {
        &self.branch
    }

    pub fn path(&self) -> &DocPath {
        &self.path
    }

    pub fn after_the_moves_of(&self, session: &WorkspaceSession) -> Option<Self> {
        session.state().place_after_the_moves(self)
    }

    pub(super) fn now_at(&self, branch: BranchKey, path: DocPath, moves_seen: MovesSeen) -> Self {
        Self::new(branch, path, self.ready.clone(), moves_seen)
    }

    pub(super) fn moves_seen(&self) -> &MovesSeen {
        &self.moves_seen
    }

    pub(super) fn saw_the_same(
        &self,
        name: &VarName,
        now: &OpenDraft,
        ready: Option<&ReadyDocument>,
    ) -> bool {
        let now = now.sheet(ready);
        match &self.ready {
            Some(seen) => seen.sheet().holds_the_same_as(now, name),
            None => now.shown(name).is_none(),
        }
    }

    fn file(&self) -> Option<ContentHash> {
        self.ready.as_ref().map(|ready| ready.loaded.hash)
    }
}

impl PartialEq for EditPlace {
    fn eq(&self, other: &Self) -> bool {
        let seen = |place: &Self| (place.file(), place.moves_seen.count());
        (&self.branch, &self.path, seen(self)) == (&other.branch, &other.path, seen(other))
    }
}

impl Eq for EditPlace {}

impl fmt::Debug for EditPlace {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("EditPlace")
            .field("branch", &self.branch)
            .field("path", &self.path)
            .finish_non_exhaustive()
    }
}

fn request_in(sheet: Sheet<'_>) -> Option<Request> {
    match sheet.document {
        Document::Request(request) => Some(Request::clone(request)),
        _ => None,
    }
}

impl WorkspaceSession {
    pub fn request_at(&self, place: &EditPlace) -> Option<Request> {
        let state = self.state();
        let branch = state.followed.now(&place.branch);
        if state.head.branch == branch {
            return request_in(state.sheet(&state.path_now(place)?)?);
        }
        let ready = place.ready.as_deref();
        let key = (branch, place.path.clone());
        request_in(match state.drafts_elsewhere.get(&key) {
            Some(open) => open.sheet(ready),
            None => ready?.sheet(),
        })
    }

    pub fn edit_variable_at(
        &self,
        place: &EditPlace,
        change: VariableEdit,
    ) -> Result<Landed, SessionError> {
        let secret_names = self.secret_names_for(&change);
        self.edit_at(place, |open, ready| {
            open.with_new_names_labelled(ready, &secret_names, |open| {
                open.edit_variable(ready, change)
            })
        })
    }

    pub fn edit_document_at(
        &self,
        place: &EditPlace,
        change: impl FnOnce(&mut Document),
    ) -> Result<Landed, SessionError> {
        self.edit_at(place, |open, ready| {
            open.edit_document(ready, change);
            Ok::<_, SessionError>(())
        })
    }

    pub fn set_secret_field_at(
        &self,
        place: &EditPlace,
        slot: &SecretSlot,
        value: SecretValue,
    ) -> Result<Landed, SessionError> {
        self.edit_at(place, |open, ready| {
            open.set_secret_field(ready, slot, value)
        })
    }

    pub(super) fn edit_at<E: Into<SessionError>>(
        &self,
        place: &EditPlace,
        change: impl FnOnce(&mut OpenDraft, Option<&ReadyDocument>) -> Result<(), E>,
    ) -> Result<Landed, SessionError> {
        let now = self.app.clock.now();
        let (landed, notice) = {
            let mut state = self.state();
            let branch = state.followed.now(&place.branch);
            if state.head.branch == branch {
                let path = state.path_now(place);
                let path = path.ok_or_else(|| SessionError::NotOpen(place.path.clone()))?;
                state.edit_here(&path, now, change)?;
                (Landed::OnTheShownBranch, Notice::DraftChanged(path))
            } else {
                state.edit_elsewhere(&branch, place, now, change)?;
                (Landed::OnTheBranchItCameFrom, Notice::BranchesChanged)
            }
        };
        self.tell(notice);
        Ok(landed)
    }
}

impl State {
    fn edit_elsewhere<E: Into<SessionError>>(
        &mut self,
        branch: &BranchKey,
        place: &EditPlace,
        now: Timestamp,
        change: impl FnOnce(&mut OpenDraft, Option<&ReadyDocument>) -> Result<(), E>,
    ) -> Result<(), SessionError> {
        let key = (branch.clone(), place.path.clone());
        let ready = place.ready.as_deref();
        let mut open = match self.drafts_elsewhere.get(&key) {
            Some(open) => open.clone(),
            None => OpenDraft::new(branch, &place.path, ready, now)?,
        };
        change(&mut open, ready).map_err(Into::into)?;
        if self.is_the_file(&open, ready) {
            self.drafts_elsewhere.remove(&key);
            self.forget_draft(branch.clone(), &place.path);
        } else {
            open.draft.changed_at = now;
            open.revision = self.next_revision();
            self.drafts_to_discard.remove(&key);
            self.drafts_elsewhere.insert(key, open);
            self.secrets_changed();
        }
        Ok(())
    }
}
