mod support;

use std::env;
use std::ffi::OsString;
use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use pirap_application::RowValue;
use pirap_application::ports::{ChangesError, StopSwitch, SwitchRefusal};
use pirap_application::session::WorkspaceSession;
use pirap_domain::{BranchKey, BranchName, Operation, WorkspacePath};
use pirap_store::git::{GitProgram, GitSurroundings, SearchPath, UserConfig};
use pirap_store::{FileOptions, FolderWorkspaces};

use support::{
    TestFolder, commit_all, environment, git, hashes_below, open, set, start_with, write,
};

const DEV: &str = "pirap/environments/dev.yaml";
const SECRET: &str = "pirap/environments/dev.secret";
const CODE: &str = "src/main.rs";
const NEW: &str = "src/new.rs";
const NOBODY: &str = "/dev/null";
const ONLY_REAL: &str = "exec REAL \"$@\"";

type Told = Result<(), ChangesError>;
type Change = fn(&Path);

fn dev_with(port: &str) -> String {
    format!("pirap: 1\nvariables:\n- name: port\n  value: \"{port}\"\n")
}

fn surroundings(config: &Path) -> GitSurroundings {
    let variables = [
        ("GIT_CONFIG_GLOBAL", config.as_os_str().to_owned()),
        ("GIT_CONFIG_NOSYSTEM", "1".into()),
        ("GIT_CONFIG_COUNT", "1".into()),
        ("GIT_CONFIG_KEY_0", "maintenance.auto".into()),
        ("GIT_CONFIG_VALUE_0", "false".into()),
        ("GIT_AUTHOR_NAME", "Test".into()),
        ("GIT_AUTHOR_EMAIL", "test@example.test".into()),
        ("GIT_COMMITTER_NAME", "Test".into()),
        ("GIT_COMMITTER_EMAIL", "test@example.test".into()),
    ];
    GitSurroundings {
        user: UserConfig::default(),
        search_path: SearchPath::Fixed(env::var_os("PATH").unwrap_or_default()),
        variables: variables
            .map(|(name, value)| (OsString::from(name), value))
            .into(),
        ..GitSurroundings::default()
    }
}

fn set_mode(file: &Path, mode: u32) {
    fs::set_permissions(file, fs::Permissions::from_mode(mode)).expect("the file is ours");
}

fn program(file: &Path, script: &str) {
    let folder = file.parent().expect("a program is in a folder");
    fs::create_dir_all(folder).expect("the folder is writable");
    fs::write(file, format!("#!/bin/sh\n{script}\n")).expect("the file is writable");
    set_mode(file, 0o755);
}

struct Place {
    app: TestFolder,
    repo: TestFolder,
    root: PathBuf,
}

impl Place {
    fn without_git(below: &str) -> Self {
        let repo = TestFolder::new("git-buttons");
        let root = repo.path().join(below);
        write(&root, DEV, &dev_with("3000"));
        Self {
            app: TestFolder::new("app"),
            repo,
            root,
        }
    }

    fn with_two_branches(below: &str) -> Self {
        let made = Self::without_git(below);
        let repo = made.repo.path();
        git(repo, &["init", "-q", "-b", "main"]);
        write(repo, CODE, "fn main() {}\n");
        drop(made.open());
        commit_all(repo, "start");
        git(repo, &["switch", "-q", "-c", "work"]);
        write(&made.root, DEV, &dev_with("4000"));
        write(repo, CODE, "fn main() { }\n");
        write(repo, NEW, "theirs\n");
        commit_all(repo, "work");
        git(repo, &["switch", "-q", "main"]);
        made
    }

    fn open_with(&self, around: GitSurroundings) -> Arc<WorkspaceSession> {
        let options = FileOptions {
            git: Arc::new(GitProgram::new(around)),
            ..FileOptions::default()
        };
        let started = start_with(self.app.path(), FolderWorkspaces::new(options));
        open(&started, &self.root)
    }

    fn open(&self) -> Arc<WorkspaceSession> {
        self.open_with(surroundings(Path::new(NOBODY)))
    }

