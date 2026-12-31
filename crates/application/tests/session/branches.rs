use std::sync::atomic::{AtomicBool, Ordering};

use pirap_application::ports::{DocumentStore, StoreError, WatchEvent};
use pirap_application::save_guard::Answers;
use pirap_application::session::{EditPlace, Landed, Notice, SessionError, WorkspaceSession};
use pirap_domain::{Actor, DocPath, Document, Event, TabMenu, VariableValue};

use crate::lab::{Lab, branch, dev, environment, head, pairs, set, shown, staging};

#[test]
fn drafts_and_tabs_wait_with_their_branch_and_come_back() {
    let lab = Lab::new([
        (dev(), environment(&[("a", "main")])),
        (staging(), environment(&[("a", "s")])),
    ]);
    let session = lab.open();
    session.open_tab(TabMenu::Environment, &staging());
    session.open_tab(TabMenu::Environment, &dev());
    session.edit_variable(&dev(), set("a", "draft")).unwrap();
    session.flush().unwrap();
    let draft = lab.draft_on_disk("main", &dev()).unwrap();
    let tabs = session.overview().tabs;
    lab.take_notices();

    for round in 0..3 {
        lab.workspace
            .documents
            .edit_outside(dev(), environment(&[("a", "feature")]));
        lab.switch_git_to("feature");
        assert_eq!(shown(&session, &dev()), pairs(&[("a", "feature")]));
        let view = session.overview();
        assert_eq!(view.head.branch, branch("feature"));
        assert_eq!(view.tabs[&TabMenu::Environment].tabs, [staging()]);
        assert_eq!(view.drafts_by_branch[&branch("main")], 1);
        assert!(session.document(&dev()).unwrap().summary.draft.is_none());

        lab.workspace
            .documents
            .edit_outside(dev(), environment(&[("a", "main")]));
        lab.switch_git_to("main");
        assert_eq!(shown(&session, &dev()), pairs(&[("a", "draft")]));
        assert_eq!(session.overview().tabs, tabs, "round {round}");
        assert_eq!(lab.draft_on_disk("main", &dev()).unwrap(), draft);
        let view = session.document(&dev()).unwrap().summary;
        assert_eq!(view.draft.unwrap().conflict, None);
    }

    let switched = |from: &str, to: &str| Event::BranchSwitched {
        from: branch(from),
        to: branch(to),
    };
    let events = lab.events();
    assert_eq!(events.len(), 6);
    assert_eq!(events[0], (Actor::Git, switched("main", "feature")));
    assert_eq!(events[1], (Actor::Git, switched("feature", "main")));
    assert!(lab.take_notices().contains(&Notice::BranchSwitched {
        from: branch("main"),
        to: branch("feature"),
        kept_drafts: 1,
        restored_drafts: 0,
    }));
}

#[test]
fn an_edit_that_was_not_written_yet_is_kept_with_its_branch() {
    let lab = Lab::new([(dev(), environment(&[("a", "1")]))]);
    let session = lab.open();
    session.edit_variable(&dev(), set("a", "typed")).unwrap();
    lab.workspace.documents.fail_next(StoreError::DiskFull);
    lab.switch_git_to("feature");
    assert!(session.document(&dev()).unwrap().summary.draft.is_none());
    lab.switch_git_to("main");
    assert_eq!(shown(&session, &dev()), pairs(&[("a", "typed")]));
    assert!(lab.draft_on_disk("main", &dev()).is_some());
    assert!(lab.draft_on_disk("feature", &dev()).is_none());
}

