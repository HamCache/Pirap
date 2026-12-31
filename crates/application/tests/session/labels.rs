use std::sync::Arc;

use pirap_application::VariableEdit;
use pirap_application::ports::{DocumentStore, StoreError, WatchEvent};
use pirap_application::save_guard::{Answers, SecretHolder};
use pirap_application::session::{Notice, SaveOutcome, WorkspaceSession};
use pirap_domain::env_file::{ExportFormat, SecretsInExport};
use pirap_domain::{
    Actor, BranchInfo, BranchName, CommitId, Document, FormatVersion, LabelledNames, VariableValue,
};

use crate::lab::{Lab, branch, dev, environment, name, set, staging};

const VALUE: &str = "blue-horse-7";

fn labelled() -> Document {
    let mut document = environment(&[("pin", "")]);
    document.variables_mut().unwrap()[0].value = VariableValue::Secret;
    document
}

fn plain() -> Document {
    environment(&[("pin", "other")])
}

fn lab(on_main: Document) -> Lab {
    let lab = Lab::new([(dev(), on_main), (staging(), environment(&[("note", "x")]))]);
    lab.put_local(&dev(), "pin", VALUE);
    lab
}

fn go_to(lab: &Lab, on: &str, document: Document) {
    lab.workspace.documents.edit_outside(dev(), document);
    lab.switch_git_to(on);
}

fn holder_of_a_copy(session: &WorkspaceSession) -> Option<SecretHolder> {
    let copy = format!("my {VALUE}");
    session
        .edit_variable(&staging(), set("note", &copy))
        .unwrap();
    let saved = session.save(&staging(), &Answers::default(), &Actor::User);
    let holder = match saved.unwrap() {
        SaveOutcome::NeedsAnswer(findings) => findings[0].copy_of.clone(),
        _ => None,
    };
    session.edit_variable(&staging(), set("note", "x")).unwrap();
    if holder.is_none() {
        let _ = session.save(&staging(), &Answers::default(), &Actor::User);
    }
    holder
}

fn is_known(session: &WorkspaceSession) -> bool {
    let pin = SecretHolder {
        document: dev(),
        variable: name("pin"),
    };
    holder_of_a_copy(session) == Some(pin)
}

fn assert_hidden(lab: &Lab, session: &WorkspaceSession) {
    let copy = format!("my {VALUE}");
    session
        .edit_variable(&staging(), set("note", &copy))
        .unwrap();
    for active in [Some(&staging()), None] {
        session.switch_environment(active, &Actor::User).unwrap();
    }
    assert!(!lab.history_text().contains(VALUE));
    let leave_empty = SecretsInExport::LeaveEmpty;
    let exported = session.preview_export(&staging(), ExportFormat::Json, leave_empty);
    assert_eq!(exported.unwrap().secrets(), 1);
    assert!(is_known(session));
}

#[test]
fn a_label_that_only_another_branch_has_makes_its_script_value_a_secret() {
    let broken = StoreError::Parse {
        file: "environments/dev.yaml".to_owned(),
        line: None,
    };
    let on_feature: [&dyn Fn(&Lab); 3] = [
        &|lab| go_to(lab, "feature", plain()),
        &|lab| {
            lab.workspace.documents.delete_outside(&dev());
            lab.switch_git_to("feature");
        },
        &|lab| {
            let documents = &lab.workspace.documents;
            documents.break_document(&dev(), Some(broken.clone()));
            lab.switch_git_to("feature");
        },
    ];
    for switch in on_feature {
        let lab = lab(labelled());
        let session = lab.open();
        switch(&lab);
        assert_hidden(&lab, &session);
        session.close().unwrap();
        drop(session);
        assert_hidden(&lab, &lab.open());
    }
}

#[test]
fn a_label_that_was_removed_on_its_branch_is_forgotten() {
    let lab = lab(labelled());
    let session = lab.open();
    go_to(&lab, "feature", plain());
    assert!(is_known(&session));
    go_to(&lab, "main", plain());
    go_to(&lab, "feature", plain());
    assert!(!is_known(&session));
    drop(session);
    assert!(!is_known(&lab.open()));
}

#[test]
fn a_label_that_is_saved_or_removed_in_pirap_counts_from_the_save() {
    let change = |session: &Arc<WorkspaceSession>, edit: fn(_) -> VariableEdit| {
        session.edit_variable(&dev(), edit(name("pin"))).unwrap();
        let answers = Answers::default();
        let saved = session.save(&dev(), &answers, &Actor::User).unwrap();
        assert!(matches!(saved, SaveOutcome::Saved { .. }), "{saved:?}");
    };
    let lab = lab(environment(&[("pin", "")]));
    lab.workspace.git.put_on_another_branch(dev());
    let session = lab.open();
    change(&session, VariableEdit::LabelSecret);
    let on_main = lab.on_disk(&dev()).unwrap().0;
    go_to(&lab, "feature", plain());
    assert!(is_known(&session));
    go_to(&lab, "main", on_main);
    change(&session, VariableEdit::RemoveSecretLabel);
    go_to(&lab, "feature", plain());
    assert!(!is_known(&session));

    go_to(&lab, "third", labelled());
    session.delete_environment(&dev(), &Actor::User).unwrap();
    go_to(&lab, "feature", plain());
    assert!(!is_known(&session));
}

