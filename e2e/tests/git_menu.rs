mod support;
#[path = "../../packages/ui/tests/common/mod.rs"]
mod window;

use std::fs;
use std::os::unix::fs::PermissionsExt as _;
use std::path::{Path, PathBuf};
use std::process::Command as Program;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui_kit::TestAppContext;
use gpui_kit::test::TestEventExt as _;
use pirap_application::testing::{
    FakeUsage, ManualClock, RecordingBrowser, RecordingClipboard, send_ports,
};
use pirap_domain::{BranchKey, Timestamp, WorkspaceRoot};
use pirap_ui::desk::Backend;
use pirap_ui::screens::git::model::GitPlace;
use pirap_ui::shared::{Command, Menu};

use support::{TestFolder, commit_all, git, start, write};
use window::pages::FakePages;
use window::{NOW, Opened, WorkInBackground, open_backend};

const DEV: &str = "pirap/environments/dev.yaml";
const STAGING: &str = "pirap/environments/staging.yaml";
const CODE: &str = "src/main.rs";
const MESSAGE: &str = "feat: move the port";
const ROWS_AT_MOST: usize = 30;

struct Repository {
    app: TestFolder,
    folder: TestFolder,
}

fn environment(port: &str) -> String {
    format!("pirap: 1\nvariables:\n- name: port\n  value: {port}\n")
}

impl Repository {
    fn new() -> Self {
        let made = Self {
            app: TestFolder::new("app"),
            folder: TestFolder::new("git-menu"),
        };
        let root = made.path();
        git(root, &["init", "-q", "-b", "main"]);
        for (key, value) in [
            ("user.name", "Test"),
            ("user.email", "test@example.test"),
            ("commit.gpgsign", "false"),
            ("core.hooksPath", ".git/hooks"),
        ] {
            git(root, &["config", key, value]);
        }
        write(root, CODE, "fn main() {}\n");
        write(root, DEV, &environment("3000"));
        write(root, STAGING, &environment("3000"));
        drop(support::open(&start(made.app.path()), root));
        commit_all(root, "start");
        write(root, CODE, "fn main() { }\n");
        made
    }

    fn path(&self) -> &Path {
        self.folder.path()
    }

    fn open<'a>(&self, cx: &'a mut TestAppContext) -> Opened<'a> {
        cx.executor().allow_parking();
        let backend = Backend {
            app: Arc::new(start(self.app.path())),
            clock: Arc::new(ManualClock::at(Timestamp::from_millis(NOW))),
            clipboard: Arc::new(RecordingClipboard::default()),
            browser: Arc::new(RecordingBrowser::default()),
            usage: Arc::new(FakeUsage::default()),
            sending: send_ports(),
            pages: Rc::new(FakePages::default()),
            draw_svg: Arc::new(pirap_ui::screens::request::draw_svg),
            settings_file: self.app.join("settings.yaml"),
            licences: None,
            version: "0.1.0".into(),
        };
        let mut app = open_backend(backend, cx);
        app.send(Command::OpenWorkspace(self.root()));
        app.click(("menu", Menu::Git as usize));
        app
    }

    fn root(&self) -> WorkspaceRoot {
        WorkspaceRoot::new(self.path()).expect("a test folder is absolute")
    }

    fn place(&self) -> GitPlace {
        let branch = "branch:main".parse::<BranchKey>();
        GitPlace {
            root: self.root(),
            branch: branch.expect("a branch"),
        }
    }

    fn commit_command(&self) -> Command {
        Command::Commit {
            place: self.place(),
            message: MESSAGE.to_owned(),
            is_confirmed: false,
        }
    }

    fn answer(&self, arguments: &[&str]) -> String {
        String::from_utf8(git(self.path(), arguments)).expect("git answers in UTF-8")
    }

    fn subjects(&self) -> Vec<String> {
        let log = self.answer(&["log", "--format=%s"]);
        log.lines().map(str::to_owned).collect()
    }

    fn committed_files(&self) -> Vec<String> {
        let files = self.answer(&["show", "--format=", "--name-only", "HEAD"]);
        files.lines().map(str::to_owned).collect()
    }

    fn status(&self) -> Vec<String> {
        let status = self.answer(&["status", "--short"]);
        status.lines().map(str::to_owned).collect()
    }

    fn put_hook(&self, name: &str, script: &str) {
        let hook = self.folder.join(".git/hooks").join(name);
        write(
            self.path(),
            &format!(".git/hooks/{name}"),
            &format!("#!/bin/sh\n{script}\n"),
        );
        let is_a_program = fs::Permissions::from_mode(0o755);
        fs::set_permissions(hook, is_a_program).expect("the hook is ours");
    }

    fn left_behind(&self) -> Vec<PathBuf> {
        let files = fs::read_dir(self.folder.join(".git")).expect("the folder is readable");
        files
            .filter_map(Result::ok)
            .map(|file| file.path())
            .filter(|path| {
                let name = path.file_name().unwrap_or_default().to_string_lossy();
                name.ends_with(".lock") || name.contains("pirap")
            })
            .collect()
    }

    fn process_of_the_hook(&self) -> Option<String> {
        let id = fs::read_to_string(self.folder.join(".git/hook-runs")).ok()?;
        id.ends_with('\n').then(|| id.trim().to_owned())
    }
}

