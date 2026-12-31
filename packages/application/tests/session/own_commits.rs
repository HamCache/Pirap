use std::collections::BTreeMap;
use std::sync::Arc;
use std::thread;

use pirap_application::VariableEdit;
use pirap_application::ports::{ChangesError, DocumentStore, GitReader, StopSwitch, StoreError};
use pirap_application::session::{CommitOutcome, Landed, Notice, WorkspaceSession};
use pirap_domain::{
    BranchKey, CommitId, CommitInfo, ContentHash, Head, RunningCommit, SourceHashes, TabMenu,
    WorkspaceState,
};

use crate::lab::{Lab, branch, dev, environment, name, pairs, set, shown, staging};

const NOTES: &str = "pirap/notes.txt";

fn on_no_branch(digit: char) -> Head {
    let commit = CommitId::parse(&digit.to_string().repeat(40)).unwrap();
    Head {
        branch: BranchKey::Detached(commit.clone()),
        commit: Some(commit),
    }
}

fn lab() -> Lab {
    let lab = Lab::new([
        (dev(), environment(&[("a", "1"), ("pin", "file")])),
        (staging(), environment(&[("note", "x")])),
    ]);
    lab.workspace.git.switch_to(on_no_branch('a'));
    lab.workspace.changes.put_committed(NOTES, "old\n");
    lab.workspace.changes.put_staged(NOTES, Some("new\n"));
    lab
}

fn commit(session: &WorkspaceSession) {
    let made = session.commit("m", None, &StopSwitch::default());
    assert!(
        matches!(made, Ok(CommitOutcome::Committed { .. })),
        "{made:?}"
    );
}

fn typed() -> Vec<(String, String)> {
    pairs(&[("a", "typed"), ("pin", "file")])
}

fn drafts_on_disk(lab: &Lab) -> Vec<BranchKey> {
    let drafts = lab.workspace.documents.list_drafts().unwrap();
    drafts.into_iter().map(|draft| draft.branch).collect()
}

#[test]
fn drafts_follow_a_commit_of_pirap_that_is_on_no_branch() {
    for is_written in [true, false] {
        let lab = lab();
        let session = lab.open();
        session.open_tab(TabMenu::Environment, &dev());
        let place = session.document(&dev()).unwrap().place;
        session.edit_variable(&dev(), set("a", "typed")).unwrap();
        let documents = &lab.workspace.documents;
        if is_written {
            session.flush().unwrap();
        } else {
            documents.refuse_drafts(Some(StoreError::DiskFull));
        }
        lab.take_notices();
        commit(&session);
        let head = session.overview().head;
        assert_ne!(head, on_no_branch('a'));
        assert_eq!(shown(&session, &dev()), typed());
        let by_branch = session.overview().drafts_by_branch;
        assert_eq!(
            by_branch.into_iter().collect::<Vec<_>>(),
            [(head.branch.clone(), 1)]
        );
        assert_eq!(session.overview().tabs[&TabMenu::Environment].tabs, [dev()]);
        let is_a_switch = |notice: &Notice| matches!(notice, Notice::BranchSwitched { .. });
        assert!(!lab.take_notices().iter().any(is_a_switch));
        assert!(!lab.history_text().contains("branch_switched"));

        documents.refuse_drafts(None);
        let landed = session.edit_variable_at(&place, set("pin", "late"));
        assert_eq!(landed, Ok(Landed::OnTheShownBranch));
        session.close().unwrap();
        assert_eq!(drafts_on_disk(&lab), std::slice::from_ref(&head.branch));
        drop(session);
        let session = lab.open();
        let expected = pairs(&[("a", "typed"), ("pin", "late")]);
        assert_eq!(shown(&session, &dev()), expected);

        lab.switch_git_to("main");
        assert_eq!(session.document(&dev()).unwrap().summary.draft, None);
        lab.workspace.git.switch_to(head);
        session.refresh();
        assert_eq!(shown(&session, &dev()), expected);
    }
}