#[test]
fn a_label_is_kept_while_its_branch_cannot_be_read_as_it_is() {
    let broken = StoreError::Parse {
        file: "environments/dev.yaml".to_owned(),
        line: None,
    };
    let lab = lab(labelled());
    let session = lab.open();
    let documents = &lab.workspace.documents;
    documents.edit_outside(dev(), plain());
    lab.workspace
        .watcher
        .send(&WatchEvent::DocumentsChanged(vec![dev()]));
    lab.switch_git_to("feature");
    assert!(is_known(&session), "a checkout writes files before HEAD");

    documents.edit_outside(dev(), labelled());
    lab.switch_git_to("main");
    documents.break_document(&dev(), Some(broken));
    lab.workspace
        .watcher
        .send(&WatchEvent::DocumentsChanged(vec![dev()]));
    assert!(is_known(&session), "the shown branch has it broken");
    lab.switch_git_to("feature");
    lab.switch_git_to("main");
    documents.break_document(&dev(), None);
    go_to(&lab, "feature", plain());
    assert!(is_known(&session));
}

#[test]
fn the_labels_of_a_branch_that_is_gone_are_forgotten() {
    let lab = lab(labelled());
    let session = lab.open();
    go_to(&lab, "feature", plain());
    let branches = |names: &[&str]| {
        let found = names.iter().map(|name| BranchInfo {
            name: BranchName::parse(name).unwrap(),
            tip: CommitId::parse(&"a".repeat(40)).unwrap(),
        });
        lab.workspace.git.set_history(found.collect(), Vec::new());
        session.branch_panel().unwrap();
    };
    branches(&[]);
    assert!(
        is_known(&session),
        "a list without the shown branch says nothing"
    );
    branches(&["feature", "main"]);
    assert!(is_known(&session));
    let copy = format!("my {VALUE}");
    session
        .edit_variable(&staging(), set("note", &copy))
        .unwrap();
    let shown = staging();
    let is_in_history = |active| {
        session.switch_environment(active, &Actor::User).unwrap();
        lab.history_text().contains(VALUE)
    };
    assert!(!is_in_history(Some(&shown)));
    branches(&["feature"]);
    assert!(is_in_history(None));
    assert!(!is_known(&session));
    session.flush().unwrap();
    drop(session);
    assert!(!is_known(&lab.open()));
}

#[test]
fn labels_that_could_not_be_written_wait_and_go_on_counting() {
    let lab = lab(labelled());
    let documents = &lab.workspace.documents;
    documents.refuse_labels(Some(StoreError::DiskFull));
    let session = lab.open();
    go_to(&lab, "feature", plain());
    let copy = format!("my {VALUE}");
    session
        .edit_variable(&staging(), set("note", &copy))
        .unwrap();
    let saved = session.save(&staging(), &Answers::default(), &Actor::User);
    assert!(
        matches!(saved, Ok(SaveOutcome::NeedsAnswer(_))),
        "{saved:?}"
    );
    session.discard_draft(&staging(), &Actor::User).unwrap_err();
    documents.refuse_labels(None);
    session.flush().unwrap();
    drop(session);
    assert!(is_known(&lab.open()));
}

#[test]
fn a_list_of_labels_of_a_newer_app_is_told_once_and_stops_nothing() {
    let lab = lab(labelled());
    let newer = StoreError::NewerFormat {
        file: ".state/labels.yaml".to_owned(),
        needed: FormatVersion::new(9.try_into().unwrap()),
    };
    let documents = &lab.workspace.documents;
    documents.refuse_labels(Some(newer.clone()));
    let session = lab.open();
    go_to(&lab, "feature", plain());
    assert!(is_known(&session));
    session.flush().unwrap();
    let told = lab.take_notices().into_iter();
    let told = told.filter(|notice| *notice == Notice::Trouble(newer.clone().into()));
    assert_eq!(told.count(), 1);
}

#[test]
fn a_label_that_arrives_from_outside_counts_on_the_next_branch() {
    let lab = lab(plain());
    let session = lab.open();
    lab.edit_outside(&dev(), labelled());
    go_to(&lab, "feature", plain());
    assert!(is_known(&session));
}

#[test]
fn a_label_that_left_the_shown_branch_hides_nothing_there() {
    let lab = lab(labelled());
    let session = lab.open();
    lab.edit_outside(&dev(), plain());
    assert!(!is_known(&session));
}

#[test]
fn a_branch_whose_folder_cannot_be_listed_keeps_its_labels() {
    let lab = lab(labelled());
    let session = lab.open();
    go_to(&lab, "feature", plain());
    session.flush().unwrap();
    lab.workspace.documents.fail_next(StoreError::DiskFull);
    lab.switch_git_to("main");
    let is_unlisted = |notice: &Notice| *notice == Notice::Trouble(StoreError::DiskFull.into());
    assert!(lab.take_notices().iter().any(is_unlisted));
    lab.switch_git_to("feature");
    assert!(is_known(&session));
}

#[test]
fn a_label_that_another_window_found_counts_after_a_refresh_or_a_switch() {
    let steps: [fn(&Lab, &WorkspaceSession); 2] = [
        |_, session| session.refresh(),
        |lab, _| lab.switch_git_to("feature"),
    ];
    for step in steps {
        let lab = lab(plain());
        let session = lab.open();
        let names = LabelledNames::from([(dev(), [name("pin")].into())]);
        let found = lab
            .workspace
            .documents
            .change_labels(&|labels| labels.put(branch("third"), names.clone()));
        found.unwrap();
        assert!(!is_known(&session));
        step(&lab, &session);
        assert!(is_known(&session));
    }
}
