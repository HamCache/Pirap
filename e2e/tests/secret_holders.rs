mod support;

use std::fs;
use std::path::Path;

use pirap_application::VariableEdit;
use pirap_application::ports::StoreError;
use pirap_application::save_guard::Answers;
use pirap_application::session::{SaveOutcome, SessionError, WorkspaceSession};
use pirap_domain::env_file::{ExportFormat, SecretsInExport};
use pirap_domain::{Actor, DocPath};

use support::{
    TestFolder, assert_only_in_secret_files, commit_all, environment, files_that_hold, git, name,
    open, save_now, set, start, write,
};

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
        let Err(SessionError::SecretsUnread(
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

const PLAIN: &str = "pirap: 1\nvariables:\n- name: note\n  value: x\n- name: pin\n  value: y\n";

fn on_two_branches(root: &Path, app: &pirap_application::App) {
    git(root, &["init", "-q", "-b", "main"]);
    write(root, "pirap/environments/staging.yaml", PLAIN);
    write(root, "pirap/environments/dev.yaml", PLAIN);
    drop(open(app, root));
    commit_all(root, "main");
    git(root, &["switch", "-q", "-c", "feature"]);
}

fn asks_for(session: &WorkspaceSession, copy: &str, holder: Option<(&str, &str)>) {
    set(session, &staging(), "note", copy);
    let saved = session.save(&staging(), &Answers::default(), &Actor::User);
    let found = match &saved {
        Ok(SaveOutcome::NeedsAnswer(findings)) => findings[0].copy_of.as_ref(),
        _ => None,
    };
    let found = found.map(|holder| (holder.document.as_str(), holder.variable.as_str()));
    assert_eq!(found, holder, "{copy}: {saved:?}");
}

#[test]
fn a_secret_of_another_branch_is_still_a_secret() {
    let app_folder = TestFolder::new("app");
    let folder = TestFolder::new("other-branch");
    let root = folder.path();
    let app = start(app_folder.path());
    on_two_branches(root, &app);
    let (dev, only_there) = (environment("dev"), environment("only-there"));
    write(root, "pirap/environments/only-there.yaml", DEV);
    let session = open(&app, root);
    let label = |path: &DocPath, variable: &str, value: &str| {
        let label = VariableEdit::LabelSecret(name(variable));
        session.edit_variable(path, label).expect("it is there");
        set(&session, path, variable, value);
    };
    set(&session, &only_there, "pin", "blue-horse-7");
    save_now(&session, &only_there);
    label(&dev, "pin", "green-owl-99");
    save_now(&session, &dev);
    label(&staging(), "pin", "white-crow-5");
    set(
        &session,
        &staging(),
        "note",
        "token=sk_test_abcdefghij0123456789",
    );
    session.flush().expect("the draft is written");
    commit_all(root, "feature");
    git(root, &["switch", "-q", "main"]);

    let restarted = open(&start(app_folder.path()), root);
    session.refresh();
    for session in [&session, &restarted] {
        let of = |document, variable| Some((document, variable));
        let from_the_draft = of("environments/staging.yaml", "pin");
        asks_for(
            session,
            "a blue-horse-7",
            of("environments/only-there.yaml", "pin"),
        );
        asks_for(
            session,
            "a green-owl-99",
            of("environments/dev.yaml", "pin"),
        );
        asks_for(session, "a white-crow-5", from_the_draft);
        set(session, &staging(), "note", "x");
        set(session, &dev, "note", "green-owl-99");
        let own = session.save(&dev, &Answers::default(), &Actor::User);
        assert!(matches!(own, Ok(SaveOutcome::NeedsAnswer(_))), "{own:?}");
        session.discard_draft(&dev, &Actor::User).expect("it goes");
    }
    for value in ["blue-horse-7", "green-owl-99", "white-crow-5"] {
        assert_only_in_secret_files(&root.join("pirap"), value);
    }
}

#[test]
fn a_draft_with_secrets_that_cannot_be_read_stops_a_save_on_every_branch() {
    let app_folder = TestFolder::new("app");
    let folder = TestFolder::new("other-draft");
    let root = folder.path();
    let app = start(app_folder.path());
    on_two_branches(root, &app);
    let session = open(&app, root);
    let label = VariableEdit::LabelSecret(name("pin"));
    session
        .edit_variable(&staging(), label)
        .expect("it is there");
    set(&session, &staging(), "pin", VALUE);
    session.close().expect("everything is written");
    drop(session);
    git(root, &["switch", "-q", "main"]);
    let kept = files_that_hold(root, VALUE);
    let [secret_file] = &kept[..] else {
        panic!("{kept:?}");
    };
    let whole = fs::read_to_string(secret_file).expect("it was just found");
    fs::write(secret_file, format!("{whole}  \"cut")).expect("it is writable");
    let session = open(&app, root);
    let refused = type_a_copy(&session);
    assert!(
        matches!(&refused, Err(SessionError::SecretsUnread(StoreError::Parse { file, .. })) if file.contains("drafts/")),
        "{refused:?}"
    );
    fs::write(secret_file, whole).expect("it is writable");
    asks_for(&session, VALUE, Some(("environments/staging.yaml", "pin")));
}

#[test]
fn a_secret_file_of_no_draft_is_named_until_it_is_gone() {
    let app_folder = TestFolder::new("app");
    let folder = TestFolder::new("stray");
    let root = folder.path();
    workspace(root);
    let stray = "drafts/@nogit/notes/pin.secret";
    write(root, &format!("pirap/{stray}"), DEV_SECRET);
    let session = open(&start(app_folder.path()), root);
    let refused = type_a_copy(&session);
    let named = StoreError::Parse {
        file: stray.to_owned(),
        line: None,
    };
    assert!(
        matches!(&refused, Err(SessionError::SecretsUnread(error)) if *error == named),
        "{refused:?}"
    );
    fs::remove_file(root.join("pirap").join(stray)).expect("it is there");
    save_now(&session, &staging());
}

#[test]
fn a_script_value_labelled_in_a_draft_of_another_branch_is_still_a_secret() {
    let label = VariableEdit::LabelSecret(name("pin"));
    let (from, to) = (name("token"), name("pin"));
    let without_a_value = "pirap: 1\nvariables:\n- name: token\n  secret: true\n";
    for (yaml, label) in [
        (PLAIN, label),
        (without_a_value, VariableEdit::Rename { from, to }),
    ] {
        let app_folder = TestFolder::new("app");
        let folder = TestFolder::new("script-label");
        let root = folder.path();
        let app = start(app_folder.path());
        on_two_branches(root, &app);
        write(root, "pirap/environments/dev.yaml", yaml);
        commit_all(root, "feature");
        let local = "pirap: 1\nvalues:\n  pin: blue-horse-7\n";
        write(root, "pirap/environments/dev.local", local);
        let session = open(&app, root);
        let dev = environment("dev");
        session.edit_variable(&dev, label).expect("it is there");
        session.close().expect("the draft is written");
        drop(session);
        git(root, &["switch", "-q", "main"]);

        let session = open(&app, root);
        let asked = type_a_copy(&session);
        assert!(
            matches!(asked, Ok(SaveOutcome::NeedsAnswer(_))),
            "{asked:?}"
        );
        session.close().expect("everything is written");
        let holding = files_that_hold(root, VALUE);
        let is_private = |file: &std::path::PathBuf| {
            let ending = file.extension();
            ending.is_some_and(|ending| ending == "secret" || ending == "local")
        };
        assert!(holding.iter().all(is_private), "{holding:?}");
    }
}

#[test]
fn a_label_that_is_only_committed_on_another_branch_hides_its_script_value() {
    let app_folder = TestFolder::new("app");
    let folder = TestFolder::new("branch-label");
    let root = folder.path();
    let app = start(app_folder.path());
    on_two_branches(root, &app);
    write(root, "pirap/environments/dev.yaml", DEV);
    commit_all(root, "feature");
    let local = "pirap: 1\nvalues:\n  pin: blue-horse-7\n";
    write(root, "pirap/environments/dev.local", local);
    let session = open(&app, root);
    git(root, &["switch", "-q", "main"]);
    session.refresh();
    let restarted = open(&start(app_folder.path()), root);
    for session in [&session, &restarted] {
        let asked = type_a_copy(session);
        let holder = Some(("environments/dev.yaml", "pin"));
        assert!(
            matches!(asked, Ok(SaveOutcome::NeedsAnswer(_))),
            "{asked:?}"
        );
        asks_for(session, "a blue-horse-7", holder);
        session
            .discard_draft(&staging(), &Actor::User)
            .expect("it goes");
        session.close().expect("everything is written");
    }
    for file in files_that_hold(root, VALUE) {
        assert!(file.ends_with("dev.local"), "{}", file.display());
    }
    let labels = fs::read_to_string(root.join("pirap/.state/labels.yaml"));
    assert!(labels.expect("it was written").contains("pin"));
}

#[test]
fn a_script_value_labelled_in_an_open_draft_stays_a_secret_when_the_file_breaks() {
    for text in [None, Some(CONFLICT), Some(NEWER)] {
        let app_folder = TestFolder::new("app");
        let folder = TestFolder::new("open-draft");
        let root = folder.path();
        workspace(root);
        write(root, "pirap/environments/dev.yaml", PLAIN);
        let local = "pirap: 1\nvalues:\n  pin: blue-horse-7\n";
        write(root, "pirap/environments/dev.local", local);
        let session = open(&start(app_folder.path()), root);
        let label = VariableEdit::LabelSecret(name("pin"));
        session
            .edit_variable(&environment("dev"), label)
            .expect("it is there");
        session.flush().expect("the draft is written");
        let case = Case {
            yaml: "environments/dev.yaml",
            secret: "environments/dev.secret",
            text,
        };
        put(root, &case);
        session.refresh();
        let asked = type_a_copy(&session);
        assert!(
            matches!(asked, Ok(SaveOutcome::NeedsAnswer(_))),
            "{text:?}: {asked:?}"
        );
        session.close().expect("everything is written");
        for file in files_that_hold(root, VALUE) {
            let is_private = file
                .extension()
                .is_some_and(|ending| ending == "secret" || ending == "local");
            assert!(is_private, "{text:?}: {}", file.display());
        }
    }
}

#[test]
fn a_renamed_secret_leaves_the_value_of_another_branch_to_that_branch() {
    let (app_folder, folder) = (TestFolder::new("app"), TestFolder::new("renamed"));
    let root = folder.path();
    let app = start(app_folder.path());
    let both = "pirap: 1\nvariables:\n- name: token\n  secret: true\n- name: pin\n  secret: true\n";
    git(root, &["init", "-q", "-b", "main"]);
    write(root, "pirap/environments/dev.yaml", both);
    drop(open(&app, root));
    commit_all(root, "main");
    write(root, "pirap/environments/dev.secret", DEV_SECRET);
    git(root, &["switch", "-q", "-c", "feature"]);

    let dev = environment("dev");
    let session = open(&app, root);
    let (from, to) = (name("token"), name("pin"));
    for edit in [
        VariableEdit::Remove(to.clone()),
        VariableEdit::Rename { from, to },
    ] {
        session.edit_variable(&dev, edit).expect("it is there");
    }
    save_now(&session, &dev);
    commit_all(root, "feature");
    let shown = |session: &WorkspaceSession| {
        let pin = session.reveal_secret(&dev, &name("pin")).ok();
        pin.map(|value| value.expose().to_owned())
    };
    assert_eq!(shown(&session), None);
    session.close().expect("everything is written");
    drop(session);

    let session = open(&start(app_folder.path()), root);
    assert_eq!(shown(&session), None, "after a restart");
    git(root, &["switch", "-q", "main"]);
    session.refresh();
    assert_eq!(shown(&session).as_deref(), Some(VALUE));
    git(root, &["switch", "-q", "feature"]);
    session.refresh();
    assert_eq!(shown(&session), None, "back on the branch");
}
