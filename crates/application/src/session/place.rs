use std::fmt;
use std::sync::Arc;

use pirap_domain::{BranchKey, ContentHash, DocPath, Timestamp};

use super::{Notice, OpenDraft, ReadyDocument, SessionError, State, WorkspaceSession};
use crate::variables::{EditError, VariableEdit};

#[derive(Clone)]
pub struct EditPlace {
    branch: BranchKey,
    path: DocPath,
    ready: Option<Arc<ReadyDocument>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Landed {
    OnTheShownBranch,
    OnTheBranchItCameFrom,
}

impl EditPlace {
    pub(super) fn new(branch: BranchKey, path: DocPath, ready: Option<Arc<ReadyDocument>>) -> Self {
        Self {
            branch,
            path,
            ready,
        }
    }

    pub fn branch(&self) -> &BranchKey {
        &self.branch
    }

    pub fn path(&self) -> &DocPath {
        &self.path
    }

    fn file(&self) -> Option<ContentHash> {
        self.ready.as_ref().map(|ready| ready.loaded.hash)
    }
}

impl PartialEq for EditPlace {
    fn eq(&self, other: &Self) -> bool {
        (&self.branch, &self.path, self.file()) == (&other.branch, &other.path, other.file())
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

impl WorkspaceSession {
    pub fn edit_variable_at(
        &self,
        place: &EditPlace,
        change: VariableEdit,
    ) -> Result<Landed, SessionError> {
        let now = self.app.clock.now();
        let change =
            |open: &mut OpenDraft, ready: Option<&ReadyDocument>| open.edit_variable(ready, change);
        let landed = {
            let mut state = self.state();
            let branch = state.followed.now(&place.branch);
            if state.head.branch == branch {
                state.edit_here(&place.path, now, change)?;
                Landed::OnTheShownBranch
            } else {
                state.edit_elsewhere(&branch, place, now, change)?;
                Landed::OnTheBranchItCameFrom
            }
        };
        self.tell(match landed {
            Landed::OnTheShownBranch => Notice::DraftChanged(place.path.clone()),
            Landed::OnTheBranchItCameFrom => Notice::BranchesChanged,
        });
        Ok(landed)
    }
}

impl State {
    fn edit_elsewhere(
        &mut self,
        branch: &BranchKey,
        place: &EditPlace,
        now: Timestamp,
        change: impl FnOnce(&mut OpenDraft, Option<&ReadyDocument>) -> Result<(), EditError>,
    ) -> Result<(), SessionError> {
        let key = (branch.clone(), place.path.clone());
        let ready = place.ready.as_deref();
        let mut open = match self.drafts_elsewhere.get(&key) {
            Some(open) => open.clone(),
            None => OpenDraft::new(branch, &place.path, ready, now)?,
        };
        change(&mut open, ready)?;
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
