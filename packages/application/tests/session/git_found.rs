use std::collections::BTreeMap;
use std::sync::Arc;

use pirap_application::VariableEdit;
use pirap_application::ports::{DocumentStore, StoreError};
use pirap_application::save_guard::Answers;
use pirap_application::session::{Landed, Notice, SaveOutcome, WorkspaceSession};
use pirap_domain::{
    Actor, BranchKey, ContentHash, DocPath, Head, LabelledNames, SourceHashes, TabMenu,
    VariableValue, WorkspaceState,
};

use crate::lab::{Lab, branch, dev, environment, head, name, pairs, set, shown, staging};

fn no_git() -> Head {
    Head {
        branch: BranchKey::NoGit,
        commit: None,
    }
}

fn lab() -> Lab {
    let lab = Lab::new([
        (dev(), environment(&[("a", "1")])),
        (staging(), environment(&[("note", "x")])),
    ]);
    lab.workspace.git.switch_to(no_git());
    lab
}

fn git_comes(lab: &Lab, session: &WorkspaceSession) {
    lab.workspace.git.switch_to(head("main"));
    session.refresh();
}

fn drafts_on_disk(lab: &Lab) -> Vec<(BranchKey, String)> {
    let drafts = lab
        .workspace
        .documents
        .list_drafts()
        .expect("the drafts can be listed");
    drafts
        .into_iter()
        .map(|draft| (draft.branch, draft.path.to_string()))
        .collect()
}

fn with_a_draft_on_main(lab: &Lab) -> Arc<WorkspaceSession> {
    lab.workspace.git.switch_to(head("main"));
    let session = lab.open();
    session
        .edit_variable(&dev(), set("a", "of main"))
        .expect("the draft is made");
    session.flush().expect("the draft is written");
    lab.workspace.git.switch_to(no_git());
    session.refresh();
    assert_eq!(shown(&session, &dev()), pairs(&[("a", "1")]));
    session
}

fn kept(lab: &Lab) -> usize {
    let is_kept = |notice: &&Notice| matches!(notice, Notice::DraftFromBeforeGitKept { .. });
    lab.take_notices().iter().filter(is_kept).count()
}

#[test]
fn a_draft_whose_file_is_gone_keeps_its_tab() {
    let lab = lab();
    let session = lab.open();
    session.edit_variable(&dev(), set("a", "typed")).unwrap();
    session.open_tab(TabMenu::Environment, &dev());
    let place = session.document(&dev()).unwrap().place;
    lab.workspace.documents.delete_outside(&dev());
    session.refresh();
    git_comes(&lab, &session);
    let tabs = session.overview().tabs[&TabMenu::Environment].tabs.clone();
    assert_eq!(tabs, [dev()]);
    let landed = session.edit_variable_at(&place, set("a", "late"));
    assert_eq!(landed, Ok(Landed::OnTheShownBranch));
    session.flush().unwrap();
    assert_eq!(drafts_on_disk(&lab), [(branch("main"), dev().to_string())]);
}

#[test]
fn the_same_draft_on_both_sides_is_one() {
    let lab = lab();
    let session = with_a_draft_on_main(&lab);
    session.edit_variable(&dev(), set("a", "of main")).unwrap();
    git_comes(&lab, &session);
    assert_eq!(kept(&lab), 0);
    assert_eq!(drafts_on_disk(&lab), [(branch("main"), dev().to_string())]);
}

#[test]
fn a_draft_that_could_not_be_copied_stays_until_it_can_be_written() {
    let lab = lab();
    lab.workspace.git.switch_to(head("main"));
    let session = lab.open();
    let documents = &lab.workspace.documents;
    documents.refuse_drafts(Some(StoreError::DiskFull));
    session.edit_variable(&dev(), set("a", "of main")).unwrap();
    lab.workspace.git.switch_to(no_git());
    session.refresh();
    session
        .edit_variable(&dev(), set("a", "of no git"))
        .unwrap();
    git_comes(&lab, &session);
    assert_eq!(shown(&session, &dev()), pairs(&[("a", "of main")]));
    documents.refuse_drafts(None);
    session.flush().unwrap();
    let both = [BranchKey::NoGit, branch("main")].map(|branch| (branch, dev().to_string()));
    let mut found = drafts_on_disk(&lab);
    found.sort_by_key(|(branch, _)| *branch != BranchKey::NoGit);
    assert_eq!(found, both);
}

#[test]
fn a_draft_whose_own_file_is_gone_is_copied_from_memory() {
    let lab = lab();
    let session = with_a_draft_on_main(&lab);
    session
        .edit_variable(&dev(), set("a", "of no git"))
        .unwrap();
    session.flush().unwrap();
    let documents = &lab.workspace.documents;
    documents.discard_draft(&BranchKey::NoGit, &dev()).unwrap();
    git_comes(&lab, &session);
    assert_eq!(kept(&lab), 1);
    assert_eq!(shown(&session, &dev()), pairs(&[("a", "of main")]));
    assert_eq!(drafts_on_disk(&lab), [(branch("main"), dev().to_string())]);
}

#[test]
fn an_edit_during_the_last_write_is_in_the_copy() {
    let lab = lab();
    let session = with_a_draft_on_main(&lab);
    session
        .edit_variable(&dev(), set("a", "of no git"))
        .unwrap();
    let here = session.clone();
    let documents = &lab.workspace.documents;
    documents.before_next_write(move || here.edit_variable(&dev(), set("a", "later")).unwrap());
    git_comes(&lab, &session);
    assert_eq!(kept(&lab), 1);
    let copies = documents.drafts_kept_beside();
    let copies = copies.into_iter();
    let copies: Vec<_> = copies.map(|draft| (draft.branch, draft.document)).collect();
    let later = environment(&[("a", "later")]);
    assert_eq!(copies, [(branch("main"), later)]);
    assert_eq!(drafts_on_disk(&lab), [(branch("main"), dev().to_string())]);
}

