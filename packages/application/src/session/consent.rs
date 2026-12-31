use std::collections::BTreeSet;
use std::sync::Mutex;

use pirap_domain::{Actor, BranchKey, Delivery};

use super::{SessionError, WorkspaceSession};
use crate::lock;
use crate::ports::{Consent, SendError, StopSwitch};
use crate::sending::SendProblem;

pub(super) struct Gate<'a> {
    session: &'a WorkspaceSession,
    consent: &'a dyn Consent,
    actor: &'a Actor,
    stop: &'a StopSwitch,
    branch: BranchKey,
    one_question_at_a_time: Mutex<()>,
}

impl<'a> Gate<'a> {
    pub fn new(
        session: &'a WorkspaceSession,
        consent: &'a dyn Consent,
        actor: &'a Actor,
        stop: &'a StopSwitch,
        branch: BranchKey,
    ) -> Self {
        Self {
            session,
            consent,
            actor,
            stop,
            branch,
            one_question_at_a_time: Mutex::default(),
        }
    }

    pub fn pass(&self, wanted: &BTreeSet<Delivery>) -> Result<(), SendProblem> {
        if wanted.is_empty() {
            return Ok(());
        }
        let _others_wait = lock(&self.one_question_at_a_time);
        let new = self.unknown(wanted)?;
        if new.is_empty() {
            return Ok(());
        }
        self.check_stop()?;
        let is_the_user = *self.actor == Actor::User;
        if is_the_user && self.consent.may_deliver(&new, self.stop) {
            let session = self.session;
            session.work_on_private_files(|notices| session.remember_deliveries(&new, notices));
            return self.check_stop();
        }
        self.check_stop()?;
        Err(SendProblem::NotAgreed(new))
    }

    fn unknown(&self, wanted: &BTreeSet<Delivery>) -> Result<Vec<Delivery>, SendProblem> {
        let session = self.session;
        let known = session.app.store.known_deliveries(&session.root);
        let known = known.map_err(SessionError::from)?;
        let new = wanted.iter().filter(|one| !known.contains(&one.key()));
        Ok(new.cloned().collect())
    }

    fn check_stop(&self) -> Result<(), SendProblem> {
        if self.stop.is_stopped() {
            Err(SendProblem::NotAnswered {
                branch: self.branch.clone(),
                error: SendError::Stopped,
            })
        } else {
            Ok(())
        }
    }
}
