mod support;

use std::fs::{self, Permissions};
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

use pirap_application::ports::StoreError;
use pirap_application::save_guard::{Answer, Answers};
use pirap_application::session::{ChosenRow, SaveOutcome, SessionError};
use pirap_domain::{Actor, DocPath, Document, ImportKind, TabMenu};

use support::stall::{StallingDisk, kill_at_write};
use support::{
    TestFolder, add, answer, assert_index_is_clean, assert_only_in_secret_files, child_folder,
    environment, files_that_hold, git, hashes_below, name, open, save, save_now, set, start, write,
};

const EMPTY: &str = "pirap: 1\nvariables: []\n";
const VALUE: &str = "typed-value-c41d";

fn token_shaped() -> String {
    ["ghp", "_", &"a1B2c3D4e5F6".repeat(3)].concat()
}

fn yaml(root: &Path) -> String {
    fs::read_to_string(root.join("pirap/environments/dev.yaml")).expect("the file is there")
}

fn check_every_button(root: &Path, app_folder: &Path) {
    write(root, "pirap/environments/dev.yaml", EMPTY);
    let session = open(&start(app_folder), root);
    let dev = environment("dev");
    let shaped = token_shaped();
    for (variable, value) in [
        ("stripe_key", VALUE),
        ("note", shaped.as_str()),
        ("region", "ap-southeast-1"),
        ("api_token", "{{other}}"),
    ] {
        add(&session, &dev, variable, value);
    }
    let before = yaml(root);
    let SaveOutcome::NeedsAnswer(findings) = save(&session, &dev) else {
        panic!("the guard asks first");
    };
    assert_eq!(findings.len(), 2, "{findings:?}");
    assert_eq!(yaml(root), before);
    for value in [VALUE, &shaped] {
        assert!(!files_that_hold(&root.join("pirap/drafts"), value).is_empty());
        assert_only_in_secret_files(root, value);
    }

    session.open_tab(TabMenu::Environment, &dev);
    session.close_tab(TabMenu::Environment, &dev);
    session.close().expect("everything is written");
    drop(session);
    for value in [VALUE, &shaped] {
        assert_only_in_secret_files(root, value);
    }
    let session = open(&start(app_folder), root);
    answer(&session, &dev, Answer::KeepSecret);
    for value in [VALUE, &shaped] {
        assert_only_in_secret_files(root, value);
        assert!(!files_that_hold(&root.join("pirap/environments"), value).is_empty());
    }

    add(&session, &dev, "pay_key", "kept-as-it-is");
    answer(&session, &dev, Answer::SaveAsItIs);
    assert!(yaml(root).contains("kept-as-it-is"));
    set(&session, &dev, "region", "eu-west-1");
    assert!(matches!(save(&session, &dev), SaveOutcome::NeedsAnswer(_)));
    answer(&session, &dev, Answer::NotASecret);
    drop(session);

    let session = open(&start(app_folder), root);
    set(&session, &dev, "region", "us-east-1");
    save_now(&session, &dev);
    assert!(files_that_hold(app_folder, "kept-as-it-is").is_empty());
    set(&session, &dev, "pay_key", "another-value");
    assert!(matches!(save(&session, &dev), SaveOutcome::NeedsAnswer(_)));
}

#[test]
fn every_button_does_what_it_says_in_a_repository() {
    let app_folder = TestFolder::new("app");
    let folder = TestFolder::new("guard");
    git(folder.path(), &["init", "-q"]);
    check_every_button(folder.path(), app_folder.path());
    git(folder.path(), &["add", "-A"]);
    assert_index_is_clean(folder.path(), &[VALUE, &token_shaped()]);
}

#[test]
fn every_button_does_what_it_says_without_git() {
    let app_folder = TestFolder::new("app");
    let folder = TestFolder::new("guard");
    check_every_button(folder.path(), app_folder.path());
}