#[test]
fn a_file_event_before_the_head_event_does_not_make_a_conflict() {
    use pirap_application::ports::WatchEvent;
    let lab = Lab::new([(dev(), environment(&[("a", "1")]))]);
    let session = lab.open();
    session.edit_variable(&dev(), set("a", "typed")).unwrap();
    lab.take_notices();
    lab.workspace.git.switch_to(head("feature"));
    lab.edit_outside(&dev(), environment(&[("a", "2")]));
    lab.workspace
        .watcher
        .send(&WatchEvent::HeadMoved(head("feature")));
    let notices = lab.take_notices();
    assert!(
        !notices
            .iter()
            .any(|n| matches!(n, Notice::DraftConflicts(_)))
    );
    let switches = notices
        .iter()
        .filter(|n| matches!(n, Notice::BranchSwitched { .. }));
    assert_eq!(switches.count(), 1);
    assert_eq!(shown(&session, &dev()), pairs(&[("a", "2")]));
}

#[test]
fn a_switch_while_the_app_was_closed_parks_the_tabs() {
    let lab = Lab::new([(dev(), environment(&[("a", "1")]))]);
    let session = lab.open();
    session.open_tab(TabMenu::Environment, &dev());
    session.edit_variable(&dev(), set("a", "typed")).unwrap();
    session.flush().unwrap();
    drop(session);
    lab.workspace.git.switch_to(head("feature"));
    let session = lab.open();
    assert!(
        session.overview().tabs[&TabMenu::Environment]
            .tabs
            .is_empty()
    );
    assert_eq!(shown(&session, &dev()), pairs(&[("a", "1")]));
    lab.switch_git_to("main");
    assert_eq!(session.overview().tabs[&TabMenu::Environment].tabs, [dev()]);
    assert_eq!(shown(&session, &dev()), pairs(&[("a", "typed")]));
}

#[test]
fn a_save_after_a_silent_switch_writes_nothing() {
    let lab = Lab::new([(dev(), environment(&[("a", "1")]))]);
    let session = lab.open();
    session.edit_variable(&dev(), set("a", "typed")).unwrap();
    lab.workspace.git.switch_to(head("feature"));
    let saved = session.save(&dev(), &Answers::default(), &Actor::User);
    assert_eq!(saved, Err(SessionError::BranchMoved));
    assert_eq!(lab.on_disk(&dev()).unwrap().0, environment(&[("a", "1")]));
    assert_eq!(session.overview().head.branch, branch("feature"));
    assert!(lab.draft_on_disk("main", &dev()).is_some());
}

#[test]
fn the_active_environment_comes_back_with_its_file() {
    let lab = Lab::new([(dev(), environment(&[]))]);
    let session = lab.open();
    session
        .switch_environment(Some(&dev()), &Actor::User)
        .unwrap();
    lab.workspace.documents.delete_outside(&dev());
    lab.switch_git_to("empty");
    assert_eq!(session.overview().active_environment, None);
    lab.workspace
        .documents
        .edit_outside(dev(), environment(&[]));
    lab.switch_git_to("main");
    assert_eq!(session.overview().active_environment, Some(dev()));
}

#[test]
fn the_branch_panel_tells_what_waits() {
    let lab = Lab::new([(dev(), environment(&[("a", "1")]))]);
    let session = lab.open();
    session.edit_variable(&dev(), set("a", "2")).unwrap();
    lab.workspace.git.set_uncommitted_ignore_line(true);
    let panel = session.branch_panel().unwrap();
    assert!(panel.must_commit_ignore_line);
    assert_eq!(panel.drafts_by_branch[&branch("main")], 1);
}

#[test]
fn a_folder_that_cannot_be_listed_closes_no_tab() {
    let lab = Lab::new([(dev(), environment(&[]))]);
    let session = lab.open();
    session.open_tab(TabMenu::Environment, &dev());
    session.flush().unwrap();
    lab.workspace.documents.fail_next(StoreError::DiskFull);
    lab.switch_git_to("feature");
    let trouble = Notice::Trouble(StoreError::DiskFull.into());
    assert!(lab.take_notices().contains(&trouble));
    assert_eq!(session.document(&dev()), None);
    session.refresh();
    assert!(session.document(&dev()).is_some());
    assert_eq!(session.overview().tabs[&TabMenu::Environment].tabs, [dev()]);
}

