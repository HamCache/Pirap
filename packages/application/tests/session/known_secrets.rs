use pirap_application::VariableEdit;
use pirap_application::ports::{DocumentStore, SecretChanges, StopSwitch, StoreError};
use pirap_application::save_guard::Answers;
use pirap_application::session::{
    CommitOutcome, NewName, SaveOutcome, SessionError, WorkspaceSession,
};
use pirap_domain::env_file::{ExportFormat, SecretsInExport};
use pirap_domain::{
    Actor, DocPath, Document, FormatVersion, SecretSlot, SecretValue, VariableValue,
};

use crate::lab::{Lab, dev, environment, name, set, staging};

const FROM_A_SCRIPT: &str = "green-owl-9";
const TYPED: &str = "blue-horse-7";
const NOTES: &str = "pirap/notes.txt";

#[derive(Debug, Clone, Copy, PartialEq)]
enum Label {
    File,
    Draft,
    WaitingDraft,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum File {
    Plain,
    Broken,
    Deleted,
    Newer,
}

#[derive(Debug, Clone, Copy)]
struct Case {
    label: Label,
    file: File,
    is_on_another_branch: bool,
    is_restarted: bool,
}

fn cases() -> Vec<Case> {
    let mut cases = Vec::new();
    for label in [Label::File, Label::Draft, Label::WaitingDraft] {
        for file in [File::Plain, File::Broken, File::Deleted, File::Newer] {
            for is_on_another_branch in [false, true] {
                for is_restarted in [false, true] {
                    cases.push(Case {
                        label,
                        file,
                        is_on_another_branch,
                        is_restarted,
                    });
                }
            }
        }
    }
    let is_possible = |case: &Case| {
        let is_lost = case.is_restarted && case.label == Label::WaitingDraft;
        let has_no_label =
            case.label == Label::File && case.file == File::Plain && !case.is_on_another_branch;
        !is_lost && !has_no_label
    };
    cases.retain(is_possible);
    cases
}

fn plain() -> Document {
    environment(&[("door", "file")])
}

fn labelled() -> Document {
    let mut document = plain();
    document.variables_mut().unwrap()[0].value = VariableValue::Secret;
    document
}

fn change_the_file(lab: &Lab, file: File) {
    let documents = &lab.workspace.documents;
    let broken = match file {
        File::Plain => return documents.edit_outside(dev(), plain()),
        File::Deleted => return documents.delete_outside(&dev()),
        File::Broken => StoreError::Parse {
            file: "environments/dev.yaml".to_owned(),
            line: Some(2),
        },
        File::Newer => StoreError::NewerFormat {
            file: "environments/dev.yaml".to_owned(),
            needed: FormatVersion::new(9.try_into().unwrap()),
        },
    };
    documents.break_document(&dev(), Some(broken));
}

fn leaks(lab: &Lab, session: &WorkspaceSession, value: &str) -> Vec<&'static str> {
    let copy = format!("a {value}");
    session
        .edit_variable(&staging(), set("note", &copy))
        .unwrap();
    for active in [Some(&staging()), None] {
        let _ = session.switch_environment(active, &Actor::User);
    }
    let leave_empty = SecretsInExport::LeaveEmpty;
    let exported = session.preview_export(&staging(), ExportFormat::Json, leave_empty);
    let saved = session.save(&staging(), &Answers::default(), &Actor::User);
    lab.workspace.changes.put_committed(NOTES, "old\n");
    let staged = format!("old\n{copy}\n");
    lab.workspace.changes.put_staged(NOTES, Some(&staged));
    let committed = session.commit("m", None, &StopSwitch::default());
    let checks = [
        ("history", !lab.history_text().contains(value)),
        ("export", exported.unwrap().secrets() == 1),
        ("save", matches!(saved, Ok(SaveOutcome::NeedsAnswer(_)))),
        (
            "commit",
            matches!(committed, Ok(CommitOutcome::NeedsAnswer { .. })),
        ),
    ];
    let leaks = checks.into_iter().filter(|(_, is_kept)| !is_kept);
    leaks.map(|(place, _)| place).collect()
}

