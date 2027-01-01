use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::mpsc::channel;
use std::thread;
use std::time::{Duration, Instant};

use pirap_application::ports::{ChangesError, DocumentStore, StopSwitch, StoreError};
use pirap_application::save_guard::Answers;
use pirap_application::session::{
    ChosenRow, ImportPreview, NewName, SessionError, WorkspaceSession,
};
use pirap_domain::env_file::{ExportFormat, SecretsInExport};
use pirap_domain::{Actor, BranchKey, BranchName, Head, ImportKind};

use crate::lab::{Lab, branch, dev, env_file, environment, head, name, pairs, set, shown};

type Answer = Result<(), SessionError>;
type Action = fn(&WorkspaceSession, &ImportPreview) -> Answer;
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

const EXPORT: &str = "/work/shop/dev.env";

fn new_name() -> NewName {
    NewName::parse("extra").unwrap()
}

fn actions() -> [(&'static str, Action); 10] {
    [
        ("save", |session, _| {
            let saved = session.save(&dev(), &Answers::default(), &Actor::User);
            saved.map(|_| ())
        }),
        ("delete", |session, _| {
            session.delete_environment(&dev(), &Actor::User)
        }),
        ("rename", |session, _| {
            session.rename_environment(&dev(), &new_name(), &Actor::User)
        }),
        ("duplicate", |session, _| {
            let copied = session.duplicate_environment(&dev(), &new_name(), &Actor::User);
            copied.map(|_| ())
        }),
        ("create", |session, _| {
            let made = session.create_environment(&new_name(), &Actor::User);
            made.map(|_| ())
        }),
        ("import", |session, preview| {
            let rows = preview.rows.iter().map(|row| ChosenRow {
                name: row.variable.name.clone(),
                is_secret: false,
            });
            let chosen: Vec<ChosenRow> = rows.collect();
            let imported = session.import(&dev(), preview, &chosen, &Actor::User);
            imported.map(|_| ())
        }),
        ("export", |session, _| {
            let secrets = SecretsInExport::LeaveEmpty;
            let to = std::path::Path::new(EXPORT);
            let made = session.export(&dev(), ExportFormat::Dotenv, secrets, to, &Actor::User);
            made.map(|_| ())
        }),
        ("forget", |session, _| {
            session.forget_script_value(&dev(), &name("script"), &Actor::User)
        }),
        ("discard", |session, _| {
            session.discard_draft(&dev(), &Actor::User)
        }),
        ("copy", |session, _| {
            let copied = session.copy_secret(&dev(), &name("token"));
            copied.map(|_| ())
        }),
    ]
}

struct EndsTheHook<'a>(&'a Lab);

impl Drop for EndsTheHook<'_> {
    fn drop(&mut self) {
        self.0.workspace.changes.end_the_long_hook();
    }
}

fn while_git_switches(lab: &Lab, session: &WorkspaceSession, then: impl FnOnce()) {
    let changes = &lab.workspace.changes;
    changes.start_a_long_hook();
    thread::scope(|scope| {
        let _ends = EndsTheHook(lab);
        scope.spawn(|| switch(session));
        let started = Instant::now();
        while !changes.waits_for_the_hook() && started.elapsed() < Duration::from_secs(20) {
            thread::sleep(Duration::from_millis(1));
        }
        then();
    });
}

#[test]
fn an_action_pressed_during_a_switch_waits_and_then_does_nothing() {
    for (what, action) in actions() {
        let lab = lab_at(head("main"));
        lab.put_local(&dev(), "script", "7");
        lab.files.put(env_file(), "NEW=1\n");
        let session = lab.open();
        let kind = ImportKind::Dotenv;
        let preview = session.preview_import(&dev(), &kind, &env_file(), None);
        let preview = preview.unwrap();
        session.edit_variable(&dev(), set("a", "typed")).unwrap();
        while_git_switches(&lab, &session, || {
            thread::scope(|scope| {
                let _ends = EndsTheHook(&lab);
                let acting = scope.spawn(|| action(&session, &preview));
                thread::sleep(Duration::from_millis(50));
                assert!(!acting.is_finished(), "{what}");
                session.edit_variable(&dev(), set("a", "later")).unwrap();
                assert_eq!(shown(&session, &dev())[0].1, "later");
                assert!(!session.is_at_rest());
                lab.workspace.changes.end_the_long_hook();
                let answered = acting.join().unwrap();
                assert_eq!(answered, Err(SessionError::BranchMoved), "{what}");
            });
        });
        assert_eq!(session.overview().head.branch, branch("feature"));
        let documents = lab.workspace.documents.list().unwrap().documents;
        assert_eq!(documents, [dev()], "{what}");
        assert_eq!(lab.on_disk(&dev()).unwrap().0, environment(&[("a", "1")]));
        let (draft, _) = lab.draft_on_disk("main", &dev()).unwrap();
        assert!(draft.contains("later"), "{what}: {draft}");
        assert!(lab.files.text(std::path::Path::new(EXPORT)).is_none());
        assert_eq!(session.flush(), Ok(()));
        assert!(session.is_at_rest());
    }
}