#[test]
fn every_one_of_many_documents_is_loaded_with_its_own_text() {
    let path = |number: usize| -> DocPath {
        let path = format!("environments/env-{number:03}.yaml");
        path.parse().unwrap()
    };
    let many = || (0..203).map(|number| (path(number), number.to_string()));
    let lab = Lab::new(many().map(|(path, value)| (path, environment(&[("A", &value)]))));
    let session = lab.open();
    let assert_all_shown = || {
        assert_eq!(session.overview().environments.len(), 203);
        for (path, value) in many() {
            assert_eq!(shown(&session, &path), pairs(&[("A", &value)]));
        }
    };
    assert_all_shown();
    session.refresh();
    assert_all_shown();
}

#[test]
fn nobody_sees_a_branch_without_its_draft_during_a_switch() {
    let lab = Lab::new([(dev(), environment(&[("a", "1")]))]);
    let session = lab.open();
    for branch in ["feature", "main"] {
        lab.switch_git_to(branch);
        session.edit_variable(&dev(), set("a", branch)).unwrap();
    }
    let is_done = AtomicBool::new(false);
    let seen_without: usize = std::thread::scope(|scope| {
        let look = || {
            let mut without = 0;
            while !is_done.load(Ordering::SeqCst) {
                let seen = session.overview();
                without += usize::from(!seen.drafts_by_branch.contains_key(&seen.head.branch));
                std::thread::sleep(std::time::Duration::from_nanos(1));
            }
            without
        };
        let lookers: Vec<_> = (0..2).map(|_| scope.spawn(look)).collect();
        for _ in 0..400 {
            lab.switch_git_to("feature");
            lab.switch_git_to("main");
        }
        is_done.store(true, Ordering::SeqCst);
        let counts = lookers.into_iter().map(|looker| looker.join().unwrap());
        counts.sum()
    });
    assert_eq!(seen_without, 0);
}

#[test]
fn a_late_head_event_does_not_bring_the_old_branch_back() {
    let lab = Lab::new([(dev(), environment(&[]))]);
    let session = lab.open();
    lab.switch_git_to("feature");
    let late = WatchEvent::HeadMoved(head("main"));
    lab.workspace.watcher.send(&late);
    assert_eq!(session.overview().head.branch, branch("feature"));
}

#[test]
fn a_file_that_git_could_take_is_told_once_until_that_changes() {
    use pirap_application::ports::{ExposedFile, NotPrivate, WatchEvent};
    let exposed = |file: &str| ExposedFile {
        file: format!("pirap/environments/{file}"),
        reason: NotPrivate::NotIgnored,
    };
    let lab = Lab::new([(dev(), environment(&[]))]);
    let told = || -> Vec<Notice> {
        let is_about_files =
            |notice: &Notice| matches!(notice, Notice::FilesExposed(_) | Notice::Trouble(_));
        let mut notices = lab.take_notices();
        notices.retain(is_about_files);
        notices
    };
    let documents = &lab.workspace.documents;
    let watcher = &lab.workspace.watcher;
    let one = vec![exposed("dev.secret")];
    documents.expose(Ok(one.clone()));
    let session = lab.open();
    assert_eq!(told(), [Notice::FilesExposed(one.clone())]);
    session.refresh();
    watcher.send(&WatchEvent::IgnoreRulesChanged);
    lab.switch_git_to("feature");
    assert_eq!(told(), []);

    let two = vec![exposed("dev.secret"), exposed("staging.secret")];
    documents.expose(Ok(two.clone()));
    watcher.send(&WatchEvent::IgnoreRulesChanged);
    assert_eq!(told(), [Notice::FilesExposed(two)]);
    documents.expose(Ok(Vec::new()));
    lab.switch_git_to("main");
    assert_eq!(told(), [Notice::FilesExposed(Vec::new())]);
    documents.expose(Ok(one.clone()));
    session.refresh();
    assert_eq!(told(), [Notice::FilesExposed(one)]);

    let failed = StoreError::Permission("/work/shop/pirap".into());
    documents.expose(Err(failed.clone()));
    documents.fail_next(StoreError::DiskFull);
    session.refresh();
    assert_eq!(told(), [Notice::Trouble(StoreError::DiskFull.into())]);
    session.refresh();
    session.refresh();
    assert_eq!(told(), [Notice::Trouble(failed.into())]);
    documents.expose(Ok(vec![exposed("dev.secret")]));
    documents.fail_next(StoreError::DiskFull);
    session.refresh();
    assert_eq!(
        told(),
        [
            Notice::Trouble(StoreError::DiskFull.into()),
            Notice::FilesExposed(vec![exposed("dev.secret")]),
        ]
    );
}