#[test]
fn what_is_remembered_joins_what_the_branch_had() {
    let lab = lab();
    let session = with_a_draft_on_main(&lab);
    session
        .edit_variable(&dev(), set("a", "of no git"))
        .unwrap();
    session.edit_variable(&staging(), set("note", "y")).unwrap();
    session.close().unwrap();
    drop(session);
    let documents = &lab.workspace.documents;
    let read = |file: &str, paths: &[DocPath]| {
        let hash = ContentHash::of(file.as_bytes());
        let hashes = SourceHashes::from([(file.to_owned(), hash)]);
        let read = paths.iter().map(|path| (path.clone(), hashes.clone()));
        read.collect::<BTreeMap<_, _>>()
    };
    let state = WorkspaceState {
        sources_read_in_drafts: [
            (branch("main"), read(".main", &[dev()])),
            (BranchKey::NoGit, read(".none", &[dev(), staging()])),
        ]
        .into(),
        ..documents.load_state().unwrap()
    };
    documents.save_state(&state).unwrap();
    lab.workspace.git.switch_to(head("main"));
    lab.take_notices();
    let session = lab.open();
    assert_eq!(kept(&lab), 1);
    session.flush().unwrap();
    let mut expected = read(".main", &[dev()]);
    expected.extend(read(".none", &[staging()]));
    let state = documents.load_state().unwrap();
    assert_eq!(
        state.sources_read_in_drafts,
        [(branch("main"), expected)].into()
    );
}

#[test]
fn a_draft_that_left_the_branch_elsewhere_is_no_reason_for_a_copy() {
    let lab = lab();
    let session = with_a_draft_on_main(&lab);
    let documents = &lab.workspace.documents;
    documents.discard_draft(&branch("main"), &dev()).unwrap();
    session
        .edit_variable(&dev(), set("a", "of no git"))
        .unwrap();
    git_comes(&lab, &session);
    assert_eq!(kept(&lab), 0);
    assert_eq!(shown(&session, &dev()), pairs(&[("a", "of no git")]));
}

#[test]
fn an_undo_that_waits_on_the_branch_does_not_take_the_draft_along() {
    let lab = lab();
    lab.workspace.git.switch_to(head("main"));
    let session = lab.open();
    session.edit_variable(&dev(), set("a", "of main")).unwrap();
    session.flush().unwrap();
    let documents = &lab.workspace.documents;
    documents.refuse_drafts(Some(StoreError::DiskFull));
    session.edit_variable(&dev(), set("a", "1")).unwrap();
    lab.workspace.git.switch_to(no_git());
    session.refresh();
    session
        .edit_variable(&dev(), set("a", "of no git"))
        .unwrap();
    git_comes(&lab, &session);
    assert_eq!(shown(&session, &dev()), pairs(&[("a", "of no git")]));
    documents.refuse_drafts(None);
    session.flush().unwrap();
    assert_eq!(drafts_on_disk(&lab), [(branch("main"), dev().to_string())]);
}

#[test]
fn labels_that_the_branch_had_stay_known() {
    let mut labelled = environment(&[("note", "")]);
    labelled.variables_mut().unwrap()[0].value = VariableValue::Secret;
    let lab = Lab::new([(dev(), environment(&[("a", "1")])), (staging(), labelled)]);
    lab.workspace.git.switch_to(no_git());
    let documents = &lab.workspace.documents;
    let broken = StoreError::Parse {
        file: "environments/dev.yaml".to_owned(),
        line: None,
    };
    documents.break_document(&dev(), Some(broken));
    let session = lab.open();
    let names = LabelledNames::from([(dev(), [name("a")].into())]);
    let mut expected = names.clone();
    expected.insert(staging(), [name("note")].into());
    let main = branch("main");
    documents
        .change_labels(&|labels| labels.put(main.clone(), names.clone()))
        .unwrap();
    git_comes(&lab, &session);
    session.flush().unwrap();
    assert_eq!(documents.load_labels().unwrap().of(&main), Some(&expected));
}

#[test]
fn a_draft_that_was_saved_meanwhile_is_dropped() {
    let lab = lab();
    let session = with_a_draft_on_main(&lab);
    let documents = &lab.workspace.documents;
    documents.edit_outside(dev(), environment(&[("a", "of main")]));
    git_comes(&lab, &session);
    assert_eq!(session.document(&dev()).unwrap().summary.draft, None);
}

#[test]
fn a_secret_in_the_copy_is_still_known() {
    let lab = lab();
    let session = with_a_draft_on_main(&lab);
    let label = VariableEdit::LabelSecret(name("a"));
    for edit in [set("a", "blue-horse-7"), label] {
        session.edit_variable(&dev(), edit).unwrap();
    }
    git_comes(&lab, &session);
    assert_eq!(kept(&lab), 1);
    assert_eq!(drafts_on_disk(&lab), [(branch("main"), dev().to_string())]);
    let copy = set("note", "a blue-horse-7");
    session.edit_variable(&staging(), copy).unwrap();
    let asked = session.save(&staging(), &Answers::default(), &Actor::User);
    assert!(
        matches!(asked, Ok(SaveOutcome::NeedsAnswer(_))),
        "{asked:?}"
    );
}
