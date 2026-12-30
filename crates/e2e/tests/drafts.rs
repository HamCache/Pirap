mod support;

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use pirap_application::VariableEdit;
use pirap_application::ports::StoreError;
use pirap_application::session::{SaveOutcome, SessionError};

use support::{
    TestFolder, commit_all, environment, files_below, git, name, open, save, set, start, write,
};

const DEV: &str = "pirap: 1\nvariables:\n- name: a\n  value: one\n";

fn draft_file(root: &Path) -> PathBuf {
    let mut files = files_below(&root.join("pirap/drafts"));
    files.retain(|file| file.extension().is_some_and(|ending| ending == "yaml"));
    assert_eq!(files.len(), 1, "{files:?}");
    files.remove(0)
}

fn with_a_draft(root: &Path, app_folder: &Path) -> PathBuf {
    write(root, "pirap/environments/dev.yaml", DEV);
    let session = open(&start(app_folder), root);
    let dev = environment("dev");
    set(&session, &dev, "a", "typed");
    let describe = VariableEdit::SetDescription {
        name: name("a"),
        description: "ask Bob, key sk_test_abcdefghij0123456789".to_owned(),
    };
    session.edit_variable(&dev, describe).expect("a is there");
    session.close().expect("the draft is written");
    draft_file(root)
}

#[test]
fn a_draft_of_a_newer_pirap_is_never_changed() {
    let app_folder = TestFolder::new("app");
    let folder = TestFolder::new("newer-draft");
    let root = folder.path();
    let file = with_a_draft(root, app_folder.path());
    let secrets = file.with_extension("secret");
    let newer = fs::read_to_string(&file)
        .expect("the draft is there")
        .replace("pirap: 1", "pirap: 2");
    fs::write(&file, &newer).expect("the draft is writable");
    let secrets_before = fs::read(&secrets).expect("the secrets are there");
    let assert_untouched = || {
        let now = fs::read_to_string(&file).expect("the draft is still there");
        assert_eq!(now, newer);
        assert_eq!(fs::read(&secrets).ok(), Some(secrets_before.clone()));
    };

    let session = open(&start(app_folder.path()), root);
    let dev = environment("dev");
    set(&session, &dev, "a", "x");
    let refused = session.flush();
    let Err(SessionError::Store(StoreError::NewerFormat { file: named, .. })) = refused else {
        panic!("the write is refused: {refused:?}");
    };
    assert!(file.ends_with(&named), "{named}");
    assert_untouched();
    let saved = save(&session, &dev);
    assert!(matches!(saved, SaveOutcome::Saved { .. }), "{saved:?}");
    assert_untouched();
    session.flush().expect("nothing waits after the save");
}

#[test]
fn a_draft_that_cannot_be_read_is_kept_beside_the_new_one() {
    let dev = environment("dev");
    for is_saved in [false, true] {
        let app_folder = TestFolder::new("app");
        let folder = TestFolder::new("broken-draft");
        let root = folder.path();
        let file = with_a_draft(root, app_folder.path());
        let secret = fs::read(file.with_extension("secret")).expect("the secrets are there");
        let broken = "pirap: 1\ndraft: [typed by hand";
        fs::write(&file, broken).expect("the draft is writable");

        let session = open(&start(app_folder.path()), root);
        set(&session, &dev, "a", "x");
        if is_saved {
            let _ = save(&session, &dev);
        }
        session.close().expect("the new draft is written");
        let folder = file.parent().expect("a draft is in a folder");
        let kept: Vec<Vec<u8>> = files_below(folder)
            .iter()
            .map(|file| fs::read(file).expect("a kept file is readable"))
            .collect();
        assert!(kept.contains(&broken.as_bytes().to_vec()));
        assert!(kept.contains(&secret));
        for file in files_below(folder) {
            let mode = fs::metadata(&file).expect("it is there").permissions();
            assert_eq!(mode.mode() & 0o777, 0o600, "{}", file.display());
        }
        drop(session);
        let session = open(&start(app_folder.path()), root);
        let drafts = session.overview().drafts_by_branch;
        assert_eq!(drafts.values().sum::<usize>(), usize::from(!is_saved));
    }
}

#[test]
fn a_description_with_a_secret_survives_a_branch_switch() {
    let app_folder = TestFolder::new("app");
    let folder = TestFolder::new("description");
    let root = folder.path();
    git(root, &["init", "-q", "-b", "main"]);
    write(root, "pirap/environments/dev.yaml", DEV);
    let app = start(app_folder.path());
    drop(open(&app, root));
    commit_all(root, "main");
    git(root, &["branch", "feature"]);
    drop(with_a_draft(root, app_folder.path()));
    let session = open(&app, root);
    for branch in ["feature", "main"] {
        git(root, &["switch", "-q", branch]);
        session.refresh();
    }
    let rows = session.document(&environment("dev")).expect("open").rows;
    assert_eq!(
        rows[0].description,
        "ask Bob, key sk_test_abcdefghij0123456789"
    );
}

#[test]
fn a_workspace_opens_when_the_app_folder_cannot_be_written() {
    let app_folder = TestFolder::new("app");
    let folder = TestFolder::new("read-only-app");
    write(folder.path(), "pirap/environments/dev.yaml", DEV);
    let app = start(app_folder.path());
    let set_mode = |mode| fs::set_permissions(app_folder.path(), fs::Permissions::from_mode(mode));
    set_mode(0o500).expect("the folder is ours");
    let session = open(&app, folder.path());
    set_mode(0o700).expect("the folder is ours");
    assert!(session.document(&environment("dev")).is_some());
}