fn place(session: &WorkspaceSession) -> EditPlace {
    session.document(&dev()).unwrap().place
}

fn on_feature(lab: &Lab, document: Document) {
    lab.workspace.documents.edit_outside(dev(), document);
    lab.switch_git_to("feature");
}

fn on_main(lab: &Lab, document: Document) {
    lab.workspace.documents.edit_outside(dev(), document);
    lab.switch_git_to("main");
}

#[test]
fn an_edit_that_ends_after_a_switch_goes_to_the_branch_it_was_typed_on() {
    let of_main = || environment(&[("a", "main"), ("b", "1")]);
    let of_feature = || environment(&[("a", "feature")]);
    for (typed_before, is_written) in [(false, true), (true, true), (true, false)] {
        let lab = Lab::new([(dev(), of_main())]);
        let session = lab.open();
        let place = place(&session);
        if typed_before {
            session.edit_variable(&dev(), set("b", "2")).unwrap();
        }
        if is_written {
            session.flush().unwrap();
        } else {
            lab.workspace.documents.fail_next(StoreError::DiskFull);
        }
        on_feature(&lab, of_feature());

        let landed = session.edit_variable_at(&place, set("a", "typed"));
        assert_eq!(landed, Ok(Landed::OnTheBranchItCameFrom));
        assert_eq!(shown(&session, &dev()), pairs(&[("a", "feature")]));
        assert_eq!(session.document(&dev()).unwrap().summary.draft, None);
        assert_eq!(session.overview().drafts_by_branch[&branch("main")], 1);
        session.flush().unwrap();
        assert_eq!(lab.draft_on_disk("feature", &dev()), None);
        let (draft, _) = lab.draft_on_disk("main", &dev()).unwrap();
        assert!(draft.contains(r#""value":"typed""#), "{draft}");

        on_main(&lab, of_main());
        let b = if typed_before { "2" } else { "1" };
        let expected = pairs(&[("a", "typed"), ("b", b)]);
        assert_eq!(shown(&session, &dev()), expected);
        let draft = session.document(&dev()).unwrap().summary.draft.unwrap();
        assert_eq!(draft.conflict, None);
        let landed = session.edit_variable_at(&place, set("b", "3"));
        assert_eq!(landed, Ok(Landed::OnTheShownBranch));
        let expected = pairs(&[("a", "typed"), ("b", "3")]);
        assert_eq!(shown(&session, &dev()), expected);
    }
}

#[test]
fn an_undo_that_ends_after_a_switch_removes_the_draft_of_its_branch() {
    let lab = Lab::new([(dev(), environment(&[("a", "main")]))]);
    let session = lab.open();
    let place = place(&session);
    session.edit_variable(&dev(), set("a", "typed")).unwrap();
    session.flush().unwrap();
    on_feature(&lab, environment(&[("a", "feature")]));
    session.edit_variable_at(&place, set("a", "main")).unwrap();
    session.flush().unwrap();
    assert_eq!(lab.draft_on_disk("main", &dev()), None);
    assert!(session.overview().drafts_by_branch.is_empty());

    session.edit_variable_at(&place, set("a", "again")).unwrap();
    session.edit_variable_at(&place, set("a", "main")).unwrap();
    session.edit_variable_at(&place, set("a", "last")).unwrap();
    session.flush().unwrap();
    session.edit_variable_at(&place, set("a", "main")).unwrap();
    session.edit_variable_at(&place, set("a", "last")).unwrap();
    lab.workspace.documents.fail_next(StoreError::DiskFull);
    assert!(session.flush().is_err());
    session.flush().unwrap();
    let (draft, _) = lab.draft_on_disk("main", &dev()).unwrap();
    assert!(draft.contains(r#""value":"last""#), "{draft}");
}

#[test]
fn a_late_edit_during_a_write_is_kept() {
    let lab = Lab::new([(dev(), environment(&[("a", "main")]))]);
    let session = lab.open();
    let place = place(&session);
    on_feature(&lab, environment(&[("a", "feature")]));
    for (during, expected) in [("main", None), ("second", Some("second"))] {
        session.edit_variable_at(&place, set("a", "first")).unwrap();
        let (typing, at) = (session.clone(), place.clone());
        lab.workspace.documents.before_next_write(move || {
            typing.edit_variable_at(&at, set("a", during)).unwrap();
        });
        session.flush().unwrap();
        session.flush().unwrap();
        let draft = lab.draft_on_disk("main", &dev());
        let has_it = draft.map(|(text, _)| text.contains(during));
        assert_eq!(has_it, expected.map(|_| true));
    }
}

#[test]
fn a_late_secret_is_hidden_on_every_branch() {
    let mut labelled = environment(&[("pin", ""), ("a", "1")]);
    labelled.variables_mut().unwrap()[0].value = VariableValue::Secret;
    let lab = Lab::new([(dev(), labelled)]);
    let session = lab.open();
    let place = place(&session);
    on_feature(&lab, environment(&[("a", "feature")]));
    session
        .edit_variable(&dev(), set("a", "my blue-horse-7"))
        .unwrap();
    let differences =
        |session: &WorkspaceSession| format!("{:?}", session.draft_differences(&dev()));
    assert!(differences(&session).contains("my blue-horse-7"));
    let landed = session.edit_variable_at(&place, set("pin", "blue-horse-7"));
    assert_eq!(landed, Ok(Landed::OnTheBranchItCameFrom));
    assert!(!differences(&session).contains("blue-horse-7"));
    session
        .edit_variable(&dev(), set("a", "my  blue-horse-7"))
        .unwrap();
    session.flush().unwrap();
    for on in ["main", "feature"] {
        let (draft, secrets) = lab.draft_on_disk(on, &dev()).unwrap();
        assert!(!draft.contains("blue-horse-7"), "{on}: {draft}");
        assert_eq!(secrets.len(), 1, "{on}");
    }
    assert!(!format!("{place:?}").contains("feature"));
}

#[test]
fn a_draft_that_was_written_belongs_to_the_disk_after_its_branch_is_left() {
    let lab = Lab::new([(dev(), environment(&[("a", "main")]))]);
    let session = lab.open();
    session.edit_variable(&dev(), set("a", "typed")).unwrap();
    session.flush().unwrap();
    lab.switch_git_to("feature");
    let documents = &lab.workspace.documents;
    let mut loaded = documents
        .load_draft(&branch("main"), &dev())
        .unwrap()
        .unwrap();
    loaded.draft.document = environment(&[("a", "typed in another window")]);
    documents
        .save_draft(&loaded.draft, &loaded.secrets)
        .unwrap();
    lab.switch_git_to("main");
    let expected = pairs(&[("a", "typed in another window")]);
    assert_eq!(shown(&session, &dev()), expected);

    lab.switch_git_to("feature");
    documents.discard_draft(&branch("main"), &dev()).unwrap();
    lab.switch_git_to("third");
    assert!(session.overview().drafts_by_branch.is_empty());
}
