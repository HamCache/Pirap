use std::thread;
use std::time::{Duration, Instant};

use pirap_application::ports::{ChangesError, DocumentStore, StopSwitch, StoreError};
use pirap_application::session::WorkspaceSession;
use pirap_domain::{BranchKey, BranchName, Head};

use crate::lab::{Lab, branch, dev, environment, head, pairs, set, shown};

type Press = fn(&WorkspaceSession) -> Result<(), ChangesError>;

fn feature() -> BranchName {
    BranchName::parse("feature").unwrap()
}

fn init(session: &WorkspaceSession) -> Result<(), ChangesError> {
    session.init_git(&StopSwitch::default())
}

fn switch(session: &WorkspaceSession) -> Result<(), ChangesError> {
    session.switch_to(&feature(), &StopSwitch::default())
}

fn lab_at(head: Head) -> Lab {
    let lab = Lab::new([(dev(), environment(&[("a", "1")]))]);
    lab.workspace.git.switch_to(head);
    lab
}

fn no_git() -> Head {
    Head {
        branch: BranchKey::NoGit,
        commit: None,
    }
}

fn presses() -> [(Head, Press); 2] {
    [(head("main"), switch), (no_git(), init)]
}

#[test]
fn the_drafts_are_on_disk_before_git_runs() {
    for (from, press) in presses() {
        let lab = lab_at(from.clone());
        let session = lab.open();
        session.edit_variable(&dev(), set("a", "typed")).unwrap();
        assert!(lab.workspace.documents.list_drafts().unwrap().is_empty());
        let changes = &lab.workspace.changes;
        changes.start_a_long_hook();
        thread::scope(|scope| {
            let pressed = scope.spawn(|| press(&session));
            let started = Instant::now();
            while !changes.waits_for_the_hook() && started.elapsed() < Duration::from_secs(20) {
                thread::sleep(Duration::from_millis(1));
            }
            let drafts = lab.workspace.documents.list_drafts().unwrap();
            let busy = session.stage(&[], &StopSwitch::default());
            changes.end_the_long_hook();
            assert_eq!(drafts.len(), 1);
            assert_eq!(drafts[0].branch, from.branch);
            assert_eq!(busy, Err(ChangesError::Busy));
            assert_eq!(pressed.join().unwrap(), Ok(()));
        });
    }
}

#[test]
fn git_does_not_run_when_the_drafts_cannot_be_written() {
    for (from, press) in presses() {
        let lab = lab_at(from);
        let session = lab.open();
        session.edit_variable(&dev(), set("a", "typed")).unwrap();
        lab.workspace.documents.fail_next(StoreError::DiskFull);
        let changes = &lab.workspace.changes;
        assert_eq!(press(&session), Err(ChangesError::DraftsUnwritten));
        assert_eq!(changes.switches().len() + changes.inits(), 0);
        assert_eq!(shown(&session, &dev()), pairs(&[("a", "typed")]));
        assert_eq!(press(&session), Ok(()));
        assert_eq!(changes.switches().len() + changes.inits(), 1);
    }
}

#[test]
fn a_draft_follows_a_new_repository_and_stays_when_the_branch_changes() {
    let lab = lab_at(no_git());
    let session = lab.open();
    session.edit_variable(&dev(), set("a", "typed")).unwrap();
    assert_eq!(init(&session), Ok(()));
    assert_eq!(session.overview().head.branch, branch("main"));
    assert_eq!(shown(&session, &dev()), pairs(&[("a", "typed")]));
    assert_eq!(switch(&session), Ok(()));
    assert_eq!(shown(&session, &dev()), pairs(&[("a", "1")]));
}