    fn open_with_git_that(&self, script: &str) -> Arc<WorkspaceSession> {
        let path = env::var_os("PATH").unwrap_or_default();
        let real = env::split_paths(&path)
            .map(|folder| folder.join("git"))
            .find(|git| git.is_file())
            .expect("git is installed");
        let real = format!("'{}'", real.display());
        let script = format!("{script}\n{ONLY_REAL}").replace("REAL", &real);
        program(&self.app.join("bin/git"), &script);
        let folders = [self.app.join("bin")]
            .into_iter()
            .chain(env::split_paths(&path));
        let path = env::join_paths(folders).expect("the folders have no colon");
        self.open_with(GitSurroundings {
            search_path: SearchPath::Fixed(path),
            ..surroundings(Path::new(NOBODY))
        })
    }

    fn answer(&self, arguments: &[&str]) -> String {
        let answer = git(self.repo.path(), arguments);
        let answer = String::from_utf8(answer).expect("git answers in UTF-8");
        answer.trim().to_owned()
    }

    fn head(&self) -> String {
        self.answer(&["symbolic-ref", "HEAD"])
    }
}

fn init(session: &WorkspaceSession) -> Told {
    session.init_git(&StopSwitch::default())
}

fn switch(session: &WorkspaceSession, branch: &str) -> Told {
    let branch = BranchName::parse(branch).expect("a branch name");
    session.switch_to(&branch, &StopSwitch::default())
}

fn stop_when(file: &Path, press: impl FnOnce(&StopSwitch) -> Told + Send) -> Told {
    let stop = StopSwitch::default();
    std::thread::scope(|scope| {
        let pressed = scope.spawn(|| press(&stop));
        while !file.exists() && !pressed.is_finished() {
            std::thread::sleep(Duration::from_millis(5));
        }
        stop.stop();
        pressed.join().expect("git does not panic")
    })
}

fn words(told: Told) -> String {
    let Err(ChangesError::Failed { output }) = told else {
        panic!("{told:?}");
    };
    output.as_str().to_owned()
}

fn refusal(told: Told) -> (SwitchRefusal, String) {
    let Err(ChangesError::SwitchRefused { why, output }) = told else {
        panic!("{told:?}");
    };
    (why, output.as_str().to_owned())
}

fn changed(file: &str) -> SwitchRefusal {
    SwitchRefusal::NotCommitted(vec![file.to_owned()])
}

fn in_the_way(file: &str) -> SwitchRefusal {
    SwitchRefusal::InTheWay(vec![file.to_owned()])
}

fn conflict(root: &Path, start: &[&str]) {
    git(root, &["switch", "-q", "-c", "other"]);
    write(root, CODE, "theirs\n");
    commit_all(root, "theirs");
    git(root, &["switch", "-q", "main"]);
    write(root, CODE, "ours\n");
    commit_all(root, "ours");
    write(root, CODE, "ours again\n");
    commit_all(root, "ours again");
    let ran = std::process::Command::new("git")
        .arg("-C")
        .arg(root)
        .args(start)
        .env("GIT_CONFIG_GLOBAL", NOBODY)
        .env("GIT_COMMITTER_NAME", "Test")
        .env("GIT_COMMITTER_EMAIL", "test@example.test")
        .output()
        .expect("git runs");
    assert!(!ran.status.success(), "{ran:?}");
}

fn has_port(session: &WorkspaceSession, port: &str) -> bool {
    let shown = session.document(&environment("dev"));
    let row = &shown.expect("dev is there").rows[0];
    row.value == RowValue::Plain(port.to_owned())
}