#[test]
fn what_is_known_of_the_labels_follows_the_commit() {
    let lab = lab();
    let session = lab.open();
    session
        .edit_variable(&dev(), VariableEdit::LabelSecret(name("pin")))
        .unwrap();
    let _ = session
        .save(&dev(), &Default::default(), &pirap_domain::Actor::User)
        .unwrap();
    commit(&session);
    session.flush().unwrap();
    let labels = lab.workspace.documents.load_labels().unwrap();
    let branches: Vec<_> = labels.branches().cloned().collect();
    assert_eq!(branches, [session.overview().head.branch]);
}

#[test]
fn drafts_follow_when_pirap_stopped_before_it_could_move_them() {
    let lab = lab();
    let session = lab.open();
    session.edit_variable(&dev(), set("a", "typed")).unwrap();
    session.flush().unwrap();
    let changes = &lab.workspace.changes;
    changes.start_a_long_hook();
    let state = thread::scope(|scope| {
        let committing = scope.spawn(|| commit(&session));
        while !changes.waits_for_the_hook() {
            thread::yield_now();
        }
        let state = lab.workspace.documents.load_state().unwrap();
        changes.end_the_long_hook();
        committing.join().unwrap();
        state
    });
    let after = session.overview().head;
    drop(session);

    for (head, follows) in [(after, true), (on_no_branch('b'), false)] {
        let lab = lab_after_a_stop(&state);
        lab.workspace
            .git
            .set_history(Vec::new(), lab_commits(&head, follows));
        lab.workspace.git.switch_to(head.clone());
        let session = lab.open();
        let draft = session.document(&dev()).unwrap().summary.draft;
        assert_eq!(draft.is_some(), follows);
        let expected = if follows { head } else { on_no_branch('a') };
        assert_eq!(drafts_on_disk(&lab), [expected.branch]);
        let state = lab.workspace.documents.load_state().unwrap();
        assert_eq!(state.running_commit, None);
    }
}

fn lab_after_a_stop(state: &WorkspaceState) -> Lab {
    let lab = lab();
    let session = lab.open();
    session.edit_variable(&dev(), set("a", "typed")).unwrap();
    session.close().unwrap();
    drop(session);
    lab.workspace.documents.save_state(state).unwrap();
    lab
}

fn lab_commits(head: &Head, follows: bool) -> Vec<CommitInfo> {
    let parent = on_no_branch(if follows { 'a' } else { 'c' });
    vec![CommitInfo {
        id: head.commit.clone().unwrap(),
        parents: parent.commit.into_iter().collect(),
        author: String::new(),
        committed_at: Default::default(),
        summary: String::new(),
        refs: Vec::new(),
    }]
}

#[test]
fn drafts_stay_with_the_commit_they_were_typed_on_when_git_moves() {
    let lab = lab();
    let session = lab.open();
    session.edit_variable(&dev(), set("a", "typed")).unwrap();
    session.flush().unwrap();
    commit(&session);
    let committed = session.overview().head;
    let next = on_no_branch('b');
    let mut commits = lab_commits(&next, true);
    commits[0].parents = committed.commit.clone().into_iter().collect();
    lab.workspace.git.set_history(Vec::new(), commits);
    lab.workspace.git.switch_to(next);
    session.refresh();
    assert_eq!(session.document(&dev()).unwrap().summary.draft, None);
    assert_eq!(drafts_on_disk(&lab), [committed.branch]);
}

#[test]
fn a_commit_on_a_branch_moves_nothing() {
    let lab = lab();
    lab.workspace.git.switch_to(crate::lab::head("main"));
    let session: Arc<WorkspaceSession> = lab.open();
    session.edit_variable(&dev(), set("a", "typed")).unwrap();
    session.flush().unwrap();
    commit(&session);
    assert_eq!(shown(&session, &dev()), typed());
    assert_eq!(drafts_on_disk(&lab), [branch("main")]);
}

#[test]
fn a_draft_that_is_undone_before_it_could_move_leaves_no_file() {
    let lab = lab();
    let session = lab.open();
    session.edit_variable(&dev(), set("a", "typed")).unwrap();
    session.flush().unwrap();
    let documents = &lab.workspace.documents;
    documents.refuse_drafts(Some(StoreError::DiskFull));
    commit(&session);
    let head = session.overview().head.branch;
    let by_branch = session.overview().drafts_by_branch;
    assert_eq!(by_branch.into_iter().collect::<Vec<_>>(), [(head, 1)]);
    session.edit_variable(&dev(), set("a", "1")).unwrap();
    documents.refuse_drafts(None);
    session.flush().unwrap();
    assert_eq!(drafts_on_disk(&lab), []);
}

