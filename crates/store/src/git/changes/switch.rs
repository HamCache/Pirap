use std::path::PathBuf;

use gix::bstr::BString;
use pirap_application::ports::{ChangesError, GitError, StopSwitch, SwitchRefusal};
use pirap_domain::{BranchKey, BranchName, Operation, RawText};

use super::place::Place;
use super::trace::has_come_to_the_hook;
use super::workbench::Workbench;
use super::{Part, RepositoryChanges, operation, refs, unreadable};

const PREVIOUS_BRANCH: &str = "-";

fn is_at(place: &Place, branch: &BranchName) -> Result<bool, GitError> {
    let head = refs::head(&place.repository)?;
    Ok(head.branch == BranchKey::Named(branch.clone()))
}

fn folder_with(place: &Place, branch: &BranchName) -> Option<PathBuf> {
    let worktrees = place.repository.worktrees_including_main().ok()?;
    let mut others = worktrees.filter_map(Result::ok).filter_map(|worktree| {
        let folder = worktree.workdir()?.canonicalize().ok()?;
        let head = refs::head(&worktree).ok()?;
        let is_there = head.branch == BranchKey::Named(branch.clone());
        (is_there && folder != place.worktree).then_some(folder)
    });
    others.next()
}

fn files_in_the_way(place: &Place, output: &str) -> Option<SwitchRefusal> {
    let index = place.repository.index_or_empty().ok()?;
    let named = output.lines().filter_map(|line| line.strip_prefix('\t'));
    let on_disk = |file: &str| {
        let path = BString::from(file);
        place.on_disk(path.as_ref()).symlink_metadata().is_ok()
    };
    let is_known = |file: &&str| index.entry_by_path((*file).into()).is_some();
    let (known, unknown): (Vec<&str>, Vec<&str>) = named
        .filter(|file| is_known(file) || on_disk(file))
        .partition(is_known);
    let owned = |files: Vec<&str>| files.into_iter().map(str::to_owned).collect();
    match (known.is_empty(), unknown.is_empty()) {
        (false, _) => Some(SwitchRefusal::NotCommitted(owned(known))),
        (true, false) => Some(SwitchRefusal::InTheWay(owned(unknown))),
        (true, true) => None,
    }
}

fn refusal(place: &Place, branch: &BranchName, output: String) -> ChangesError<RawText> {
    let unfinished = operation(&place.repository).filter(|found| *found != Operation::Bisect);
    let lock = place.repository.index_path().with_extension("lock");
    if unfinished.is_none() && lock.symlink_metadata().is_ok() {
        return ChangesError::IndexLocked;
    }
    let why = unfinished
        .map(SwitchRefusal::Unfinished)
        .or_else(|| folder_with(place, branch).map(SwitchRefusal::OpenIn))
        .or_else(|| files_in_the_way(place, &output));
    let output = RawText::new(output);
    match why {
        Some(why) => ChangesError::SwitchRefused { why, output },
        None => ChangesError::Failed { output },
    }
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
        if stop.is_stopped() {
            return Err(ChangesError::Stopped);
        }
        let arguments = ["switch", "--no-guess", "--no-overwrite-ignore", "--", name];
        let bench = Workbench::in_folder(place.repository.git_dir());
        let bench = bench.map_err(unreadable(Part::Index))?;
        let stop_of_the_hook = StopSwitch::default();
        let mut stop_only_the_hook = || {
            if stop.is_stopped() && has_come_to_the_hook(&bench.trace, "post-checkout") {
                stop_of_the_hook.stop();
            }
        };
        let ran = self.program.run(
            &place.worktree,
            &arguments,
            &[("GIT_TRACE2_EVENT", bench.trace.as_os_str())],
            Vec::new(),
            &stop_of_the_hook,
            &mut stop_only_the_hook,
        )?;
        if ran.status.success() && !ran.was_stopped {
            return Ok(());
        }
        let place = self.expect_place()?;
        if is_at(&place, branch)? {
            if ran.was_stopped {
                return Err(ChangesError::HookStoppedAfterSwitch);
            }
            let output = RawText::new(ran.readable());
            Err(ChangesError::HookFailedAfterSwitch { output })
        } else {
            Err(refusal(&place, branch, ran.readable()))
        }
    }
}
