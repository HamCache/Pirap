mod support;

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use std::sync::{Arc, Mutex};

use pirap_application::ports::StoreError;
use pirap_application::session::{Notice, SaveOutcome, SessionError, WorkspaceSession};
use pirap_application::{RowValue, VariableEdit};
use pirap_domain::{Actor, WorkspaceRoot};

use support::{
    TestFolder, commit_all, environment, files_below, files_that_hold, git, name, open, save,
    save_now, set, start, write,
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

const TWO: &str = "pirap: 1\nvariables:\n- name: a\n  value: one\n- name: b\n  value: two\n- name: pin\n  secret: true\n";

struct Window {
    session: Arc<WorkspaceSession>,
    notices: Arc<Mutex<Vec<Notice>>>,
}

impl Window {
    fn open(app_folder: &TestFolder, folder: &TestFolder) -> Self {
        let root = WorkspaceRoot::new(folder.path()).expect("a test folder is absolute");
        let notices: Arc<Mutex<Vec<Notice>>> = Arc::default();
        let told = notices.clone();
        let sink = Arc::new(move |notice| told.lock().expect("no test panics here").push(notice));
        let session = start(app_folder.path()).open(&root, sink);
        let session = session.expect("the workspace opens");
        Self { session, notices }
    }

    fn types(&self, variable: &str, value: &str) {
        set(&self.session, &environment("dev"), variable, value);
        self.session.flush().expect("the draft is written");
    }

    fn kept_files(&self) -> Vec<String> {
        let notices = self.notices.lock().expect("no test panics here");
        let kept = notices.iter().filter_map(|notice| match notice {
            Notice::DraftOfAnotherWindowKept { document, file } => {
                assert_eq!(*document, environment("dev"));
                Some(file.clone())
            }
            _ => None,
        });
        kept.collect()
    }
}

fn two_windows(app_folder: &TestFolder, folder: &TestFolder) -> (Window, Window) {
    write(folder.path(), "pirap/environments/dev.yaml", TWO);
    let window = || Window::open(app_folder, folder);
    (window(), window())
}

#[test]
fn a_draft_of_another_window_is_kept_and_named_once() {
    let (app_folder, folder) = (TestFolder::new("app"), TestFolder::new("two-windows"));
    let (one, two) = two_windows(&app_folder, &folder);
    let drafts = folder.join("pirap/drafts");
    one.types("pin", "blue-horse-7");
    one.types("a", "first in one");
    two.types("b", "first in two");
    assert_eq!(files_that_hold(&drafts, "first in one").len(), 1);
    for round in 0..3 {
        one.types("a", &format!("{round} in one"));
        two.types("b", &format!("{round} in two"));
    }
    let kept = two.kept_files();
    let [kept] = &kept[..] else {
        panic!("one name is told once: {kept:?}");
    };
    let text = fs::read_to_string(folder.join(kept)).expect("the notice names a file");
    assert!(text.contains("2 in one"), "{text}");
    let secret = fs::read_to_string(folder.join(&format!("{kept}.secret")));
    assert!(
        secret
            .expect("it is beside the copy")
            .contains("blue-horse-7")
    );
    assert_eq!(files_that_hold(&drafts, "in one").len(), 1);
    one.session.close().expect("everything is written");
    two.session.close().expect("everything is written");
    let again = Window::open(&app_folder, &folder);
    let row = &again
        .session
        .document(&environment("dev"))
        .expect("it is open")
        .rows[1];
    assert_eq!(row.value, RowValue::Plain("2 in two".to_owned()));
}

#[test]
fn a_save_or_a_discard_leaves_the_draft_of_another_window() {
    for saves in [true, false] {
        let (app_folder, folder) = (TestFolder::new("app"), TestFolder::new("two-windows"));
        let staging = "pirap: 1\nvariables:\n- name: note\n  value: x\n";
        write(folder.path(), "pirap/environments/staging.yaml", staging);
        let (one, two) = two_windows(&app_folder, &folder);
        one.types("a", "typed in one");
        two.types("b", "typed in two");
        two.types("pin", "blue-horse-7");
        let dev = environment("dev");
        if saves {
            save_now(&one.session, &dev);
        } else {
            one.session
                .discard_draft(&dev, &Actor::User)
                .expect("it goes");
        }
        set(
            &one.session,
            &environment("staging"),
            "note",
            "blue-horse-7",
        );
        let copy = save(&one.session, &environment("staging"));
        assert!(matches!(copy, SaveOutcome::NeedsAnswer(_)), "{copy:?}");
        drop((one, two));
        let again = Window::open(&app_folder, &folder);
        let row = &again.session.document(&dev).expect("it is open").rows[1];
        assert_eq!(row.value, RowValue::Plain("typed in two".to_owned()));
    }
}

#[test]
fn a_kept_draft_stays_when_its_window_goes_on_from_another_draft() {
    let (app_folder, folder) = (TestFolder::new("app"), TestFolder::new("goes-on"));
    let root = folder.path();
    git(root, &["init", "-q", "-b", "main"]);
    let (one, two) = two_windows(&app_folder, &folder);
    commit_all(root, "main");
    git(root, &["branch", "feature"]);
    one.types("a", "typed in one");
    two.types("b", "typed in two");
    let drafts = folder.join("pirap/drafts");
    let kept = files_that_hold(&drafts, "typed in one");
    for branch in ["feature", "main"] {
        git(root, &["switch", "-q", branch]);
        one.session.refresh();
        two.session.refresh();
    }
    for round in 0..3 {
        one.types("b", &format!("{round} later in one"));
        two.types("b", &format!("{round} later in two"));
    }
    assert_eq!(files_that_hold(&drafts, "typed in one"), kept);
    assert_eq!(files_that_hold(&drafts, "later in one").len(), 1);
    assert_eq!(two.kept_files().len(), 2);
}

#[test]
fn a_draft_that_waits_for_the_disk_does_not_replace_one_it_never_showed() {
    let (app_folder, folder) = (TestFolder::new("app"), TestFolder::new("waits"));
    let root = folder.path();
    git(root, &["init", "-q", "-b", "main"]);
    write(root, "pirap/environments/dev.yaml", TWO);
    let window = Window::open(&app_folder, &folder);
    commit_all(root, "main");
    git(root, &["branch", "feature"]);
    let dev = environment("dev");
    window.types("a", "first in one");
    let file = draft_file(root);
    let directory = file.parent().expect("a file is in a folder");
    let allow = |mode| {
        let mode = fs::Permissions::from_mode(mode);
        fs::set_permissions(directory, mode).expect("it is our folder");
    };
    allow(0o500);
    set(&window.session, &dev, "a", "second in one");
    assert!(window.session.flush().is_err());
    git(root, &["switch", "-q", "feature"]);
    window.session.refresh();
    let text = fs::read_to_string(&file).expect("the draft is there");
    let theirs = text.replace("first in one", "typed in two");
    fs::write(&file, theirs).expect("the file is ours");
    git(root, &["switch", "-q", "main"]);
    window.session.refresh();
    allow(0o700);
    window.session.flush().expect("the disk works again");
    let drafts = folder.join("pirap/drafts");
    assert_eq!(files_that_hold(&drafts, "second in one"), [file]);
    assert_eq!(files_that_hold(&drafts, "typed in two").len(), 1);
}