#[test]
fn what_a_draft_read_from_its_sources_follows() {
    let lab = lab();
    let session = lab.open();
    session.edit_variable(&dev(), set("a", "typed")).unwrap();
    session.close().unwrap();
    drop(session);
    let documents = &lab.workspace.documents;
    let hashes = SourceHashes::from([(".env".to_owned(), ContentHash::of(b"a=1"))]);
    let read = BTreeMap::from([(dev(), hashes)]);
    let mut state = documents.load_state().unwrap();
    let before = on_no_branch('a').branch;
    state.sources_read_in_drafts = BTreeMap::from([(before, read.clone())]);
    documents.save_state(&state).unwrap();

    let session = lab.open();
    commit(&session);
    let after = session.overview().head.branch;
    let state = documents.load_state().unwrap();
    assert_eq!(
        state.sources_read_in_drafts,
        BTreeMap::from([(after, read)])
    );
}

#[test]
fn a_place_on_the_old_commit_is_there_again_after_a_way_back() {
    let lab = lab();
    let session = lab.open();
    commit(&session);
    lab.workspace.git.switch_to(on_no_branch('a'));
    session.refresh();
    let place = session.document(&dev()).unwrap().place;
    let landed = session.edit_variable_at(&place, set("a", "typed"));
    assert_eq!(landed, Ok(Landed::OnTheShownBranch));
    assert_eq!(shown(&session, &dev()), typed());
}

#[test]
fn a_commit_that_failed_takes_no_later_commit_along() {
    let lab = lab();
    let session = lab.open();
    session.edit_variable(&dev(), set("a", "typed")).unwrap();
    session.flush().unwrap();
    lab.workspace.changes.fail_next_write(ChangesError::Stopped);
    let made = session.commit("m", None, &StopSwitch::default());
    assert_eq!(made, Err(ChangesError::Stopped));
    assert_eq!(shown(&session, &dev()), typed());

    let next = on_no_branch('b');
    let git = &lab.workspace.git;
    git.set_history(Vec::new(), lab_commits(&next, true));
    git.switch_to(next);
    session.refresh();
    assert_eq!(session.document(&dev()).unwrap().summary.draft, None);
}

#[test]
fn drafts_follow_only_to_a_commit_that_is_built_on_theirs() {
    for follows in [true, false] {
        let lab = lab();
        let session = lab.open();
        session.edit_variable(&dev(), set("a", "typed")).unwrap();
        let theirs = on_no_branch('b');
        let (changes, git) = (&lab.workspace.changes, &lab.workspace.git);
        changes.start_a_long_hook();
        let made = thread::scope(|scope| {
            let committing = scope.spawn(|| session.commit("m", None, &StopSwitch::default()));
            while !changes.waits_for_the_hook() {
                thread::yield_now();
            }
            git.set_history(Vec::new(), lab_commits(&theirs, follows));
            git.switch_to(theirs);
            changes.end_the_long_hook();
            committing.join().unwrap()
        });
        let head = session.overview().head;
        let commit = head.commit.clone().unwrap();
        assert_eq!(
            made,
            Err(ChangesError::HeadMoved {
                commit,
                index_is_behind: false
            })
        );
        let draft = session.document(&dev()).unwrap().summary.draft;
        assert_eq!(draft.is_some(), follows);
        let expected = if follows { head } else { on_no_branch('a') };
        assert_eq!(drafts_on_disk(&lab), [expected.branch]);
        assert_eq!(
            lab.workspace.documents.load_state().unwrap().running_commit,
            None
        );
    }
}

fn id(digit: char) -> CommitId {
    CommitId::parse(&digit.to_string().repeat(40)).unwrap()
}

fn built_on(digit: char, parent: &CommitId) -> CommitInfo {
    CommitInfo {
        id: id(digit),
        parents: vec![parent.clone()],
        author: String::new(),
        committed_at: Default::default(),
        summary: String::new(),
        refs: Vec::new(),
    }
}