const LONG_HOOK: &str = "sleep 60 &\necho $! > .git/hook-runs\nwait";

fn is_alive(process: &str) -> bool {
    let asked = Program::new("ps")
        .args(["-o", "stat=", "-p", process])
        .output()
        .expect("ps runs");
    let state = String::from_utf8_lossy(&asked.stdout);
    !state.trim().is_empty() && !state.trim().starts_with('Z')
}

fn ends_soon(process: &str) -> bool {
    let started = Instant::now();
    while is_alive(process) {
        if started.elapsed() > Duration::from_secs(5) {
            return false;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    true
}

fn rows(app: &mut Opened<'_>) -> Vec<String> {
    (0..ROWS_AT_MOST)
        .map_while(|row| {
            app.has(("file-row", row))
                .then(|| app.label(("file-row", row)))
        })
        .collect()
}

fn wait_for_rows(app: &mut Opened<'_>, wanted: &[&str]) {
    app.wait_until(&format!("{wanted:?}"), |app| {
        app.settle();
        rows(app) == wanted
    });
}

fn move_row(app: &mut Opened<'_>, row: usize) {
    let over = app.find(("file-row", row)).bounds().center();
    app.cx
        .update(|window, cx| window.pointer_move(over, None, cx));
    app.settle();
    app.click(("move", row));
}

fn type_the_message(app: &mut Opened<'_>) {
    app.click("commit-message");
    app.write(MESSAGE);
}

fn send_at_once(app: &mut Opened<'_>, command: Command) {
    let shell = app.shell.clone();
    let outbox = shell.read_with(app.cx, |shell, _| shell.outbox.clone());
    app.cx.update(|_, cx| outbox.send(command, cx));
}

fn wait_for_an_end(app: &mut Opened<'_>, id: &'static str) {
    app.wait_until(id, |app| {
        app.settle();
        app.has(id)
    });
}

const DEV_CHANGED: &str = "dev.yaml, pirap/environments, Modified";
const STAGING_CHANGED: &str = "staging.yaml, pirap/environments, Modified";
const ONLY_STAGED: [&str; 3] = ["Staged Changes, 1 file", DEV_CHANGED, "Changes, 0 files"];

#[gpui_kit::test]
fn an_edit_is_seen_staged_and_committed_alone(cx: &mut TestAppContext) {
    let repository = Repository::new();
    let mut app = repository.open(cx);
    app.wait_until("the first read", |app| {
        app.settle();
        app.says("Nothing to commit")
    });

    write(repository.path(), DEV, &environment("8080"));
    wait_for_rows(&mut app, &["Changes, 1 file", DEV_CHANGED]);
    app.click(("file-row", 1_usize));
    app.wait_until("the lines", |app| {
        app.settle();
        app.says("  value: 3000") && app.says("  value: 8080")
    });
    app.press("shift-enter");
    wait_for_rows(&mut app, &ONLY_STAGED);
    type_the_message(&mut app);
    app.press("cmd-enter");
    wait_for_an_end(&mut app, "toast");
    let commit = repository.answer(&["log", "-1", "--format=%h", "--abbrev=7"]);
    let told = format!("Committed 1 file as {}", commit.trim());
    assert_eq!(app.label("toast"), told);
    assert_eq!(repository.subjects(), [MESSAGE, "start"]);
    assert_eq!(repository.committed_files(), [DEV]);
    assert_eq!(repository.status(), [format!(" M {CODE}")]);

    git(repository.path(), &["switch", "-q", "-c", "other"]);
    app.wait_until("the other branch", |app| {
        app.settle();
        app.label("branch").contains("other")
    });
}

#[gpui_kit::test]
fn files_go_in_and_out_of_the_index_one_by_one_and_by_folder(cx: &mut TestAppContext) {
    let repository = Repository::new();
    write(repository.path(), DEV, &environment("8080"));
    write(repository.path(), STAGING, &environment("8080"));
    let mut app = repository.open(cx);
    wait_for_rows(
        &mut app,
        &["Changes, 2 files", DEV_CHANGED, STAGING_CHANGED],
    );
    app.click("files-layout");
    assert_eq!(rows(&mut app).len(), 4);
    assert!(rows(&mut app)[1].starts_with("pirap/environments"));

    move_row(&mut app, 1);
    app.wait_until("both are staged", |app| {
        app.settle();
        rows(app)[0] == "Staged Changes, 2 files"
    });
    let staged = [
        format!("M  {DEV}"),
        format!("M  {STAGING}"),
        format!(" M {CODE}"),
    ];
    assert_eq!(repository.status(), staged);

    app.click("files-layout");
    move_row(&mut app, 1);
    let split = [
        "Staged Changes, 1 file",
        STAGING_CHANGED,
        "Changes, 1 file",
        DEV_CHANGED,
    ];
    wait_for_rows(&mut app, &split);
    let status = repository.status();
    assert!(status.contains(&format!(" M {DEV}")), "{status:?}");
}

#[gpui_kit::test]
fn a_hook_that_refuses_costs_nothing_but_a_second_press(cx: &mut TestAppContext) {
    let repository = Repository::new();
    write(repository.path(), DEV, &environment("8080"));
    git(repository.path(), &["add", DEV]);
    repository.put_hook("pre-commit", "echo 'port 8080 is taken' >&2\nexit 1");
    let mut app = repository.open(cx);
    wait_for_rows(&mut app, &ONLY_STAGED);
    type_the_message(&mut app);
    app.press("cmd-enter");
    wait_for_an_end(&mut app, "hook");
    let title = "git refused this commit because the hook pre-commit did not pass";
    assert_eq!(app.label("hook"), title);
    assert!(app.says("port 8080 is taken"));
    assert_eq!(repository.subjects(), ["start"]);
    assert_eq!(rows(&mut app), ONLY_STAGED);

    repository.put_hook("pre-commit", "exit 0");
    app.click("commit-changes");
    wait_for_an_end(&mut app, "toast");
    assert!(!app.has("hook"));
    assert_eq!(repository.subjects(), [MESSAGE, "start"]);
}

#[gpui_kit::test]
fn a_value_that_looks_secret_waits_for_an_answer(cx: &mut TestAppContext) {
    let repository = Repository::new();
    let mut text = environment("3000");
    text.push_str("- name: api_token\n  value: zk91-made-up-for-a-test\n");
    write(repository.path(), DEV, &text);
    git(repository.path(), &["add", DEV]);
    let mut app = repository.open(cx);
    wait_for_rows(&mut app, &ONLY_STAGED);
    type_the_message(&mut app);
    app.press("cmd-enter");
    wait_for_an_end(&mut app, "looks-secret");
    let title = "api_token in dev.yaml looks like a secret";
    assert_eq!(app.label("looks-secret"), title);
    assert_eq!(repository.subjects(), ["start"]);

    app.click("open-environment");
    assert_eq!(app.menu(), Menu::Environment);
    app.wait_until("dev is open", |app| {
        app.settle();
        app.says("api_token")
    });
    assert_eq!(repository.subjects(), ["start"]);

    app.click(("menu", Menu::Git as usize));
    app.click("commit-anyway");
    wait_for_an_end(&mut app, "toast");
    assert_eq!(repository.subjects(), [MESSAGE, "start"]);
}

fn start_a_commit_with_a_long_hook(repository: &Repository, app: &mut Opened<'_>) -> String {
    send_at_once(app, repository.commit_command());
    app.wait_until("the hook runs", |_| {
        repository.process_of_the_hook().is_some()
    });
    let process = repository.process_of_the_hook().expect("the hook runs");
    assert!(is_alive(&process));
    process
}

#[gpui_kit::test]
fn a_quit_ends_the_hook_and_leaves_no_half_commit(cx: &mut TestAppContext) {
    let repository = Repository::new();
    write(repository.path(), DEV, &environment("8080"));
    git(repository.path(), &["add", DEV]);
    repository.put_hook("pre-commit", LONG_HOOK);
    let before = repository.status();
    let mut app = repository.open(cx);
    wait_for_rows(&mut app, &ONLY_STAGED);
    let work = WorkInBackground::start(app.cx);
    let process = start_a_commit_with_a_long_hook(&repository, &mut app);
    app.desk.clone().update(app.cx, |desk, cx| desk.finish(cx));
    assert!(ends_soon(&process));
    assert_eq!(repository.left_behind(), Vec::<PathBuf>::new());
    assert_eq!(repository.subjects(), ["start"]);
    assert_eq!(repository.status(), before);
    drop(work);
}

#[gpui_kit::test]
fn a_stop_that_comes_after_the_commit_tells_that_it_was_made(cx: &mut TestAppContext) {
    let repository = Repository::new();
    write(repository.path(), DEV, &environment("8080"));
    git(repository.path(), &["add", DEV]);
    repository.put_hook("post-commit", LONG_HOOK);
    let mut app = repository.open(cx);
    wait_for_rows(&mut app, &ONLY_STAGED);
    let work = WorkInBackground::start(app.cx);
    let process = start_a_commit_with_a_long_hook(&repository, &mut app);
    send_at_once(&mut app, Command::LeaveApp);
    wait_for_an_end(&mut app, "leave-anyway");
    send_at_once(&mut app, Command::LeaveAnyway);
    wait_for_an_end(&mut app, "toast");
    drop(work);
    assert!(app.label("toast").starts_with("Committed 1 file as "));
    assert!(ends_soon(&process));
    assert_eq!(repository.left_behind(), Vec::<PathBuf>::new());
    assert_eq!(repository.subjects(), [MESSAGE, "start"]);
    assert_eq!(repository.status(), [format!(" M {CODE}")]);
}

#[gpui_kit::test]
fn a_commit_goes_on_in_its_own_workspace_when_another_opens(cx: &mut TestAppContext) {
    let (repository, other) = (Repository::new(), Repository::new());
    for one in [&repository, &other] {
        write(one.path(), DEV, &environment("8080"));
        git(one.path(), &["add", DEV]);
    }
    repository.put_hook(
        "pre-commit",
        "touch .git/hook-runs\nwhile [ ! -e .git/go ]; do sleep 0.02; done",
    );
    let mut app = repository.open(cx);
    wait_for_rows(&mut app, &ONLY_STAGED);
    let work = WorkInBackground::start(app.cx);
    send_at_once(&mut app, repository.commit_command());
    let runs = repository.folder.join(".git/hook-runs");
    app.wait_until("the hook runs", |_| runs.exists());
    app.send(Command::OpenWorkspace(other.root()));
    let name = other.root().folder_name();
    app.wait_until("the other opens", |app| {
        app.settle();
        app.label("workspace").contains(&name)
    });
    write(repository.path(), ".git/go", "");
    wait_for_an_end(&mut app, "toast");
    drop(work);
    let told = format!("{}: Committed 1 file as ", repository.root().folder_name());
    assert!(
        app.label("toast").starts_with(&told),
        "{}",
        app.label("toast")
    );
    assert_eq!(repository.subjects(), [MESSAGE, "start"]);
    assert_eq!(other.subjects(), ["start"]);
}

#[gpui_kit::test]
fn a_secret_that_a_hook_adds_is_told_and_keeps_the_app_open(cx: &mut TestAppContext) {
    let repository = Repository::new();
    write(repository.path(), DEV, &environment("8080"));
    git(repository.path(), &["add", DEV]);
    repository.put_hook(
        "pre-commit",
        &format!(
            "printf -- '- name: api_token\\n  value: zk91-made-up-for-a-test\\n' >> {DEV}\n\
             echo a > pirap/environments/dev.secret\n\
             git add -f {DEV} pirap/environments/dev.secret"
        ),
    );
    let mut app = repository.open(cx);
    wait_for_rows(&mut app, &ONLY_STAGED);
    send_at_once(&mut app, repository.commit_command());
    send_at_once(&mut app, Command::LeaveApp);
    wait_for_an_end(&mut app, "toast");
    assert_eq!(repository.subjects(), [MESSAGE, "start"]);
    let secret = "A hook changed this commit, and it now has a value that looks like a secret";
    assert_eq!(app.label(("git-problem", 0_usize)), secret);
    assert!(app.says(&format!("{DEV}: api_token")), "{:?}", app.texts());
    let private = "A hook put a private file in this commit";
    assert_eq!(app.label(("git-problem", 1_usize)), private);
    assert!(app.says("pirap/environments/dev.secret"));
}

#[gpui_kit::test]
fn the_button_starts_git_and_the_first_file_can_be_committed(cx: &mut TestAppContext) {
    let made = Repository {
        app: TestFolder::new("app"),
        folder: TestFolder::new("git-init"),
    };
    let root = made.path();
    write(root, DEV, &environment("3000"));
    write(root, SECRET, "token: made-up-value\n");
    let mut app = made.open(cx);
    app.wait_until("the button is there", |app| {
        app.settle();
        app.has("git-init")
    });
    assert!(!root.join(".git").exists());
    app.click("git-init");
    app.wait_until("the files are there", |app| {
        app.settle();
        app.has("commit-changes")
    });
    assert!(made.answer(&["for-each-ref"]).is_empty());
    assert!(made.answer(&["diff", "--cached", "--name-only"]).is_empty());
    let ignored = made.answer(&["check-ignore", SECRET]);
    assert_eq!(ignored.trim(), SECRET);
    let branch = made.answer(&["symbolic-ref", "--short", "HEAD"]);
    assert_eq!(app.label("branch"), format!("Branch: {}", branch.trim()));
}

const SECRET: &str = "pirap/environments/dev.secret";

#[gpui_kit::test]
fn the_button_switches_the_branch_and_overwrites_nothing(cx: &mut TestAppContext) {
    let made = Repository::new();
    let root = made.path();
    git(root, &["restore", "."]);
    git(root, &["switch", "-q", "-c", "work"]);
    write(root, STAGING, &environment("4000"));
    write(root, SECRET, "theirs\n");
    git(root, &["add", "-f", STAGING, SECRET]);
    git(root, &["commit", "-q", "-m", "test: work"]);
    git(root, &["switch", "-q", "main"]);
    let mine = "token: made-up-value\n";
    write(root, SECRET, mine);
    let mut app = made.open(cx);
    let switch = |app: &mut Opened<'_>| {
        app.click("branch");
        app.wait_until("the branches are there", |app| {
            app.settle();
            app.has(("branch", 1_usize))
        });
        app.click(("branch", 1_usize));
        app.click("switch-branch");
    };
    switch(&mut app);
    app.wait_until("git refuses", |app| {
        app.settle();
        app.has("switch-problem")
    });
    assert_eq!(
        app.label("switch-problem"),
        "git did not switch, because files that git does not keep are in the way"
    );
    assert!(app.says(&format!("\t{SECRET}").replace('\t', "    ")));
    let on_disk = || fs::read_to_string(root.join(SECRET)).expect("the secrets are there");
    assert_eq!(on_disk(), mine);
    assert_eq!(made.answer(&["branch", "--show-current"]).trim(), "main");

    fs::remove_file(root.join(SECRET)).expect("the test may delete it");
    app.click("close-branches");
    switch(&mut app);
    app.wait_until("the screen follows", |app| {
        app.settle();
        app.label("branch") == "Branch: work"
    });
    assert_eq!(made.answer(&["branch", "--show-current"]).trim(), "work");
}
