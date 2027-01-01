mod support;
#[path = "../../packages/ui/tests/common/mod.rs"]
mod window;

use std::fs;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{App, TestAppContext, Window};
use pirap_application::RowValue;
use pirap_application::ports::{ChangesError, StopSwitch};
use pirap_application::save_guard::Answers;
use pirap_application::session::{SaveOutcome, SessionError, WorkspaceSession};
use pirap_application::testing::{
    FakeUsage, ManualClock, RecordingBrowser, RecordingClipboard, send_ports,
};
use pirap_domain::{Actor, BranchName, Timestamp, WorkspaceRoot};
use pirap_ui::desk::Backend;
use pirap_ui::shared::{Command, Menu};

use support::{TestFolder, commit_all, environment, git, open, set, start, wait_until, write};
use window::pages::FakePages;
use window::{NOW, Opened, WorkInBackground, open_backend};

const DEV: &str = "pirap/environments/dev.yaml";
const LONG: Duration = Duration::from_secs(60);
const SLOW: Duration = Duration::from_secs(4);
const FILES: usize = 5_000;

struct Repository {
    app: TestFolder,
    folder: TestFolder,
    workspaces: Vec<PathBuf>,
}

fn dev_with(port: &str) -> String {
    format!("pirap: 1\nvariables:\n- name: port\n  value: \"{port}\"\n")
}

fn switch(session: &WorkspaceSession, branch: &str) -> Result<(), ChangesError> {
    let branch = BranchName::parse(branch).expect("a branch name");
    session.switch_to(&branch, &StopSwitch::default())
}

fn save(session: &WorkspaceSession) -> Result<SaveOutcome, SessionError> {
    session.save(&environment("dev"), &Answers::default(), &Actor::User)
}

fn port(session: &WorkspaceSession) -> String {
    let shown = session.document(&environment("dev"));
    let row = shown.expect("dev is there").rows.remove(0);
    let RowValue::Plain(port) = row.value else {
        panic!("the port is not a secret");
    };
    port
}

fn root(folder: &Path) -> WorkspaceRoot {
    WorkspaceRoot::new(folder).expect("a test folder is absolute")
}

impl Repository {
    fn new(below: &[&str]) -> Self {
        let folder = TestFolder::new("switch-waits");
        let app = TestFolder::new("app");
        let repo = folder.path().to_owned();
        git(&repo, &["init", "-q", "-b", "main"]);
        git(&repo, &["config", "core.hooksPath", ".git/hooks"]);
        let workspaces: Vec<PathBuf> = below.iter().map(|below| repo.join(below)).collect();
        for root in &workspaces {
            write(root, DEV, &dev_with("3000"));
            drop(open(&start(app.path()), root));
        }
        commit_all(&repo, "start");
        git(&repo, &["switch", "-q", "-c", "work"]);
        for root in &workspaces {
            write(root, DEV, &dev_with("4000"));
        }
        Self {
            app,
            folder,
            workspaces,
        }
    }

    fn with_a_slow_switch(below: &[&str]) -> Self {
        let made = Self::new(below);
        write(made.path(), ".gitattributes", "*.bin filter=slow\n");
        write(made.path(), "a-big.bin", "large\n");
        made.end();
        let slowly = format!(
            "touch '{}'; sleep {}; cat",
            made.started().display(),
            SLOW.as_secs()
        );
        git(made.path(), &["config", "filter.slow.smudge", &slowly]);
        git(made.path(), &["config", "filter.slow.clean", "cat"]);
        made
    }

    fn end(&self) {
        commit_all(self.path(), "work");
        git(self.path(), &["switch", "-q", "main"]);
    }

    fn path(&self) -> &Path {
        self.folder.path()
    }

    fn started(&self) -> PathBuf {
        self.app.join("started")
    }

    fn on_disk(&self, workspace: usize) -> String {
        fs::read_to_string(self.workspaces[workspace].join(DEV)).expect("dev is there")
    }

    fn is_on(&self, branch: &str) -> bool {
        let head = git(self.path(), &["symbolic-ref", "--short", "HEAD"]);
        head.trim_ascii() == branch.as_bytes()
    }

    fn is_done(&self) -> bool {
        self.is_on("work") && !self.path().join(".git/index.lock").exists()
    }

    fn is_clean(&self) -> bool {
        git(self.path(), &["status", "--porcelain"]).is_empty()
    }

    fn window<'a>(&self, cx: &'a mut TestAppContext) -> Opened<'a> {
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
        app.send(Command::OpenWorkspace(root(&self.workspaces[0])));
        app.click(("menu", Menu::Environment as usize));
        app
    }

    fn start_a_switch(&self, app: &mut Opened<'_>) {
        let outbox = app.shell.read_with(app.cx, |shell, _| shell.outbox.clone());
        let command = Command::SwitchBranch {
            root: root(&self.workspaces[0]),
            branch: BranchName::parse("work").expect("a branch name"),
        };
        app.cx.update(|_, cx| outbox.send(command, cx));
        app.wait_until("git writes files", |_| self.started().exists());
    }
}