#[test]
fn git_starts_in_the_workspace_with_the_branch_name_of_the_user() {
    let made = Place::without_git("");
    write(&made.root, SECRET, "port: made-up-value\n");
    let config = made.app.join("gitconfig");
    fs::write(&config, "[init]\n\tdefaultBranch = trunk\n").expect("the file is writable");
    let session = made.open_with(surroundings(&config));
    set(&session, &environment("dev"), "port", "9000");
    assert_eq!(init(&session), Ok(()));
    assert_eq!(made.head(), "refs/heads/trunk");
    let trunk = BranchName::parse("trunk").expect("a branch name");
    assert_eq!(session.overview().head.branch, BranchKey::Named(trunk));
    assert!(has_port(&session, "9000"));
    assert_eq!(made.answer(&["count-objects"]), "0 objects, 0 kilobytes");

    let found = session.changes().expect("git can be read");
    let found = found.expect("a repository is there");
    let files: Vec<String> = (found.unstaged.files.iter())
        .map(|file| file.path.to_string())
        .collect();
    assert_eq!(files, [".gitignore", DEV]);
    for private in [SECRET, "pirap/drafts/x", "pirap/history/x", "pirap/a.local"] {
        assert_eq!(made.answer(&["check-ignore", private]), private);
    }
    let dev: WorkspacePath = DEV.parse().expect("a file of the workspace");
    let stop = StopSwitch::default();
    assert_eq!(session.stage(&[dev], &stop), Ok(()));
    let committed = session.commit("feat: start", None, &stop);
    assert!(committed.is_ok(), "{committed:?}");
    assert_eq!(made.answer(&["show", "--format=", "--name-only"]), DEV);
}

#[test]
fn the_panel_asks_for_the_ignore_lines_right_after_git_started() {
    for below in ["", "services/ร้าน"] {
        let made = Place::without_git(below);
        let session = made.open();
        let must_commit = || {
            let panel = session.branch_panel().expect("the branches are readable");
            panel.must_commit_ignore_line
        };
        assert!(!must_commit());
        assert_eq!(init(&session), Ok(()));
        assert!(must_commit());
        commit_all(&made.root, "start");
        assert!(!must_commit());
    }
}

#[test]
fn pirap_can_read_what_it_starts_whatever_format_the_user_likes() {
    for format in [
        "defaultRefFormat = reftable",
        "defaultObjectFormat = sha256",
    ] {
        let made = Place::without_git("");
        let config = made.app.join("gitconfig");
        let text = format!("[init]\n\t{format}\n\tdefaultBranch = trunk\n");
        fs::write(&config, text).expect("the file is writable");
        let session = made.open_with(surroundings(&config));
        assert_eq!(init(&session), Ok(()), "{format}");
        let dev: WorkspacePath = DEV.parse().expect("a file of the workspace");
        let stop = StopSwitch::default();
        assert_eq!(session.stage(&[dev], &stop), Ok(()), "{format}");
        let committed = session.commit("feat: start", None, &stop);
        assert!(committed.is_ok(), "{format}: {committed:?}");
        assert_eq!(made.head(), "refs/heads/trunk");
    }
}

#[test]
fn git_never_starts_where_a_repository_or_its_rest_already_is() {
    let puts: [Change; 5] = [
        |at| drop(git(at, &["init", "-q", "-b", "main"])),
        |at| fs::create_dir(at.join(".git")).expect("the folder is writable"),
        |at| write(at, ".git", "gitdir: /nowhere\n"),
        |at| symlink("/nowhere", at.join(".git")).expect("the folder is writable"),
        |at| write(at, ".git/HEAD", "broken\n"),
    ];
    for (index, put) in puts.into_iter().enumerate() {
        for is_above in [false, true] {
            let made = Place::without_git("services/shop");
            let session = made.open();
            let at = if is_above {
                made.repo.path()
            } else {
                &made.root
            };
            put(at);
            let git = at.join(".git");
            let files = || match git.is_dir() {
                true => format!("{:?}", hashes_below(&git)),
                false => format!("{:?} {:?}", fs::read(&git), fs::read_link(&git)),
            };
            let before = files();
            let expected = Err(ChangesError::GitIsThere(git.clone()));
            assert_eq!(init(&session), expected, "{index} {is_above}");
            assert_eq!(files(), before, "{index} {is_above}");
            assert!(!is_above || !made.root.join(".git").exists());
        }
    }
}

