mod support;

use std::fs;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use pirap_application::RowValue;
use pirap_application::session::{Notice, WorkspaceSession};
use pirap_domain::{BranchKey, TabMenu, WorkspaceRoot};

use support::{
    TestFolder, add, commit_all, environment, files_below, files_that_hold, git, holds, name, set,
    start, wait_until, write,
};

const DEV: &str =
    "pirap: 1\nvariables:\n- name: note\n  value: file\n- name: pin\n  secret: true\n";
const SECRET: &str = "blue-horse-7";
const LIMIT: Duration = Duration::from_secs(20);

struct Window {
    session: Arc<WorkspaceSession>,
    notices: Arc<Mutex<Vec<Notice>>>,
}

impl Window {
    fn open(app_folder: &TestFolder, folder: &Path) -> Self {
        let root = WorkspaceRoot::new(folder).expect("a test folder is absolute");
        let notices: Arc<Mutex<Vec<Notice>>> = Arc::default();
        let told = notices.clone();
        let sink = Arc::new(move |notice| told.lock().expect("no test panics here").push(notice));
        let session = start(app_folder.path()).open(&root, sink);
        let session = session.expect("the workspace opens");
        Self { session, notices }
    }

    fn types_everything(&self) {
        let dev = environment("dev");
        self.session.open_tab(TabMenu::Environment, &dev);
        set(&self.session, &dev, "note", "typed long text");
        set(&self.session, &dev, "pin", SECRET);
        self.session.flush().expect("the draft is written");
    }

    fn waits_for(&self, branch: &str) {
        let followed = Notice::BranchFollowed(key(branch));
        wait_until("the branch", LIMIT, || {
            let notices = self.notices.lock().expect("no test panics here");
            notices.contains(&followed)
        });
    }

    fn note(&self) -> String {
        let view = self.session.document(&environment("dev"));
        match &view.expect("it is there").rows[0].value {
            RowValue::Plain(text) => text.clone(),
            other => format!("{other:?}"),
        }
    }

    fn assert_shows_everything(&self, root: &Path, branch: &str) {
        let dev = environment("dev");
        assert_eq!(self.session.overview().head.branch, key(branch));
        assert!(self.note().contains("typed long text"), "{}", self.note());
        let secret = self.session.reveal_secret(&dev, &name("pin"));
        assert_eq!(secret.expect("it has a value").expose(), SECRET);
        let overview = self.session.overview();
        assert_eq!(overview.tabs[&TabMenu::Environment].tabs, [dev]);
        let drafts: Vec<_> = overview.drafts_by_branch.into_iter().collect();
        assert_eq!(drafts, [(key(branch), 1)]);
        assert_eq!(folders_of_drafts(root), [key(branch).directory_name()]);
        for file in files_that_hold(root, SECRET) {
            assert!(file.extension().is_some_and(|ending| ending == "secret"));
        }
        let notices = self.notices.lock().expect("no test panics here");
        let is_a_switch = |notice: &Notice| matches!(notice, Notice::BranchSwitched { .. });
        assert!(!notices.iter().any(is_a_switch), "{notices:?}");
    }

    fn kept_files(&self) -> Vec<String> {
        let notices = self.notices.lock().expect("no test panics here");
        let kept = notices.iter().filter_map(|notice| match notice {
            Notice::DraftFromBeforeGitKept { file, .. } => Some(file.clone()),
            _ => None,
        });
        kept.collect()
    }
}

fn key(branch: &str) -> BranchKey {
    format!("branch:{branch}").parse().expect("a branch")
}

