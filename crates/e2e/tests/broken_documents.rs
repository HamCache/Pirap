mod support;

use std::fs;
use std::path::Path;

use pirap_application::ports::StoreError;
use pirap_application::save_guard::Answers;
use pirap_application::session::{SaveOutcome, SessionError, WorkspaceSession};
use pirap_domain::env_file::{ExportFormat, SecretsInExport};
use pirap_domain::{Actor, DocPath};

use support::{TestFolder, assert_only_in_secret_files, environment, open, set, start, write};

const VALUE: &str = "blue-horse-7";
const DEV: &str = "pirap: 1\nvariables:\n- name: pin\n  secret: true\n";
const DEV_SECRET: &str = "pirap: 1\nsecrets:\n  variables/pin: blue-horse-7\n";
const CUT_SECRET: &str = "pirap: 1\nsecrets:\n  variables/pin: blue-horse-7\n  \"cut";
const NEWER_SECRET: &str = "pirap: 99\nsecrets:\n  variables/pin: blue-horse-7\n";
const CONFLICT: &str =
    "pirap: 1\n<<<<<<< HEAD\nvariables: []\n=======\nvariables:\n>>>>>>> feature\n";
const NEWER: &str = "pirap: 99\nvariables: []\n";

struct Case {
    yaml: &'static str,
    secret: &'static str,
    text: Option<&'static str>,
}

const CASES: [Case; 6] = [
    Case {
        yaml: "environments/dev.yaml",
        secret: "environments/dev.secret",
        text: Some(CONFLICT),
    },
    Case {
        yaml: "environments/dev.yaml",
        secret: "environments/dev.secret",
        text: Some(NEWER),
    },
    Case {
        yaml: "environments/dev.yaml",
        secret: "environments/dev.secret",
        text: None,
    },
    Case {
        yaml: "globals.yaml",
        secret: "globals.secret",
        text: None,
    },
    Case {
        yaml: "collections/orders/create.yaml",
        secret: "collections/orders/create.secret",
        text: Some("pirap: 1\n"),
    },
    Case {
        yaml: "collections/orders/create.yaml",
        secret: "collections/orders/create.secret",
        text: None,
    },
];

fn staging() -> DocPath {
    environment("staging")
}

fn workspace(root: &Path) {
    let staging = "pirap: 1\nvariables:\n- name: note\n  value: x\n";
    write(root, "pirap/environments/staging.yaml", staging);
}

fn put(root: &Path, case: &Case) {
    let yaml = format!("pirap/{}", case.yaml);
    match case.text {
        Some(text) => write(root, &yaml, text),
        None => {
            let _ = fs::remove_file(root.join(&yaml));
        }
    }
}

fn type_a_copy(session: &WorkspaceSession) -> Result<SaveOutcome, SessionError> {
    set(session, &staging(), "note", "my blue-horse-7");
    let _ = session.flush();
    session
        .switch_environment(Some(&staging()), &Actor::User)
        .expect("staging is open");
    session.save(&staging(), &Answers::default(), &Actor::User)
}

#[test]
fn a_secret_of_a_document_that_cannot_be_used_is_still_a_secret() {
    for case in &CASES {
        for breaks_while_open in [false, true] {
            let app_folder = TestFolder::new("app");
            let folder = TestFolder::new("broken");
            let root = folder.path();
            workspace(root);
            write(root, &format!("pirap/{}", case.secret), DEV_SECRET);
            write(root, &format!("pirap/{}", case.yaml), DEV);
            if !breaks_while_open {
                put(root, case);
            }
            let session = open(&start(app_folder.path()), root);
            if breaks_while_open {
                put(root, case);
                session.refresh();
            }
            let saved = type_a_copy(&session);
            let told = format!("{} {:?} {breaks_while_open}", case.yaml, case.text);
            let Ok(SaveOutcome::NeedsAnswer(findings)) = saved else {
                panic!("{told}: {saved:?}");
            };
            let holder = findings[0].copy_of.as_ref().expect("it is a copy");
            assert_eq!(holder.document.as_str(), case.yaml);
            assert_eq!(holder.variable.as_str(), "pin");
            session.close().expect("everything is written");
            assert_only_in_secret_files(&root.join("pirap"), VALUE);
        }
    }
}

#[test]
fn nothing_is_saved_or_exported_while_a_secret_file_cannot_be_read() {
    for (yaml, secret) in [
        (Some(DEV), CUT_SECRET),
        (Some(CONFLICT), CUT_SECRET),
        (Some(DEV), NEWER_SECRET),
        (None, CUT_SECRET),
    ] {
        let app_folder = TestFolder::new("app");
        let folder = TestFolder::new("broken-secret");
        let root = folder.path();
        workspace(root);
        write(root, "pirap/environments/dev.secret", secret);
        if let Some(yaml) = yaml {
            write(root, "pirap/environments/dev.yaml", yaml);
        }
        let session = open(&start(app_folder.path()), root);
        let refused = type_a_copy(&session);
        let Err(SessionError::Store(
            StoreError::Parse { file, .. } | StoreError::NewerFormat { file, .. },
        )) = refused
        else {
            panic!("{yaml:?} {secret:?}: {refused:?}");
        };
        assert_eq!(file, "environments/dev.secret");
        let export = |secrets| session.preview_export(&staging(), ExportFormat::Json, secrets);
        assert!(export(SecretsInExport::LeaveEmpty).is_err());
        assert!(export(SecretsInExport::Write).is_err());
        session.close().expect("everything is written");
        assert_only_in_secret_files(&root.join("pirap"), VALUE);
        drop(session);

        let session = open(&start(app_folder.path()), root);
        write(root, "pirap/environments/dev.secret", DEV_SECRET);
        let asked = session.save(&staging(), &Answers::default(), &Actor::User);
        assert!(
            matches!(asked, Ok(SaveOutcome::NeedsAnswer(_))),
            "{asked:?}"
        );
        let rows = session.document(&staging()).expect("it is open").rows;
        let note = pirap_application::RowValue::Plain("my blue-horse-7".to_owned());
        assert_eq!(rows[0].value, note);
    }
}