#[test]
fn a_labelled_value_is_known_wherever_its_label_is() {
    let mut found = Vec::new();
    for case in cases() {
        for value in [FROM_A_SCRIPT, TYPED] {
            let is_labelled = case.label == Label::File;
            let on_main = if is_labelled { labelled() } else { plain() };
            let note = environment(&[("note", "x")]);
            let lab = Lab::new([(dev(), on_main), (staging(), note)]);
            lab.put_local(&dev(), "door", FROM_A_SCRIPT);
            if is_labelled {
                lab.put_secret(&dev(), "door", TYPED);
            }
            let documents = &lab.workspace.documents;
            let mut session = lab.open();
            if !is_labelled {
                let label = VariableEdit::LabelSecret(name("door"));
                session.edit_variable(&dev(), label).unwrap();
                if value == TYPED {
                    session.edit_variable(&dev(), set("door", TYPED)).unwrap();
                }
            }
            if case.label == Label::WaitingDraft {
                documents.refuse_drafts(Some(StoreError::DiskFull));
            } else {
                session.flush().unwrap();
            }
            change_the_file(&lab, case.file);
            if case.is_on_another_branch {
                lab.switch_git_to("feature");
            } else {
                session.refresh();
            }
            if case.is_restarted {
                session.close().unwrap();
                session = lab.open();
            }
            let leaks = leaks(&lab, &session, value);
            if !leaks.is_empty() {
                found.push(format!("{case:?} {value}: {leaks:?}"));
            }
        }
    }
    assert!(found.is_empty(), "{:#?}", found);
}

fn history_after_a_copy(lab: &Lab, session: &WorkspaceSession, value: &str) -> String {
    let copy = format!("a {value}");
    session
        .edit_variable(&staging(), set("note", &copy))
        .unwrap();
    session
        .switch_environment(Some(&staging()), &Actor::User)
        .unwrap();
    lab.history_text()
}

#[test]
fn a_value_that_only_its_name_gives_away_is_known_in_a_draft_and_without_a_file() {
    for is_in_a_draft in [true, false] {
        let lab = Lab::new([
            (dev(), environment(&[("password", "")])),
            (staging(), environment(&[("note", "x")])),
        ]);
        let value = "hunter-22";
        if !is_in_a_draft {
            lab.put_local(&dev(), "password", value);
            lab.workspace.documents.delete_outside(&dev());
        }
        let session = lab.open();
        if is_in_a_draft {
            session
                .edit_variable(&dev(), set("password", value))
                .unwrap();
        }
        let history = history_after_a_copy(&lab, &session, value);
        assert!(history.contains("a ***"), "{is_in_a_draft}: {history}");
    }
}

#[test]
fn a_secret_that_is_not_a_variable_is_known_while_its_document_is_broken() {
    let lab = Lab::new([(dev(), plain()), (staging(), environment(&[("note", "x")]))]);
    let slot = SecretSlot::auth(&name("token"));
    let changes = SecretChanges {
        set: [(slot, SecretValue::new(TYPED))].into(),
        ..SecretChanges::default()
    };
    let documents = &lab.workspace.documents;
    documents.change_secrets(&dev(), changes).unwrap();
    change_the_file(&lab, File::Broken);
    let session = lab.open();
    session
        .edit_variable(&staging(), set("note", TYPED))
        .unwrap();
    let saved = session.save(&staging(), &Answers::default(), &Actor::User);
    let Ok(SaveOutcome::NeedsAnswer(findings)) = saved else {
        panic!("{saved:?}");
    };
    let holder = findings[0].copy_of.as_ref().unwrap();
    assert_eq!(
        (&holder.document, &holder.variable),
        (&dev(), &name("auth_token"))
    );
}

#[test]
fn a_secret_of_a_form_and_a_token_are_known_wherever_they_are() {
    let create: DocPath = "collections/orders/create.yaml".parse().unwrap();
    let json = r#"{"auth":{"type":"oauth2","client_id":"a"}}"#;
    let request = Document::Request(Box::new(serde_json::from_str(json).unwrap()));
    for slot in ["auth/client_secret", "oauth2/access_token"] {
        for is_deleted in [false, true] {
            let note = environment(&[("note", "x")]);
            let lab = Lab::new([(create.clone(), request.clone()), (staging(), note)]);
            let slot = SecretSlot::parse(slot).unwrap();
            let changes = SecretChanges {
                set: [(slot.clone(), SecretValue::new(TYPED))].into(),
                ..SecretChanges::default()
            };
            let documents = &lab.workspace.documents;
            documents.change_secrets(&create, changes).unwrap();
            if is_deleted {
                documents.delete_outside(&create);
            }
            let leaks = leaks(&lab, &lab.open(), TYPED);
            assert!(leaks.is_empty(), "{slot} {is_deleted}: {leaks:?}");
        }
    }
}

#[test]
fn a_new_name_is_checked_against_the_labels_of_the_draft_of_its_document() {
    let lab = Lab::new([(dev(), plain())]);
    let session = lab.open();
    let label = VariableEdit::LabelSecret(name("door"));
    session.edit_variable(&dev(), label).unwrap();
    session.edit_variable(&dev(), set("door", TYPED)).unwrap();
    let title = NewName::parse(&format!("a {TYPED}")).unwrap();
    let renamed = session.rename_environment(&dev(), &title, &Actor::User);
    assert_eq!(renamed.err(), Some(SessionError::NameLooksSecret));
}