fn assert_the_save_is_not_lost(
    made: &Repository,
    session: &WorkspaceSession,
    is_time: impl Fn() -> bool,
) {
    thread::scope(|scope| {
        let switching = scope.spawn(|| switch(session, "work"));
        wait_until("git writes files", LONG, &is_time);
        set(session, &environment("dev"), "port", "9999");
        assert!(!switching.is_finished());
        assert_eq!(save(session), Err(SessionError::BranchMoved));
        assert_eq!(switching.join().expect("the switch ends"), Ok(()));
    });
    assert_eq!(made.on_disk(0), dev_with("4000"));
    assert!(made.is_clean());
    assert_eq!(port(session), "4000");
    assert_eq!(switch(session, "main"), Ok(()));
    assert_eq!(made.on_disk(0), dev_with("3000"));
    assert_eq!(port(session), "9999");
    assert!(matches!(save(session), Ok(SaveOutcome::Saved { .. })));
    assert!(made.on_disk(0).contains("9999"));
}

#[test]
fn a_save_during_a_slow_switch_is_not_lost() {
    let made = Repository::with_a_slow_switch(&[""]);
    let session = open(&start(made.app.path()), &made.workspaces[0]);
    let started = made.started();
    assert_the_save_is_not_lost(&made, &session, || started.exists());
}

#[test]
fn a_save_during_a_large_switch_is_not_lost() {
    let made = Repository::new(&[""]);
    for number in 0..FILES {
        write(made.path(), &format!("a/{number:05}.txt"), "x\n");
    }
    made.end();
    let session = open(&start(made.app.path()), &made.workspaces[0]);
    let first = made.path().join("a/00000.txt");
    assert_the_save_is_not_lost(&made, &session, || first.exists());
}

#[test]
fn text_typed_during_a_slow_switch_stays_with_its_branch() {
    let made = Repository::with_a_slow_switch(&[""]);
    let session = open(&start(made.app.path()), &made.workspaces[0]);
    let dev = environment("dev");
    thread::scope(|scope| {
        let switching = scope.spawn(|| switch(&session, "work"));
        wait_until("git writes files", LONG, || made.started().exists());
        let mut longest = Duration::ZERO;
        for typed in 5_000..5_100 {
            let before = Instant::now();
            set(&session, &dev, "port", &typed.to_string());
            assert_eq!(port(&session), typed.to_string());
            assert!(!session.is_at_rest());
            longest = longest.max(before.elapsed());
        }
        assert!(!switching.is_finished());
        assert!(longest < SLOW / 4, "{longest:?}");
        assert_eq!(switching.join().expect("the switch ends"), Ok(()));
    });
    assert_eq!(port(&session), "4000");
    assert!(made.is_clean());
    drop(session);
    let session = open(&start(made.app.path()), &made.workspaces[0]);
    assert_eq!(port(&session), "4000");
    assert_eq!(switch(&session, "main"), Ok(()));
    assert_eq!(port(&session), "5099");
}

#[test]
fn another_workspace_of_the_repository_waits_too() {
    let made = Repository::with_a_slow_switch(&["services/one", "services/two"]);
    let app = start(made.app.path());
    let one = open(&app, &made.workspaces[0]);
    let two = open(&app, &made.workspaces[1]);
    let elsewhere = TestFolder::new("elsewhere");
    write(elsewhere.path(), DEV, &dev_with("1"));
    write(made.path(), "services/three/README", "x\n");
    let ignored = || fs::read_to_string(made.path().join(".gitignore")).expect("it is there");
    let ignored_before = ignored();
    let third = made.path().join("services/three");
    thread::scope(|scope| {
        let switching = scope.spawn(|| switch(&one, "work"));
        wait_until("git writes files", LONG, || made.started().exists());
        let free = open(&app, elsewhere.path());
        set(&free, &environment("dev"), "port", "2");
        assert!(matches!(save(&free), Ok(SaveOutcome::Saved { .. })));
        assert!(!two.is_at_rest());
        set(&two, &environment("dev"), "port", "9999");
        assert!(!switching.is_finished());
        let arriving = scope.spawn(|| drop(open(&app, &third)));
        thread::sleep(SLOW / 8);
        assert_eq!(ignored(), ignored_before);
        assert!(!arriving.is_finished() && !switching.is_finished());
        let opening = scope.spawn(|| port(&open(&app, &made.workspaces[0])));
        assert_eq!(save(&two), Err(SessionError::BranchMoved));
        assert_eq!(opening.join().expect("it opens"), "4000");
        assert_eq!(switching.join().expect("the switch ends"), Ok(()));
    });
    assert!(ignored().contains("three"));
    assert_eq!(made.on_disk(1), dev_with("4000"));
    write(made.path(), ".gitignore", &ignored_before);
    assert_eq!(switch(&two, "main"), Ok(()));
    assert_eq!(port(&two), "9999");
}