fn folders_of_drafts(root: &Path) -> Vec<String> {
    let entries = fs::read_dir(root.join("pirap/drafts")).expect("there are drafts");
    let mut names: Vec<String> = entries
        .map(|entry| entry.expect("it can be read").file_name())
        .map(|name| name.to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

fn init(root: &Path) {
    git(root, &["init", "-q", "-b", "main"]);
}

#[test]
fn the_drafts_follow_when_git_is_started_while_pirap_is_open() {
    let (app, folder) = (TestFolder::new("app"), TestFolder::new("found-open"));
    let root = folder.path();
    write(root, "pirap/environments/dev.yaml", DEV);
    let window = Window::open(&app, root);
    window.types_everything();
    init(root);
    window.waits_for("main");
    window.assert_shows_everything(root, "main");
    window.session.close().expect("everything is written");
    drop(window);
    Window::open(&app, root).assert_shows_everything(root, "main");
}

#[test]
fn the_drafts_follow_when_git_is_started_while_pirap_is_closed() {
    let (app, folder) = (TestFolder::new("app"), TestFolder::new("found-closed"));
    let root = folder.path();
    write(root, "pirap/environments/dev.yaml", DEV);
    let window = Window::open(&app, root);
    window.types_everything();
    window.session.close().expect("everything is written");
    drop(window);
    init(root);
    Window::open(&app, root).assert_shows_everything(root, "main");
}

#[test]
fn the_drafts_follow_to_a_repository_that_comes_with_commits() {
    let (app, folder) = (TestFolder::new("app"), TestFolder::new("found-clone"));
    let (root, origin) = (folder.join("shop"), folder.join("origin"));
    fs::create_dir(&origin).expect("the folder is new");
    init(&origin);
    write(&origin, "pirap/environments/dev.yaml", DEV);
    write(&origin, "pirap/environments/staging.yaml", DEV);
    commit_all(&origin, "first");
    git(&origin, &["branch", "-q", "-m", "trunk"]);
    write(&root, "pirap/environments/dev.yaml", DEV);
    let window = Window::open(&app, &root);
    window.types_everything();
    fs::rename(origin.join(".git"), root.join(".git")).expect("the same disk");
    window.waits_for("trunk");
    window.assert_shows_everything(&root, "trunk");
}

#[test]
fn a_draft_of_the_branch_stays_and_the_other_one_is_kept_beside_it() {
    for is_open in [true, false] {
        let (app, folder) = (TestFolder::new("app"), TestFolder::new("found-both"));
        let root = folder.path();
        write(root, "pirap/environments/dev.yaml", DEV);
        write(root, "pirap/environments/staging.yaml", DEV);
        init(root);
        let window = Window::open(&app, root);
        set(
            &window.session,
            &environment("dev"),
            "note",
            "typed on main",
        );
        window.session.flush().expect("the draft is written");
        let away = folder.join("away.git");
        let of_main = files_below(&root.join("pirap/drafts/main"));
        fs::rename(root.join(".git"), &away).expect("the same disk");
        wait_until("no git", LIMIT, || {
            window.session.overview().head.branch == BranchKey::NoGit
        });
        assert_eq!(files_below(&root.join("pirap/drafts/main")), of_main);
        assert!(window.note().contains("file"));

        window.types_everything();
        add(&window.session, &environment("staging"), "extra", "one");
        window.session.flush().expect("the draft is written");
        let window = if is_open {
            fs::rename(&away, root.join(".git")).expect("the same disk");
            window.waits_for("main");
            window
        } else {
            window.session.close().expect("everything is written");
            drop(window);
            fs::rename(&away, root.join(".git")).expect("the same disk");
            Window::open(&app, root)
        };
        assert!(window.note().contains("typed on main"), "{}", window.note());
        let staging = window.session.document(&environment("staging"));
        assert!(staging.expect("it is there").summary.draft.is_some());
        let kept = window.kept_files();
        assert_eq!(kept, ["pirap/drafts/main/environments/dev.yaml.kept-1"]);
        let copy = fs::read(root.join(&kept[0])).expect("the copy is there");
        assert!(holds(&copy, "typed long text") && !holds(&copy, SECRET));
        let secrets = format!("{}.secret", kept[0]);
        let secrets = fs::read(root.join(secrets)).expect("the copy is there");
        assert!(holds(&secrets, SECRET));
        assert_eq!(folders_of_drafts(root), ["main"]);
    }
}
