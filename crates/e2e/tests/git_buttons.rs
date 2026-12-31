mod support;

use std::env;
use std::ffi::OsString;
use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use pirap_application::RowValue;
use pirap_application::ports::{ChangesError, StopSwitch};
use pirap_application::session::WorkspaceSession;
use pirap_domain::{BranchKey, BranchName, WorkspacePath};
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

fn words(told: Told) -> String {
    let Err(ChangesError::Failed { output }) = told else {
        panic!("{told:?}");
    };
    output.as_str().to_owned()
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
    let changes: [(&str, Change); 5] = [
        (DEV, |root| write(root, DEV, &dev_with("9000"))),
        (DEV, |root| {
            write(root, DEV, &dev_with("9000"));
            git(root, &["add", DEV]);
        }),
        (CODE, |root| write(root, CODE, "mine\n")),
        (NEW, |root| write(root, NEW, "mine\n")),
        (SECRET, |root| {
            git(root, &["switch", "-q", "work"]);
            write(root, SECRET, "theirs\n");
            git(root, &["add", "-f", SECRET]);
            commit_all(root, "a secret");
            git(root, &["switch", "-q", "main"]);
            write(root, SECRET, "port: made-up-value\n");
        }),
    ];
    for (file, change) in changes {
        let made = Place::with_two_branches("");
        change(&made.root);
        let session = made.open();
        let files = || {
            let mut files = hashes_below(&made.root);
            files.retain(|path, _| !path.starts_with(made.root.join("pirap/.state")));
            files
        };
        let before = files();
        let told = words(switch(&session, "work"));
        assert!(told.contains("would be overwritten"), "{told}");
        assert!(told.contains(file), "{told}");
        assert_eq!(files(), before, "{file}");
        assert_eq!(made.head(), "refs/heads/main");
    }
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
    for name in ["-", "nowhere", "HEAD~1", "@{-1}", "main~0"] {
        assert!(words(switch(&session, name)).contains("invalid reference"));
        assert_eq!(made.head(), "refs/heads/work");
    }
    assert_eq!(made.answer(&["for-each-ref"]).lines().count(), 2);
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