fn moves(lab: &Lab, session: &WorkspaceSession, commit: CommitInfo) {
    let git = &lab.workspace.git;
    git.add_commit(commit);
    session.refresh();
}

type Hook = fn(&Lab, &WorkspaceSession, &CommitId);

fn commit_with_a_hook(lab: &Arc<Lab>, session: &Arc<WorkspaceSession>, hook: Hook) {
    let (its, here) = (lab.clone(), session.clone());
    lab.workspace.changes.after_next_commit(move || {
        let ours = its.workspace.git.head().unwrap().commit.unwrap();
        here.refresh();
        hook(&its, &here, &ours);
    });
    commit(session);
}

#[test]
fn drafts_follow_to_where_the_hooks_of_our_commit_end() {
    let hooks: [(&str, Hook); 3] = [
        ("a second commit", |lab, _, ours| {
            lab.workspace.git.add_commit(built_on('d', ours));
        }),
        ("an amend", |lab, _, _| {
            lab.workspace.git.add_commit(built_on('d', &id('a')));
        }),
        ("two amends, one seen", |lab, session, _| {
            moves(lab, session, built_on('e', &id('a')));
            lab.workspace.git.add_commit(built_on('d', &id('a')));
        }),
    ];
    for (what, hook) in hooks {
        let lab = Arc::new(lab());
        let session = lab.open();
        session.edit_variable(&dev(), set("a", "typed")).unwrap();
        session.flush().unwrap();
        commit_with_a_hook(&lab, &session, hook);
        assert_eq!(shown(&session, &dev()), typed(), "{what}");
        let last = on_no_branch('d').branch;
        assert_eq!(session.overview().head.branch, last, "{what}");
        assert_eq!(drafts_on_disk(&lab), [last], "{what}");
        let state = lab.workspace.documents.load_state().unwrap();
        assert_eq!(state.running_commit, None, "{what}");
    }
}

#[test]
fn drafts_stay_when_the_user_goes_elsewhere_while_a_hook_runs() {
    let lab = Arc::new(lab());
    let session = lab.open();
    session.edit_variable(&dev(), set("a", "typed")).unwrap();
    session.flush().unwrap();
    commit_with_a_hook(&lab, &session, |lab, session, ours| {
        moves(lab, session, built_on('e', &id('c')));
        assert_eq!(session.document(&dev()).unwrap().summary.draft, None);
        let there = set("a", "typed there");
        session.edit_variable(&dev(), there).unwrap();
        lab.workspace.git.add_commit(built_on('d', ours));
    });
    assert_eq!(session.document(&dev()).unwrap().summary.draft, None);
    let drafts = drafts_on_disk(&lab);
    assert_eq!(drafts.len(), 2, "{drafts:?}");
    assert!(drafts.contains(&on_no_branch('e').branch), "{drafts:?}");
}

#[test]
fn an_amend_that_pirap_did_not_live_to_see_is_followed_at_the_next_start() {
    for (parent, fetched, follows) in [('a', 0, true), ('a', 300, true), ('c', 0, false)] {
        let lab = lab();
        lab.workspace.git.switch_to(on_no_branch('b'));
        let session = lab.open();
        session.edit_variable(&dev(), set("a", "typed")).unwrap();
        session.close().unwrap();
        drop(session);
        let documents = &lab.workspace.documents;
        let mut state = documents.load_state().unwrap();
        state.running_commit = Some(RunningCommit {
            started_on: id('a'),
            drafts_on: id('b'),
        });
        documents.save_state(&state).unwrap();
        let fetched = (0..fetched).map(|number| CommitInfo {
            id: CommitId::parse(&format!("{number:040x}")).unwrap(),
            ..built_on('f', &id('c'))
        });
        let ours = built_on('d', &id(parent));
        let git = &lab.workspace.git;
        git.set_history(Vec::new(), fetched.chain([ours]).collect());
        git.switch_to(on_no_branch('d'));
        let session = lab.open();
        let draft = session.document(&dev()).unwrap().summary.draft;
        assert_eq!(draft.is_some(), follows);
        assert_eq!(documents.load_state().unwrap().running_commit, None);
    }
}
