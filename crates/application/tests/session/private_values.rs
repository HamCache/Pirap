use pirap_application::VariableEdit;
use pirap_application::ports::StoreError;
use pirap_application::save_guard::{Answers, SecretHolder};
use pirap_application::session::{SaveOutcome, SessionError, WorkspaceSession};
use pirap_domain::env_file::{ExportFormat, SecretsInExport};
use pirap_domain::{Actor, DocPath};

use crate::lab::{Lab, dev, environment, name, set, staging};

fn save(session: &WorkspaceSession) -> Result<SaveOutcome, SessionError> {
    session.save(&staging(), &Answers::default(), &Actor::User)
}

fn holder_of_the_copy(session: &WorkspaceSession, value: &str) -> Option<SecretHolder> {
    session
        .edit_variable(&staging(), set("note", value))
        .unwrap();
    match save(session).unwrap() {
        SaveOutcome::NeedsAnswer(findings) => findings[0].copy_of.clone(),
        _ => None,
    }
}

fn in_dev(variable: &str) -> Option<SecretHolder> {
    Some(SecretHolder {
        document: dev(),
        variable: name(variable),
    })
}

fn broken(file: &str) -> Option<StoreError> {
    Some(StoreError::Parse {
        file: file.to_owned(),
        line: None,
    })
}

fn lab() -> Lab {
    Lab::new([
        (dev(), environment(&[("pin", "")])),
        (staging(), environment(&[("note", "x")])),
    ])
}

fn tell_of_a_change(lab: &Lab, path: &DocPath) {
    let changed = pirap_application::ports::WatchEvent::DocumentsChanged(vec![path.clone()]);
    lab.workspace.watcher.send(&changed);
}

#[test]
fn a_new_secret_of_a_document_that_stays_broken_is_known() {
    let lab = lab();
    lab.put_secret(&dev(), "pin", "blue-horse-7");
    lab.workspace
        .documents
        .break_document(&dev(), broken("environments/dev.yaml"));
    let session = lab.open();
    assert_eq!(holder_of_the_copy(&session, "blue-horse-7"), in_dev("pin"));
    assert_eq!(holder_of_the_copy(&session, "green-owl-99"), None);
    lab.put_secret(&dev(), "pin", "green-owl-99");
    tell_of_a_change(&lab, &dev());
    assert_eq!(
        holder_of_the_copy(&session, "my green-owl-99"),
        in_dev("pin")
    );
}

#[test]
fn a_script_value_of_a_broken_document_is_a_secret_when_it_has_a_secret_slot() {
    let lab = lab();
    lab.put_secret(&dev(), "pin", "blue-horse-7");
    lab.put_local(&dev(), "pin", "green-owl-99");
    lab.put_local(&dev(), "city", "chiang mai");
    lab.workspace
        .documents
        .break_document(&dev(), broken("environments/dev.yaml"));
    let session = lab.open();
    assert_eq!(holder_of_the_copy(&session, "chiang mai"), None);
    assert_eq!(holder_of_the_copy(&session, "green-owl-99"), in_dev("pin"));
}

#[test]
fn the_secrets_that_a_deleted_environment_leaves_are_known() {
    let lab = lab();
    lab.put_secret(&dev(), "pin", "blue-horse-7");
    lab.workspace.git.put_on_another_branch(dev());
    let session = lab.open();
    session.delete_environment(&dev(), &Actor::User).unwrap();
    assert_eq!(holder_of_the_copy(&session, "blue-horse-7"), in_dev("pin"));
}

#[test]
fn a_document_that_works_again_labels_its_secrets_itself() {
    let lab = lab();
    lab.put_secret(&dev(), "pin", "blue-horse-7");
    let documents = &lab.workspace.documents;
    documents.break_document(&dev(), broken("environments/dev.yaml"));
    let session = lab.open();
    documents.break_document(&dev(), None);
    tell_of_a_change(&lab, &dev());
    let mut shown = session.document(&dev()).unwrap();
    assert_eq!(shown.rows.remove(0).name, name("pin"));
    assert_eq!(session.document(&dev()).unwrap().summary.problem, None);
}