#[test]
fn git_never_starts_inside_a_bare_repository() {
    let made = Place::without_git("shop");
    git(made.repo.path(), &["init", "-q", "--bare"]);
    let session = made.open();
    let told = init(&session);
    assert!(matches!(told, Err(ChangesError::GitIsThere(_))), "{told:?}");
    assert!(!made.root.join(".git").exists());
}

#[test]
fn a_repository_that_comes_while_git_is_asked_is_left_alone() {
    let made = Place::without_git("");
    let session = made.open_with_git_that(
        "case \"$1\" in rev-parse) REAL \"$@\"; code=$?; mkdir .git; \
         echo theirs > .git/HEAD; exit $code;; esac",
    );
    let git = made.root.join(".git");
    assert_eq!(init(&session), Err(ChangesError::GitIsThere(git.clone())));
    let head = fs::read_to_string(git.join("HEAD")).expect("the file is there");
    assert_eq!(head, "theirs\n");
    assert_eq!(fs::read_dir(git).expect("the folder is there").count(), 1);
}

#[test]
fn a_start_that_fails_leaves_nothing_or_tells_what_is_left() {
    let made = Place::without_git("");
    let git = made.root.join(".git");
    let session = made.open_with_git_that(
        "case \"$1\" in init) echo half > .git/config; echo no room >&2; exit 1;; esac",
    );
    assert_eq!(words(init(&session)), "no room");
    assert!(!git.exists());

    let session = made.open_with_git_that(
        "case \"$1\" in init) mkdir -p .git/objects/ab; echo > .git/objects/ab/cd; \
         echo no room >&2; exit 1;; esac",
    );
    let told = init(&session);
    let Err(ChangesError::InitLeftGit { git: left, output }) = told else {
        panic!("{told:?}");
    };
    assert_eq!((&left, output.as_str()), (&git, "no room"));
    assert!(git.join("objects/ab/cd").exists());
    fs::remove_dir_all(&git).expect("the test may delete it");

    let at = made.app.join("at");
    let script = format!(
        "case \"$1\" in init) echo > '{}'; sleep 60;; esac",
        at.display()
    );
    let session = made.open_with_git_that(&script);
    let told = stop_when(&at, |stop| session.init_git(stop));
    assert_eq!(told, Err(ChangesError::Stopped));
    assert!(!git.exists());

    let session = made.open();
    set_mode(&made.root, 0o555);
    let told = init(&session);
    set_mode(&made.root, 0o755);
    assert!(words(told).contains("ermission denied"));
    assert!(!git.exists());
    assert_eq!(init(&session), Ok(()));
}

#[test]
fn a_switch_goes_there_and_back_and_the_draft_waits() {
    for below in ["", "services/shop"] {
        let made = Place::with_two_branches(below);
        let session = made.open();
        set(&session, &environment("dev"), "port", "9000");
        assert_eq!(switch(&session, "work"), Ok(()));
        assert_eq!(made.head(), "refs/heads/work");
        assert!(has_port(&session, "4000"));
        assert_eq!(switch(&session, "main"), Ok(()));
        assert_eq!(made.head(), "refs/heads/main");
        assert!(has_port(&session, "9000"));
        git(made.repo.path(), &["switch", "-q", "--detach"]);
        session.refresh();
        assert_eq!(switch(&session, "work"), Ok(()));
        assert_eq!(made.head(), "refs/heads/work");
    }
}