#[test]
fn a_workspace_that_is_opened_through_a_link_waits_too() {
    let made = Repository::with_a_slow_switch(&["services/one", "services/two"]);
    let app = start(made.app.path());
    let links = TestFolder::new("links");
    let link = links.path().join("repo");
    std::os::unix::fs::symlink(made.path(), &link).expect("a link");
    let one = open(&app, &made.workspaces[0]);
    let two = open(&app, &link.join("services/two"));
    thread::scope(|scope| {
        let switching = scope.spawn(|| switch(&one, "work"));
        wait_until("git writes files", LONG, || made.started().exists());
        assert!(!two.is_at_rest());
        set(&two, &environment("dev"), "port", "9999");
        assert_eq!(save(&two), Err(SessionError::BranchMoved));
        assert_eq!(switching.join().expect("the switch ends"), Ok(()));
    });
    assert_eq!(switch(&two, "main"), Ok(()));
    assert_eq!(port(&two), "9999");
}

type Step<'a> = &'a dyn Fn(&mut Window, &mut App);

fn longest_answer(app: &mut Opened<'_>, steps: &[Step<'_>]) -> Duration {
    let answers = steps.iter().map(|step| {
        let before = Instant::now();
        app.cx.update(|window, cx| {
            step(window, cx);
            window.render_frame(cx);
        });
        before.elapsed()
    });
    answers.max().unwrap_or_default()
}

#[gpui_kit::test]
fn the_window_answers_while_git_switches(cx: &mut TestAppContext) {
    let made = Repository::with_a_slow_switch(&[""]);
    let elsewhere = TestFolder::new("elsewhere");
    write(elsewhere.path(), DEV, &dev_with("1"));
    let mut app = made.window(cx);
    let work = [(); 3].map(|()| WorkInBackground::start(app.cx));
    made.start_a_switch(&mut app);
    let longest = longest_answer(
        &mut app,
        &[
            &|window, cx| window.click(("variable-value", 0_usize), cx),
            &|window, cx| window.press("cmd-a", cx),
            &|window, cx| window.input("9999", cx),
            &|window, cx| window.press("enter", cx),
            &|window, cx| window.press("cmd-s", cx),
            &|window, cx| window.click(("menu", Menu::History as usize), cx),
            &|window, cx| window.click(("menu", Menu::Environment as usize), cx),
        ],
    );
    assert!(longest < SLOW / 2, "{longest:?}");
    assert!(made.is_on("main"), "git was done before the last answer");
    let outbox = app.shell.read_with(app.cx, |shell, _| shell.outbox.clone());
    let other = Command::OpenWorkspace(root(elsewhere.path()));
    app.cx.update(|_, cx| outbox.send(other, cx));
    thread::sleep(SLOW / 8);
    assert!(
        made.is_on("main"),
        "git was done before the other workspace"
    );
    app.wait_until("the other workspace opens", |app| {
        app.settle();
        app.label("workspace").contains("elsewhere")
    });
    assert!(made.is_on("main"), "the other workspace waited for git");
    app.wait_until("git is done", |app| {
        app.settle();
        made.is_done()
    });
    drop(work);
    app.settle();
    assert_eq!(made.on_disk(0), dev_with("4000"));
    git(made.path(), &["switch", "-q", "main"]);
    let session = open(&start(made.app.path()), &made.workspaces[0]);
    assert_eq!(port(&session), "9999");
}

#[gpui_kit::test]
fn a_quit_during_a_switch_does_not_wait_for_git(cx: &mut TestAppContext) {
    let made = Repository::with_a_slow_switch(&[""]);
    let mut app = made.window(cx);
    let work = WorkInBackground::start(app.cx);
    made.start_a_switch(&mut app);
    let longest = longest_answer(
        &mut app,
        &[
            &|window, cx| window.click(("variable-value", 0_usize), cx),
            &|window, cx| window.press("cmd-a", cx),
            &|window, cx| window.input("9999", cx),
            &|window, cx| window.press("cmd-q", cx),
            &|window, cx| window.press("cmd-q", cx),
        ],
    );
    assert!(longest < SLOW / 2, "{longest:?}");
    assert!(made.is_on("main"), "git was done before the last answer");
    let started = Instant::now();
    while !app.cx.windows().is_empty() {
        assert!(started.elapsed() < LONG, "the window stays");
        thread::sleep(Duration::from_millis(5));
        app.cx.run_until_parked();
    }
    assert!(made.is_on("main"), "the window waited for git");
    wait_until("git is done", LONG, || made.is_done());
    drop(work);
    assert_eq!(made.on_disk(0), dev_with("4000"));
    git(made.path(), &["switch", "-q", "main"]);
    let session = open(&start(made.app.path()), &made.workspaces[0]);
    assert_eq!(port(&session), "9999");
}