#[test]
fn nothing_readable_is_written_until_every_secret_file_is_read() {
    let lab = lab();
    let documents = &lab.workspace.documents;
    documents.break_private_values(&dev(), broken("environments/dev.secret"));
    let session = lab.open();
    session
        .edit_variable(&staging(), set("note", "blue-horse-7"))
        .unwrap();
    session.flush().unwrap();
    let (draft, _) = lab.draft_on_disk("main", &staging()).unwrap();
    assert!(!draft.contains("blue-horse-7"), "{draft}");
    let refused = save(&session);
    assert!(
        matches!(&refused, Err(SessionError::SecretsUnread(StoreError::Parse { file, .. })) if file == "environments/dev.secret"),
        "{refused:?}"
    );
    documents.break_private_values(&dev(), None);
    let saved = save(&session).unwrap();
    assert!(matches!(saved, SaveOutcome::Saved { .. }), "{saved:?}");
}

#[test]
fn a_secret_of_a_draft_is_known_until_the_draft_is_gone() {
    let mut labelled = environment(&[("note", "x"), ("pin", "")]);
    labelled.variables_mut().unwrap()[1].value = pirap_domain::VariableValue::Secret;
    let lab = Lab::new([
        (dev(), labelled),
        (staging(), environment(&[("note", "x")])),
    ]);
    let session = lab.open();
    session
        .edit_variable(&dev(), set("pin", "blue-horse-7"))
        .unwrap();
    lab.workspace.documents.fail_next(StoreError::DiskFull);
    lab.switch_git_to("feature");
    assert!(lab.draft_on_disk("main", &dev()).is_some());
    let copy = "a blue-horse-7";
    assert_eq!(holder_of_the_copy(&session, copy), in_dev("pin"));
    session.discard_draft(&staging(), &Actor::User).unwrap();

    lab.switch_git_to("main");
    assert_eq!(holder_of_the_copy(&session, copy), in_dev("pin"));
    session
        .edit_variable(&dev(), set("pin", "green-owl-99"))
        .unwrap();
    assert_eq!(holder_of_the_copy(&session, copy), None);
    let copy = "a green-owl-99";
    assert_eq!(holder_of_the_copy(&session, copy), in_dev("pin"));
    session.discard_draft(&dev(), &Actor::User).unwrap();
    assert_eq!(holder_of_the_copy(&session, copy), None);
}

#[test]
fn a_secret_of_a_draft_that_cannot_be_written_is_known_on_another_branch() {
    let variables = [("pin", "file"), ("door", "file"), ("note", "x")];
    let lab = Lab::new([
        (dev(), environment(&variables)),
        (staging(), environment(&[("note", "x")])),
    ]);
    lab.put_local(&dev(), "door", "green-owl-9");
    let session = lab.open();
    for variable in ["pin", "door"] {
        let label = VariableEdit::LabelSecret(name(variable));
        session.edit_variable(&dev(), label).unwrap();
    }
    session
        .edit_variable(&dev(), set("pin", "blue-horse-7"))
        .unwrap();
    let documents = &lab.workspace.documents;
    documents.refuse_drafts(Some(StoreError::DiskFull));
    lab.switch_git_to("feature");
    for (copy, variable) in [("a blue-horse-7", "pin"), ("a green-owl-9", "door")] {
        assert_eq!(holder_of_the_copy(&session, copy), in_dev(variable));
    }
    let both = "blue-horse-7 green-owl-9";
    session.edit_variable(&dev(), set("note", both)).unwrap();
    let saved = session.save(&dev(), &Answers::default(), &Actor::User);
    assert!(
        matches!(saved, Ok(SaveOutcome::NeedsAnswer(_))),
        "{saved:?}"
    );
    session
        .edit_variable(&staging(), set("note", both))
        .unwrap();
    let switched = session.switch_environment(Some(&staging()), &Actor::User);
    assert_eq!(switched, Err(StoreError::DiskFull.into()));
    let history = lab.history_text();
    assert!(history.contains("*** ***"), "{history}");
}

#[test]
fn an_export_reads_a_mended_secret_file_again() {
    let lab = lab();
    let documents = &lab.workspace.documents;
    let session = lab.open();
    let (path, format) = (staging(), ExportFormat::Dotenv);
    let leave_empty = SecretsInExport::LeaveEmpty;
    let preview = || session.preview_export(&path, format, leave_empty).map(drop);
    let target = std::path::Path::new("/exports/staging.env");
    let export = || {
        let made = session.export(&path, format, leave_empty, target, &Actor::User);
        made.map(drop)
    };
    for run in [&preview as &dyn Fn() -> Result<(), SessionError>, &export] {
        documents.break_private_values(&dev(), broken("environments/dev.secret"));
        tell_of_a_change(&lab, &dev());
        let refused = run();
        assert!(
            matches!(refused, Err(SessionError::SecretsUnread(_))),
            "{refused:?}"
        );
        documents.break_private_values(&dev(), None);
        assert_eq!(run(), Ok(()));
    }
}