#[test]
fn a_switch_that_would_lose_a_file_is_refused_with_its_name() {
    let changes: [(SwitchRefusal, Change); 6] = [
        (changed(DEV), |root| write(root, DEV, &dev_with("9000"))),
        (changed(DEV), |root| {
            write(root, DEV, &dev_with("9000"));
            git(root, &["add", DEV]);
        }),
        (changed(CODE), |root| write(root, CODE, "mine\n")),
        (in_the_way(NEW), |root| write(root, NEW, "mine\n")),
        (in_the_way(NEW), |root| {
            write(root, "src/new.rs/mine", "x\n")
        }),
        (in_the_way(SECRET), |root| {
            git(root, &["switch", "-q", "work"]);
            write(root, SECRET, "theirs\n");
            git(root, &["add", "-f", SECRET]);
            commit_all(root, "a secret");
            git(root, &["switch", "-q", "main"]);
            write(root, SECRET, "port: made-up-value\n");
        }),
    ];
    for (reason, change) in changes {
        let made = Place::with_two_branches("");
        change(&made.root);
        let session = made.open();
        let files = || {
            let mut files = hashes_below(&made.root);
            files.retain(|path, _| !path.starts_with(made.root.join("pirap/.state")));
            files
        };
        let before = files();
        let (why, output) = refusal(switch(&session, "work"));
        assert!(output.starts_with("error: "), "{output}");
        assert_eq!(why, reason);
        assert_eq!(files(), before, "{reason:?}");
        assert_eq!(made.head(), "refs/heads/main");
    }
}

#[test]
fn files_of_both_kinds_are_told_with_the_changed_ones_first() {
    let made = Place::with_two_branches("");
    write(&made.root, DEV, &dev_with("9000"));
    write(&made.root, CODE, "mine\n");
    write(&made.root, NEW, "mine\n");
    let (why, output) = refusal(switch(&made.open(), "work"));
    let both = vec![DEV.to_owned(), CODE.to_owned()];
    assert_eq!(why, SwitchRefusal::NotCommitted(both));
    assert!(output.contains(NEW), "{output}");
}

#[test]
fn a_switch_during_an_operation_is_refused_with_the_operation() {
    let starts: [(Operation, Change); 4] = [
        (Operation::Merge, |root| conflict(root, &["merge", "other"])),
        (Operation::Rebase, |root| {
            conflict(root, &["rebase", "other"]);
        }),
        (Operation::CherryPick, |root| {
            conflict(root, &["cherry-pick", "other"]);
        }),
        (Operation::Revert, |root| {
            conflict(root, &["revert", "--no-edit", "HEAD~1"]);
        }),
    ];
    for (operation, start) in starts {
        let made = Place::with_two_branches("");
        start(&made.root);
        let session = made.open();
        let status = made.answer(&["status", "--porcelain"]);
        let (why, output) = refusal(switch(&session, "work"));
        assert_eq!(why, SwitchRefusal::Unfinished(operation));
        assert!(!output.is_empty());
        assert_eq!(made.answer(&["status", "--porcelain"]), status);
    }
    let made = Place::with_two_branches("");
    git(&made.root, &["bisect", "start"]);
    write(&made.root, CODE, "mine\n");
    let session = made.open();
    let (why, _) = refusal(switch(&session, "work"));
    assert_eq!(why, changed(CODE));
}

#[test]
fn a_branch_that_is_open_in_another_folder_is_told_with_the_folder() {
    let made = Place::with_two_branches("");
    let other = made.app.join("other");
    let folder = other.display().to_string();
    git(&made.root, &["worktree", "add", "-q", &folder, "work"]);
    let (why, output) = refusal(switch(&made.open(), "work"));
    let SwitchRefusal::OpenIn(found) = why else {
        panic!("{why:?}");
    };
    let real = |path: &Path| path.canonicalize().expect("the folder is there");
    assert_eq!(real(&found), real(&other));
    assert!(output.contains("work"));
}

#[test]
fn a_switch_beside_another_git_waits_for_the_user() {
    let made = Place::with_two_branches("");
    let lock = made.root.join(".git/index.lock");
    fs::write(&lock, "").expect("the folder is writable");
    let session = made.open();
    assert_eq!(switch(&session, "work"), Err(ChangesError::IndexLocked));
    assert!(lock.exists());
    assert_eq!(made.head(), "refs/heads/main");
}

