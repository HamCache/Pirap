use pirap_application::ports::{ChangesError, GitError, StopSwitch};
use pirap_domain::{BranchKey, BranchName, RawText};

use super::place::Place;
use super::{RepositoryChanges, refs};

const PREVIOUS_BRANCH: &str = "-";

fn is_at(place: &Place, branch: &BranchName) -> Result<bool, GitError> {
    let head = refs::head(&place.repository)?;
    Ok(head.branch == BranchKey::Named(branch.clone()))
}

impl RepositoryChanges {
    pub(super) fn switch_to(
        &self,
        branch: &BranchName,
        stop: &StopSwitch,
    ) -> Result<(), ChangesError<RawText>> {
        let place = self.place()?.ok_or(ChangesError::NoRepository)?;
        self.check_the_repository_of_git(&place, stop)?;
        let name = branch.as_ref();
        if is_at(&place, branch)? {
            return Ok(());
        }
        let full = format!("refs/heads/{name}");
        let found = place.repository.try_find_reference(full.as_str());
        let is_there = found.is_ok_and(|found| found.is_some());
        if name == PREVIOUS_BRANCH || !is_there {
            let output = RawText::new(format!("invalid reference: {name}"));
            return Err(ChangesError::Failed { output });
        }
        let arguments = ["switch", "--no-guess", "--no-overwrite-ignore", "--", name];
        let stop_of_the_hook = StopSwitch::default();
        let mut stop_only_the_hook = || {
            if stop.is_stopped() && is_at(&place, branch).unwrap_or(false) {
                stop_of_the_hook.stop();
            }
        };
        let ran = self.program.run(
            &place.worktree,
            &arguments,
            &[],
            Vec::new(),
            &stop_of_the_hook,
            &mut stop_only_the_hook,
        )?;
        if ran.status.success() && !ran.was_stopped {
            return Ok(());
        }
        let output = RawText::new(ran.readable());
        if is_at(&self.expect_place()?, branch)? {
            Err(ChangesError::HookFailedAfterSwitch { output })
        } else {
            Err(ChangesError::Failed { output })
        }
    }
}