#[test]
fn an_action_that_comes_after_a_switch_does_nothing_on_the_new_branch() {
    for (what, action) in actions() {
        let lab = lab_at(head("main"));
        lab.put_local(&dev(), "script", "7");
        lab.files.put(env_file(), "NEW=1\n");
        let session = lab.open();
        let kind = ImportKind::Dotenv;
        let preview = session.preview_import(&dev(), &kind, &env_file(), None);
        let preview = preview.unwrap();
        session.edit_variable(&dev(), set("a", "typed")).unwrap();
        lab.switch_git_to("feature");
        session.edit_variable(&dev(), set("a", "other")).unwrap();

        let answered = session.pressed_on(&branch("main"), |session| {
            session.flush().unwrap();
            action(session, &preview)
        });
        assert_eq!(answered, Err(SessionError::BranchMoved), "{what}");
        let documents = lab.workspace.documents.list().unwrap().documents;
        assert_eq!(documents, [dev()], "{what}");
        assert_eq!(lab.on_disk(&dev()).unwrap().0, environment(&[("a", "1")]));
        assert_eq!(shown(&session, &dev())[0].1, "other", "{what}");
        let (draft, _) = lab.draft_on_disk("feature", &dev()).unwrap();
        assert!(draft.contains("other"), "{what}: {draft}");
        assert!(lab.files.text(std::path::Path::new(EXPORT)).is_none());
        let pressed_now = action(&session, &preview);
        assert_ne!(pressed_now, Err(SessionError::BranchMoved), "{what}");
    }
}

#[test]
fn a_press_ends_with_its_work_also_when_the_work_breaks() {
    let lab = lab_at(head("main"));
    let session = lab.open();
    lab.switch_git_to("feature");
    session.edit_variable(&dev(), set("a", "typed")).unwrap();
    let discard = |session: &WorkspaceSession| session.discard_draft(&dev(), &Actor::User);
    session.pressed_on(&branch("main"), |session| {
        assert_eq!(session.pressed_on(&branch("feature"), discard), Ok(()));
        assert_eq!(discard(session), Err(SessionError::BranchMoved));
    });
    let broken = catch_unwind(AssertUnwindSafe(|| {
        session.pressed_on(&branch("main"), |_| panic!("the work breaks"));
    }));
    assert!(broken.is_err());
    assert_eq!(discard(&session), Ok(()));
}

#[test]
fn an_action_pressed_before_the_folder_got_git_is_done() {
    let lab = lab_at(no_git());
    let session = lab.open();
    session.edit_variable(&dev(), set("a", "typed")).unwrap();
    assert_eq!(init(&session), Ok(()));
    let saved = session.pressed_on(&BranchKey::NoGit, |session| {
        session.save(&dev(), &Answers::default(), &Actor::User)
    });
    assert!(saved.is_ok(), "{saved:?}");
    let saved = lab.on_disk(&dev()).unwrap().0;
    assert_eq!(saved, environment(&[("a", "typed")]));
}

#[test]
fn text_typed_during_a_switch_that_never_ends_is_written() {
    let lab = lab_at(head("main"));
    let session = lab.open();
    while_git_switches(&lab, &session, || {
        session.edit_variable(&dev(), set("a", "typed")).unwrap();
        thread::scope(|scope| {
            let _ends = EndsTheHook(&lab);
            let closing = scope.spawn(|| session.close());
            let started = Instant::now();
            while !closing.is_finished() && started.elapsed() < Duration::from_secs(20) {
                thread::sleep(Duration::from_millis(1));
            }
            assert!(closing.is_finished(), "close waits for git");
            assert_eq!(closing.join().unwrap(), Ok(()));
            assert!(lab.workspace.changes.waits_for_the_hook());
            let (draft, _) = lab.draft_on_disk("main", &dev()).unwrap();
            assert!(draft.contains("typed"), "{draft}");
        });
    });
    assert_eq!(session.overview().head.branch, branch("feature"));
    assert_eq!(shown(&session, &dev())[0].1, "1");
}

#[test]
fn a_save_pressed_during_a_switch_that_git_refuses_is_done() {
    let lab = lab_at(head("main"));
    let session = lab.open();
    session.edit_variable(&dev(), set("a", "typed")).unwrap();
    while_git_switches(&lab, &session, || {
        thread::scope(|scope| {
            let _ends = EndsTheHook(&lab);
            let saving = scope.spawn(|| session.save(&dev(), &Answers::default(), &Actor::User));
            thread::sleep(Duration::from_millis(50));
            assert!(!saving.is_finished());
            lab.workspace
                .changes
                .fail_next_write(ChangesError::IndexLocked);
            lab.workspace.changes.end_the_long_hook();
            assert!(saving.join().unwrap().is_ok());
        });
    });
    assert_eq!(session.overview().head.branch, branch("main"));
    assert_eq!(
        lab.on_disk(&dev()).unwrap().0,
        environment(&[("a", "typed")])
    );
}

#[test]
fn a_session_that_saves_is_not_at_rest() {
    let lab = lab_at(head("main"));
    let session = lab.open();
    session.edit_variable(&dev(), set("a", "typed")).unwrap();
    assert!(!session.is_at_rest());
    session.flush().unwrap();
    assert!(session.is_at_rest());
    let (start, has_started) = channel();
    let (end, has_ended) = channel();
    lab.workspace.documents.before_next_write(move || {
        start.send(()).unwrap();
        has_ended.recv().unwrap();
    });
    thread::scope(|scope| {
        let saving = scope.spawn(|| session.save(&dev(), &Answers::default(), &Actor::User));
        has_started.recv().unwrap();
        let is_at_rest = session.is_at_rest();
        end.send(()).unwrap();
        assert!(saving.join().unwrap().is_ok());
        assert!(!is_at_rest);
    });
    assert!(session.is_at_rest());
}