#[test]
fn a_branch_name_is_never_read_as_an_option() {
    for name in ["--detach", "-Cwork", "--discard-changes", "--orphan=x"] {
        let made = Place::with_two_branches("");
        let branches = made.root.join(".git/refs/heads");
        let tip = fs::read(branches.join("work")).expect("the branch is there");
        fs::write(branches.join(name), tip).expect("the folder is writable");
        let refs = made.answer(&["for-each-ref"]);
        let session = made.open();
        assert_eq!(switch(&session, name), Ok(()), "{name}");
        assert_eq!(made.head(), format!("refs/heads/{name}"));
        assert_eq!(made.answer(&["for-each-ref"]), refs);
    }
    let made = Place::with_two_branches("");
    git(&made.root, &["switch", "-q", "work"]);
    let session = made.open();
    let branches = made.root.join(".git/refs/heads");
    fs::copy(branches.join("main"), branches.join("-")).expect("the folder is writable");
    assert!(words(switch(&session, "-")).contains("invalid reference"));
    fs::remove_file(branches.join("-")).expect("the file is there");
    for name in ["-", "nowhere", "HEAD~1", "@{-1}", "main~0"] {
        assert!(words(switch(&session, name)).contains("invalid reference"));
        assert_eq!(made.head(), "refs/heads/work");
    }
    assert_eq!(made.answer(&["for-each-ref"]).lines().count(), 2);
}

#[test]
fn a_switch_to_the_branch_it_is_on_runs_no_hook() {
    let made = Place::with_two_branches("");
    let at = made.app.join("at");
    let hook = made.root.join(".git/hooks/post-checkout");
    program(&hook, &format!("echo > '{}'", at.display()));
    let session = made.open();
    assert_eq!(switch(&session, "main"), Ok(()));
    assert!(!at.exists());
    assert_eq!(switch(&session, "work"), Ok(()));
    assert!(at.exists());
}

#[test]
fn a_hook_that_fails_after_the_switch_does_not_hide_the_switch() {
    let made = Place::with_two_branches("");
    let hook = made.root.join(".git/hooks/post-checkout");
    program(&hook, "echo no tools >&2; exit 1");
    let session = made.open();
    let told = switch(&session, "work");
    let Err(ChangesError::HookFailedAfterSwitch { output }) = told else {
        panic!("{told:?}");
    };
    assert!(output.as_str().contains("no tools"));
    assert_eq!(made.head(), "refs/heads/work");
    assert!(has_port(&session, "4000"));
}

#[test]
fn a_stop_ends_the_hook_and_never_cuts_the_switch_in_half() {
    let made = Place::with_two_branches("");
    let stopped = StopSwitch::default();
    stopped.stop();
    let work = BranchName::parse("work").expect("a branch name");
    let session = made.open();
    let told = session.switch_to(&work, &stopped);
    assert_eq!(told, Err(ChangesError::Stopped));
    assert_eq!(made.head(), "refs/heads/main");

    let at = made.app.join("at");
    let script = format!(
        "case \"$1\" in switch) echo > '{}'; sleep 1;; esac",
        at.display()
    );
    let slow_end = format!(
        "case \"$1\" in switch) REAL \"$@\"; code=$?; echo > '{}'; sleep 1; exit $code;; esac",
        at.display()
    );
    for script in [script, slow_end] {
        let session = made.open_with_git_that(&script);
        let told = stop_when(&at, |stop| session.switch_to(&work, stop));
        assert_eq!(told, Ok(()), "{script}");
        assert_eq!(made.head(), "refs/heads/work");
        assert_eq!(made.answer(&["status", "--porcelain"]), "");
        git(&made.root, &["switch", "-q", "main"]);
        fs::remove_file(&at).expect("the file is there");
    }

    let hook = made.root.join(".git/hooks/post-checkout");
    let in_hook = made.app.join("in-hook");
    program(&hook, &format!("echo > '{}'; sleep 60", in_hook.display()));
    let session = made.open();
    let started = Instant::now();
    let told = stop_when(&in_hook, |stop| session.switch_to(&work, stop));
    assert_eq!(told, Err(ChangesError::HookStoppedAfterSwitch));
    assert!(started.elapsed() < Duration::from_secs(30));
    assert_eq!(made.head(), "refs/heads/work");
    assert_eq!(made.answer(&["status", "--porcelain"]), "");
    assert!(has_port(&session, "4000"));
}