#[test]
fn a_save_of_a_read_only_file_writes_nothing_and_keeps_the_draft() {
    let (app_folder, folder) = (TestFolder::new("app"), TestFolder::new("read-only"));
    let root = folder.path();
    let header = |value: &str| {
        format!(
            "pirap: 1\nheader_sets:\n- name: api\n  headers:\n  - name: Authorization\n    value: {value}\n"
        )
    };
    write(root, "pirap/workspace.yaml", &header("none"));
    write(root, "pirap/globals.yaml", EMPTY);
    let session = open(&start(app_folder.path()), root);
    let workspace = DocPath::workspace();
    session
        .edit_document(&workspace, |document| {
            let Document::Workspace(workspace) = document else {
                panic!("this is the workspace file");
            };
            workspace.header_sets[0].headers[0].value = format!("Bearer {VALUE}");
        })
        .expect("the edit fits");
    session.flush().expect("the draft is written");
    let SaveOutcome::NeedsAnswer(findings) = save(&session, &workspace) else {
        panic!("the guard asks first");
    };

    let file = root.join("pirap/workspace.yaml");
    let set_mode = |mode| fs::set_permissions(&file, Permissions::from_mode(mode));
    set_mode(0o444).expect("the mode changes");
    let (files, answers) = (hashes_below(root), hashes_below(app_folder.path()));
    for answer in [Answer::KeepSecret, Answer::NotASecret] {
        let answer = Answers::the_same_for(&findings, answer);
        let refused = session.save(&workspace, &answer, &Actor::User);
        let no_permission = StoreError::Permission(file.clone());
        assert_eq!(refused, Err(SessionError::Store(no_permission)));
        assert_eq!(hashes_below(root), files);
        assert_eq!(hashes_below(app_folder.path()), answers);
    }
    let view = session.document(&workspace).expect("the document is open");
    assert!(view.summary.draft.is_some());

    set_mode(0o644).expect("the mode changes");
    answer(&session, &workspace, Answer::KeepSecret);
    assert_only_in_secret_files(root, VALUE);
}

#[test]
fn a_label_removed_in_the_import_is_not_asked_about() {
    let app_folder = TestFolder::new("app");
    let folder = TestFolder::new("import");
    let root = folder.path();
    write(root, "pirap/environments/dev.yaml", EMPTY);
    write(root, ".env", "API_KEY=not-so-secret\n");
    let session = open(&start(app_folder.path()), root);
    let dev = environment("dev");
    let preview = session
        .preview_import(&dev, &ImportKind::Dotenv, &root.join(".env"), None)
        .expect("the file reads");
    assert!(preview.rows[0].is_secret);
    let chosen = [ChosenRow {
        name: name("API_KEY"),
        is_secret: false,
    }];
    session
        .import(&dev, &preview, &chosen, &Actor::User)
        .expect("the import runs");
    save_now(&session, &dev);
    assert!(yaml(root).contains("not-so-secret"));
}

fn save_until_the_disk_stalls(folder: &Path) {
    let (app, disk) = StallingDisk::start(folder);
    let session = open(&app, &folder.join("work"));
    let dev = environment("dev");
    add(&session, &dev, "stripe_key", VALUE);
    session.flush().expect("the draft is written");
    disk.stall_in(|| answer(&session, &dev, Answer::KeepSecret));
}

#[test]
fn a_kill_at_any_write_of_a_save_loses_nothing() {
    if let Some(folder) = child_folder() {
        save_until_the_disk_stalls(&folder);
        return;
    }
    let dev = environment("dev");
    let mut was_between_the_files = false;
    for write_number in 0.. {
        let folder = TestFolder::new("kill");
        let root = folder.join("work");
        write(&root, "pirap/environments/dev.yaml", EMPTY);
        let test = "a_kill_at_any_write_of_a_save_loses_nothing";
        let was_killed = kill_at_write(write_number, test, folder.path());
        assert_only_in_secret_files(&root, VALUE);
        let secret = files_that_hold(&root.join("pirap/environments"), VALUE);
        was_between_the_files |= !secret.is_empty() && yaml(&root) == EMPTY;

        let session = open(&start(&folder.join("app")), &root);
        if let SaveOutcome::NeedsAnswer(_) = save(&session, &dev) {
            answer(&session, &dev, Answer::KeepSecret);
        }
        let value = session.reveal_secret(&dev, &name("stripe_key"));
        assert_eq!(value.expect("the value is kept").expose(), VALUE);
        if !was_killed {
            assert!(was_between_the_files);
            return;
        }
    }
}
