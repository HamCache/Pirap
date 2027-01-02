mod support;

use std::collections::BTreeMap;
use std::env;
use std::ffi::OsString;
use std::fs;
use std::io::Write;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use pirap_application::ports::{ChangesError, PrivateFile, StopSwitch};
use pirap_application::session::{
    ChangedByHook, CommitOutcome, FindingPlace, SecretsInCommit, WorkspaceSession,
};
use pirap_domain::{ChangeKind, ChangeList, ChangeSide, Operation, WorkspacePath};
use pirap_store::git::{GitProgram, GitSurroundings, SearchPath, UserConfig};
use pirap_store::{FileOptions, FolderWorkspaces};

use support::{
    TestFolder, add, child_folder, commit_all, environment, git, hashes_below, open, set,
    start_with, this_test_in_a_child, wait_until, write,
};

const DEV: &str = "pirap/environments/dev.yaml";
const DEV_SECRET: &str = "pirap/environments/dev.secret";
const NOTES: &str = "pirap/notes.txt";
const DEV_FIRST: &str = "pirap: 1\nname: dev\nvariables:\n- name: pin\n  secret: true\n";
const VALUE: &str = "blue-horse-7";
const LONG: Duration = Duration::from_secs(30);
const SLOW_LOOK: Duration = Duration::from_secs(2);

fn surroundings() -> GitSurroundings {
    let variables = [
        ("GIT_CONFIG_GLOBAL", "/dev/null"),
        ("GIT_CONFIG_NOSYSTEM", "1"),
        ("GIT_CONFIG_COUNT", "1"),
        ("GIT_CONFIG_KEY_0", "maintenance.auto"),
        ("GIT_CONFIG_VALUE_0", "false"),
        ("GIT_AUTHOR_NAME", "Test"),
        ("GIT_AUTHOR_EMAIL", "test@example.test"),
        ("GIT_COMMITTER_NAME", "Test"),
        ("GIT_COMMITTER_EMAIL", "test@example.test"),
    ];
    GitSurroundings {
        user: UserConfig::default(),
        search_path: SearchPath::Fixed(env::var_os("PATH").unwrap_or_default()),
        variables: variables
            .map(|(name, value)| (OsString::from(name), OsString::from(value)))
            .into(),
        ..GitSurroundings::default()
    }
}

fn looking_every(time_between_looks: Duration) -> GitSurroundings {
    GitSurroundings {
        time_between_looks,
        ..surroundings()
    }
}

fn open_at(app: &TestFolder, workspace: &Path, around: GitSurroundings) -> Arc<WorkspaceSession> {
    let options = FileOptions {
        git: Arc::new(GitProgram::new(around)),
        ..FileOptions::default()
    };
    let started = start_with(app.path(), FolderWorkspaces::new(options));
    open(&started, workspace)
}

struct Work {
    folder: TestFolder,
    app: TestFolder,
    repo: PathBuf,
    prefix: &'static str,
    session: Arc<WorkspaceSession>,
}

impl Work {
    fn new() -> Self {
        Self::at("", surroundings())
    }

    fn at(prefix: &'static str, around: GitSurroundings) -> Self {
        let folder = TestFolder::new("commit");
        let app = TestFolder::new("commit-app");
        let repo = folder.join("repo");
        fs::create_dir(&repo).expect("the folder is new");
        git(&repo, &["init", "-q", "-b", "main"]);
        write(&repo, &format!("{prefix}{DEV}"), DEV_FIRST);
        let secret = format!("pirap: 1\nsecrets:\n  variables/pin: {VALUE}\n");
        write(&repo, &format!("{prefix}{DEV_SECRET}"), &secret);
        write(&repo, "src/main.rs", "fn main() {}\n");
        write(&repo, "other/pirap/environments/dev.yaml", "pirap: 1\n");
        let session = open_at(&app, &repo.join(prefix), around);
        commit_all(&repo, "test: first");
        Self {
            folder,
            app,
            repo,
            prefix,
            session,
        }
    }

    fn write(&self, file: &str, text: &str) {
        write(&self.repo, &format!("{}{file}", self.prefix), text);
    }

    fn git(&self, arguments: &[&str]) -> String {
        String::from_utf8_lossy(&git(&self.repo, arguments)).into_owned()
    }

    fn lists(&self) -> (Vec<String>, Vec<String>) {
        let changes = self.session.changes().expect("the repository is readable");
        let changes = changes.expect("there is a repository");
        (names(&changes.staged), names(&changes.unstaged))
    }

    fn try_stage(&self, files: &[&str]) -> Result<(), ChangesError> {
        self.session.stage(&paths(files), &StopSwitch::default())
    }

    fn stage(&self, files: &[&str]) {
        self.try_stage(files).expect("the files are staged");
    }

    fn try_unstage(&self, files: &[&str]) -> Result<(), ChangesError> {
        self.session.unstage(&paths(files), &StopSwitch::default())
    }

    fn unstage(&self, files: &[&str]) {
        self.try_unstage(files).expect("the files are unstaged");
    }

    fn try_commit(&self) -> Result<CommitOutcome, ChangesError> {
        self.session
            .commit("test: try it", None, &StopSwitch::default())
    }

    fn commit(&self, message: &str) -> CommitOutcome {
        self.session
            .commit(message, None, &StopSwitch::default())
            .expect("the commit is made")
    }

    fn hook(&self, name: &str, script: &str) {
        program(&self.repo.join(".git/hooks").join(name), script);
    }

    fn index(&self) -> String {
        self.git(&["ls-files", "--stage"])
    }

    fn state(&self) -> (String, String, Vec<u8>) {
        let bytes = fs::read(self.repo.join(".git/index")).expect("there is an index");
        (self.git(&["rev-parse", "HEAD"]), self.index(), bytes)
    }

    fn assert_no_temporary_file(&self) {
        let mut left = names_in(&self.repo.join(".git"));
        left.retain(|name| name.starts_with("pirap-commit-"));
        assert_eq!(left, Vec::<String>::new());
    }
}

fn program(file: &Path, script: &str) {
    let folder = file.parent().expect("a program is in a folder");
    fs::create_dir_all(folder).expect("the folder is writable");
    fs::write(file, format!("#!/bin/sh\n{script}\n")).expect("the file is writable");
    set_mode(file, 0o755);
}

fn set_mode(file: &Path, mode: u32) {
    fs::set_permissions(file, fs::Permissions::from_mode(mode)).expect("the file is ours");
}

fn path(text: &str) -> WorkspacePath {
    text.parse().expect("a file of the workspace")
}

fn paths(texts: &[&str]) -> Vec<WorkspacePath> {
    texts.iter().map(|text| path(text)).collect()
}

fn text_of(folder: &Path) -> &str {
    folder.to_str().expect("a temp folder is text")
}

fn names(list: &ChangeList) -> Vec<String> {
    let files = list.files.iter();
    files
        .map(|file| {
            let letter = match file.kind {
                ChangeKind::Modified => 'M',
                ChangeKind::Added => 'A',
                ChangeKind::Deleted => 'D',
                ChangeKind::Renamed { .. } => 'R',
                ChangeKind::TypeChanged => 'T',
                ChangeKind::Conflicted => 'U',
                ChangeKind::MaybeModified { .. } => '?',
            };
            format!("{letter} {}", file.path)
        })
        .collect()
}

fn is_made(outcome: &CommitOutcome) -> bool {
    matches!(
        outcome,
        CommitOutcome::Committed {
            changed_by_hook: None,
            ..
        }
    )
}

fn by_the_hook(outcome: &CommitOutcome) -> &ChangedByHook {
    let CommitOutcome::Committed {
        changed_by_hook: Some(changed),
        ..
    } = outcome
    else {
        panic!("the hook changed nothing: {outcome:?}");
    };
    changed
}

#[test]
fn what_is_staged_in_the_workspace_is_committed_and_nothing_else() {
    for prefix in ["", "services/shop/"] {
        let work = Work::at(prefix, surroundings());
        work.write(DEV, "pirap: 1\nname: staged\n");
        work.write("pirap/new.txt", "new\n");
        write(&work.repo, "src/main.rs", "fn main() { staged() }\n");
        write(&work.repo, "src/added.rs", "new\n");
        write(
            &work.repo,
            "other/pirap/environments/dev.yaml",
            "pirap: 2\n",
        );
        work.git(&["add", "src", "other"]);
        write(&work.repo, "src/main.rs", "fn main() { edited_again() }\n");
        work.stage(&[DEV, "pirap/new.txt"]);
        work.write(DEV, "pirap: 1\nname: edited again\n");
        let outside = || work.git(&["diff", "--cached", "--", "src", "other"]);
        let outside_before = outside();
        assert!(outside_before.contains("staged()"));

        let made = work.commit("feat(shop): change dev\n\n# not a comment\n");
        let CommitOutcome::Committed {
            commit,
            files,
            changed_by_hook,
        } = made
        else {
            panic!("{made:?}");
        };
        assert_eq!((files, changed_by_hook), (2, None));
        assert_eq!(work.git(&["rev-parse", "HEAD"]).trim(), commit.as_str());
        let shown = work.git(&["show", "--format=%B", "--name-only", "HEAD"]);
        let expected = format!(
            "feat(shop): change dev\n\n# not a comment\n\n\n{prefix}{DEV}\n{prefix}pirap/new.txt\n"
        );
        assert_eq!(shown, expected);
        let committed = work.git(&["show", &format!("HEAD:{prefix}{DEV}")]);
        assert_eq!(committed, "pirap: 1\nname: staged\n");
        assert_eq!(outside(), outside_before);
        let staged = work.git(&["diff", "--cached", "--name-only"]);
        assert_eq!(staged.lines().count(), 3);
        assert_eq!(work.lists(), (vec![], vec![format!("M {DEV}")]));
        work.assert_no_temporary_file();
    }
}

#[test]
fn unstage_puts_back_every_kind_of_change() {
    for prefix in ["", "services/shop/"] {
        let work = Work::at(prefix, surroundings());
        let long = "a line that is long enough to be found again\n".repeat(5);
        for (file, text) in [
            ("pirap/changed.txt", "before\n"),
            ("pirap/deleted.txt", "gone soon\n"),
            ("pirap/old-name.txt", long.as_str()),
            ("pirap/run.sh", "echo\n"),
            ("pirap/to-link", "a file\n"),
            ("pirap/to-folder", "also a file\n"),
            ("pirap/folder-to-link/a.txt", "a\n"),
            ("pirap/folder-to-link/b.txt", "b\n"),
        ] {
            work.write(file, text);
        }
        commit_all(&work.repo, "test: files");
        let clean = work.index();
        let folder = work.repo.join(prefix);

        work.write("pirap/new.txt", "new\n");
        work.write("pirap/changed.txt", "after\n");
        fs::remove_file(folder.join("pirap/deleted.txt")).expect("it is there");
        fs::rename(
            folder.join("pirap/old-name.txt"),
            folder.join("pirap/new-name.txt"),
        )
        .expect("it is there");
        set_mode(&folder.join("pirap/run.sh"), 0o755);
        fs::remove_file(folder.join("pirap/to-link")).expect("it is there");
        symlink("changed.txt", folder.join("pirap/to-link")).expect("the folder is writable");
        fs::remove_file(folder.join("pirap/to-folder")).expect("it is there");
        work.write("pirap/to-folder/inside.txt", "inside\n");
        let was_a_folder = folder.join("pirap/folder-to-link");
        fs::rename(&was_a_folder, folder.join("elsewhere")).expect("it is there");
        symlink("../elsewhere", was_a_folder).expect("the folder is writable");
        let on_disk = hashes_below(&folder.join("pirap"));
        let every = [
            "pirap/changed.txt",
            "pirap/deleted.txt",
            "pirap/folder-to-link",
            "pirap/folder-to-link/a.txt",
            "pirap/folder-to-link/b.txt",
            "pirap/new-name.txt",
            "pirap/new.txt",
            "pirap/old-name.txt",
            "pirap/run.sh",
            "pirap/to-folder",
            "pirap/to-folder/inside.txt",
            "pirap/to-link",
        ];
        work.stage(&every);
        let staged = [
            "M pirap/changed.txt",
            "D pirap/deleted.txt",
            "A pirap/folder-to-link",
            "D pirap/folder-to-link/a.txt",
            "D pirap/folder-to-link/b.txt",
            "R pirap/new-name.txt",
            "A pirap/new.txt",
            "M pirap/run.sh",
            "D pirap/to-folder",
            "A pirap/to-folder/inside.txt",
            "T pirap/to-link",
        ];
        assert_eq!(work.lists(), (staged.map(str::to_owned).into(), vec![]));
        let all_staged = work.index();

        for row in staged {
            let file = &row[2..];
            let mut left: Vec<String> = staged.map(str::to_owned).into();
            left.retain(|other| other != row);
            left.retain(|other| match file {
                "pirap/to-folder" => other != "A pirap/to-folder/inside.txt",
                "pirap/folder-to-link/a.txt" | "pirap/folder-to-link/b.txt" => {
                    other != "A pirap/folder-to-link"
                }
                _ => true,
            });
            work.unstage(&[file]);
            assert_eq!(work.lists().0, left, "{row}");
            work.stage(&every);
            assert_eq!(work.index(), all_staged, "{row}");
        }
        work.unstage(&["pirap/to-folder", "pirap/folder-to-link/a.txt"]);
        work.stage(&["pirap/to-folder", "pirap/folder-to-link/a.txt"]);
        let hidden_only = work.lists().0;
        assert!(hidden_only.contains(&"D pirap/to-folder".to_owned()));
        assert!(hidden_only.contains(&"D pirap/folder-to-link/a.txt".to_owned()));
        work.stage(&every);
        assert_eq!(work.index(), all_staged);
        let rows = staged.map(|row| &row[2..]);
        work.unstage(&rows);
        assert_eq!(work.index(), clean);
        assert_eq!(work.lists().0, Vec::<String>::new());
        assert_eq!(hashes_below(&folder.join("pirap")), on_disk);

        work.git(&["add", "-N", &format!("{prefix}pirap/new.txt")]);
        let promised = work.index();
        assert_eq!(work.lists().0, Vec::<String>::new());
        work.unstage(&["pirap/new.txt"]);
        assert_eq!(work.index(), promised);
        work.stage(&["pirap/new.txt"]);
        work.unstage(&["pirap/new.txt"]);
        assert_eq!(work.index(), clean);
    }
}

#[test]
fn a_hook_that_refuses_is_told_with_its_output_and_leaves_the_index() {
    let work = Work::new();
    work.write(NOTES, "new\n");
    write(&work.repo, "src/main.rs", "fn main() { staged() }\n");
    work.git(&["add", "src"]);
    work.stage(&[NOTES]);
    let before = work.state();
    let print = format!(
        "i=0; while [ $i -lt 9000 ]; do echo \"line $i of the hook\"; i=$((i+1)); done\n\
         printf '\\033[31mfound {VALUE}\\033[0m\\n' >&2\nexit 1"
    );
    for hook in ["pre-commit", "commit-msg", "prepare-commit-msg"] {
        work.hook(hook, &print);
        let refused = work.try_commit();
        let Err(ChangesError::HookRefused {
            hook: named,
            output,
        }) = refused
        else {
            panic!("{refused:?}");
        };
        assert_eq!(named, hook);
        let output = output.as_str();
        assert!(output.ends_with("line 8999 of the hook\nfound ***"));
        assert!(output.starts_with("line ") && output.len() <= 64 * 1024);
        assert_eq!(work.state(), before);
        work.assert_no_temporary_file();
        fs::remove_file(work.repo.join(".git/hooks").join(hook)).expect("the hook is there");
    }
    work.hook(
        "commit-msg",
        "cp \"$1\" \"$(git rev-parse --git-dir)/heard\"",
    );
    work.hook("post-commit", "exit 1");
    assert!(is_made(&work.commit("feat: heard")));
    let heard = fs::read_to_string(work.repo.join(".git/heard")).expect("the hook ran");
    assert_eq!(heard, "feat: heard\n");
}

#[test]
fn what_a_hook_changes_is_committed_and_the_index_follows() {
    let work = Work::new();
    write(&work.repo, "src/main.rs", "fn main() { staged() }\n");
    work.git(&["add", "src"]);
    work.write(NOTES, "new\n");
    work.stage(&[NOTES]);
    work.hook(
        "pre-commit",
        &format!("echo formatted >> {NOTES}; git add {NOTES}"),
    );
    let made = work.commit("feat: format");
    let expected = ChangedByHook {
        secrets: Some(SecretsInCommit::default()),
        private: Vec::new(),
        index_is_behind: false,
    };
    assert_eq!(by_the_hook(&made), &expected);
    let committed = work.git(&["show", &format!("HEAD:{NOTES}")]);
    assert_eq!(committed, "new\nformatted\n");
    assert_eq!(work.git(&["status", "--porcelain"]), "M  src/main.rs\n");
    work.assert_no_temporary_file();
}

#[test]
fn a_hook_that_adds_files_outside_loses_nothing_that_was_staged() {
    let work = Work::new();
    work.hook("pre-commit", "git add -A");
    write(&work.repo, "src/main.rs", "fn main() { staged() }\n");
    write(&work.repo, "src/added.rs", "new\n");
    work.git(&["add", "src"]);
    write(&work.repo, "src/unknown.rs", "not staged\n");
    work.write(NOTES, "new\n");
    work.stage(&[NOTES]);
    let made = work.commit("feat: all");
    assert!(matches!(made, CommitOutcome::Committed { files: 4, .. }));
    assert!(!by_the_hook(&made).index_is_behind);
    assert_eq!(work.git(&["status", "--porcelain"]), "");

    let twice = "fn main() { staged_again() }\n";
    write(&work.repo, "src/main.rs", twice);
    work.git(&["add", "src"]);
    write(&work.repo, "src/main.rs", "fn main() { edited() }\n");
    work.write(NOTES, "newer\n");
    work.stage(&[NOTES]);
    let made = work.commit("feat: all again");
    assert!(by_the_hook(&made).index_is_behind);
    assert_eq!(work.git(&["show", ":src/main.rs"]), twice);
    let edited = "fn main() { edited() }\n";
    assert_eq!(work.git(&["show", "HEAD:src/main.rs"]), edited);
    let on_disk = fs::read_to_string(work.repo.join("src/main.rs"));
    assert_eq!(on_disk.expect("the file stays"), edited);
}

#[test]
fn a_private_file_never_gets_in() {
    let work = Work::new();
    let private = |is_in_last_commit| {
        ChangesError::PrivateFiles(vec![PrivateFile {
            path: path(DEV_SECRET),
            is_in_last_commit,
        }])
    };
    work.write(NOTES, "new\n");
    let before = work.state();
    assert_eq!(work.try_stage(&[NOTES, DEV_SECRET]), Err(private(false)));
    assert_eq!(work.state(), before);

    work.stage(&[NOTES]);
    work.git(&["add", "-f", DEV_SECRET]);
    let before = work.state();
    assert_eq!(work.try_commit(), Err(private(false)));
    assert_eq!(work.state(), before);
    work.unstage(&[DEV_SECRET]);
    assert!(is_made(&work.commit("feat: notes")));
    assert_eq!(work.git(&["ls-files", DEV_SECRET]), "");

    work.git(&["add", "-f", DEV_SECRET]);
    work.git(&["commit", "-q", "-m", "test: by another tool"]);
    work.write(NOTES, "newer\n");
    work.stage(&[NOTES]);
    assert_eq!(work.try_commit(), Err(private(true)));
    work.git(&["rm", "-q", "--cached", DEV_SECRET]);
    assert!(is_made(&work.commit("fix: take it out")));
}

#[test]
fn a_secret_is_told_first_and_the_answer_counts_for_that_index() {
    let work = Work::new();
    let with_a_copy = format!("{DEV_FIRST}- name: copy\n  value: {VALUE}\n");
    work.write(DEV, &with_a_copy);
    work.write(NOTES, &format!("one\nuse {VALUE}\n"));
    work.stage(&[DEV, NOTES]);
    let before = work.state();
    let asked = work.commit("feat: copy");
    let CommitOutcome::NeedsAnswer { index, secrets } = asked else {
        panic!("{asked:?}");
    };
    assert_eq!(work.state(), before);
    assert!(!format!("{secrets:?}").contains(VALUE));
    let [in_dev, in_notes] = secrets.found.as_slice() else {
        panic!("{secrets:?}");
    };
    assert_eq!(in_dev.file, path(DEV));
    assert!(matches!(in_dev.place, FindingPlace::Field { .. }));
    assert_eq!(in_notes.file, path(NOTES));
    assert_eq!(in_notes.place, FindingPlace::Line(2));

    work.write(NOTES, &format!("two\nuse {VALUE}\n"));
    work.stage(&[NOTES]);
    let stop = StopSwitch::default();
    let answered = |index| work.session.commit("feat: copy", Some(index), &stop);
    let again = answered(&index);
    let Ok(CommitOutcome::NeedsAnswer { index: newer, .. }) = again else {
        panic!("{again:?}");
    };
    assert_ne!(newer, index);
    assert!(answered(&newer).is_ok_and(|made| is_made(&made)));

    work.hook(
        "pre-commit",
        &format!("echo {VALUE} > pirap/late; git add pirap/late"),
    );
    work.write(NOTES, "three\n");
    work.stage(&[NOTES]);
    let made = work.commit("feat: late");
    let secrets = by_the_hook(&made).secrets.as_ref();
    let [late] = secrets.expect("the commit was searched").found.as_slice() else {
        panic!("{secrets:?}");
    };
    assert_eq!(late.file, path("pirap/late"));
}

#[test]
fn nothing_is_written_without_a_call_that_succeeds() {
    let work = Work::new();
    work.write(DEV, "pirap: 1\nname: other\n");
    work.write(NOTES, VALUE);
    write(&work.repo, "src/main.rs", "fn main() { staged() }\n");
    work.git(&["add", "src"]);
    let git_folder = work.repo.join(".git");
    let before = hashes_below(&git_folder);
    assert_eq!(work.lists().0, Vec::<String>::new());
    for side in [ChangeSide::Staged, ChangeSide::Unstaged] {
        let diff = work.session.diff(&path(DEV), side);
        assert!(diff.is_ok(), "{diff:?}");
    }
    assert_eq!(work.try_commit(), Err(ChangesError::NothingStaged));
    let empty = work.session.commit(" \n", None, &StopSwitch::default());
    assert_eq!(empty, Err(ChangesError::EmptyMessage));
    assert_eq!(hashes_below(&git_folder), before);

    work.stage(&[NOTES]);
    let before = hashes_below(&git_folder);
    let asked = work.try_commit();
    assert!(matches!(asked, Ok(CommitOutcome::NeedsAnswer { .. })));
    assert_eq!(hashes_below(&git_folder), before);
}

#[test]
fn many_files_are_staged_and_unstaged_all_or_none() {
    let work = Work::new();
    let names: Vec<String> = (0..2_000).map(|n| format!("pirap/many/{n}.txt")).collect();
    for name in &names {
        work.write(name, name);
    }
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    let closed = work.repo.join("pirap/many/1500.txt");
    set_mode(&closed, 0);
    let before = work.state();
    let failed = work.try_stage(&names);
    let Err(ChangesError::Failed { output }) = failed else {
        panic!("{failed:?}");
    };
    assert!(output.as_str().contains("1500.txt"), "{output:?}");
    assert_eq!(work.state(), before);
    set_mode(&closed, 0o644);
    work.stage(&names);
    assert_eq!(work.lists().0.len(), 2_000);
    work.unstage(&names);
    assert_eq!(work.index(), before.1);
}

#[test]
fn a_held_index_is_an_error_and_stays_as_it_is() {
    let work = Work::new();
    work.write(NOTES, "new\n");
    work.stage(&[NOTES]);
    work.write(NOTES, "newer\n");
    let before = work.state();
    let lock = work.repo.join(".git/index.lock");
    fs::write(&lock, "").expect("the folder is writable");
    assert_eq!(work.try_stage(&[NOTES]), Err(ChangesError::IndexLocked));
    assert_eq!(work.try_unstage(&[NOTES]), Err(ChangesError::IndexLocked));
    assert_eq!(work.try_commit(), Err(ChangesError::IndexLocked));
    assert!(lock.exists());
    assert_eq!(work.state(), before);
}

fn is_running(process: &str) -> bool {
    let shown = Command::new("ps")
        .args(["-o", "pid=", "-p", process])
        .output()
        .expect("ps runs");
    shown.status.success()
}

#[test]
fn stop_ends_a_long_hook_and_what_it_started() {
    let work = Work::new();
    let started = work.folder.join("started");
    let shown = started.display();
    work.hook(
        "pre-commit",
        &format!(
            "(trap '' TERM; echo > '{shown}.deaf'; while :; do sleep 1; done) &\n\
             echo $! > '{shown}'; sleep 300 & echo $! >> '{shown}'; wait"
        ),
    );
    work.write(NOTES, "new\n");
    work.stage(&[NOTES]);
    let before = work.state();
    let stop = StopSwitch::default();
    thread::scope(|scope| {
        let commit = scope.spawn(|| work.session.commit("test: x", None, &stop));
        let deaf = work.folder.join("started.deaf");
        let children = || fs::read_to_string(&started).unwrap_or_default();
        wait_until("the hook", LONG, || {
            deaf.exists() && children().lines().count() == 2
        });
        assert_eq!(work.try_stage(&[NOTES]), Err(ChangesError::Busy));
        stop.stop();
        let stopped = commit.join().expect("nobody panics");
        assert_eq!(stopped, Err(ChangesError::Stopped));
        for child in children().lines() {
            wait_until("the end of a child", LONG, || !is_running(child));
        }
    });
    assert_eq!(work.state(), before);
    work.assert_no_temporary_file();
}

#[test]
fn a_missing_identity_and_a_failed_signature_are_named() {
    let around = GitSurroundings {
        variables: surroundings().variables.into_iter().take(2).collect(),
        ..surroundings()
    };
    let work = Work::at("", around);
    let key = work.folder.join("key");
    let gpg = work.folder.join("gpg");
    program(&gpg, "echo no such key >&2; exit 2");
    let set = |setting: &str, value: &str| {
        work.git(&["config", setting, value]);
    };
    work.write(NOTES, "new\n");
    work.stage(&[NOTES]);
    let before = work.state();
    set("user.useConfigOnly", "true");
    assert_eq!(work.try_commit(), Err(ChangesError::NoIdentity));
    set("user.name", "Local");
    set("user.email", "local@example.test");
    set("commit.gpgSign", "true");
    set("user.signingKey", text_of(&key));
    set("gpg.program", text_of(&gpg));
    for format in ["openpgp", "ssh"] {
        set("gpg.format", format);
        let failed = work.try_commit();
        let is_named = matches!(failed, Err(ChangesError::SigningFailed { .. }));
        assert!(is_named, "{format}: {failed:?}");
    }
    assert_eq!(work.state(), before);

    let made = Command::new("ssh-keygen")
        .args(["-q", "-t", "ed25519", "-N", "", "-f", text_of(&key)])
        .status();
    assert!(made.expect("ssh-keygen runs").success());
    assert!(is_made(&work.commit("feat: signed")));
    let commit = work.git(&["cat-file", "commit", "HEAD"]);
    assert!(commit.contains("BEGIN SSH SIGNATURE") && commit.contains("Local <local@"));
}

fn real_git() -> PathBuf {
    let path = env::var_os("PATH").unwrap_or_default();
    env::split_paths(&path)
        .map(|folder| folder.join("git"))
        .find(|git| git.is_file())
        .expect("git is installed")
}

#[test]
fn the_git_of_apple_counts_only_with_its_developer_tools() {
    let tools = TestFolder::new("commit-tools");
    let git_of_apple = tools.join("bin/git");
    let ran = tools.join("ran");
    let script = format!(
        "echo > '{}'; exec '{}' \"$@\"",
        ran.display(),
        real_git().display()
    );
    program(&git_of_apple, &script);
    let developer_tools = tools.join("select/xcode-select");
    program(&developer_tools, "echo no tools >&2; exit 2");
    let around = GitSurroundings {
        search_path: SearchPath::Fixed(tools.join("bin").into()),
        git_of_apple,
        developer_tools: developer_tools.clone(),
        ..surroundings()
    };
    let work = Work::at("", around);
    work.write(NOTES, "new\n");
    assert_eq!(work.try_stage(&[NOTES]), Err(ChangesError::GitMissing));
    program(
        &developer_tools,
        &format!("echo '{}'", tools.path().display()),
    );
    assert_eq!(work.try_stage(&[NOTES]), Err(ChangesError::GitMissing));
    assert!(!ran.exists());
    assert_eq!(work.lists().1, [format!("A {NOTES}")]);
    program(&tools.join("usr/bin/git"), "exit 0");
    let prints_the_folder = format!("echo '{}'", tools.path().display());
    program(&developer_tools, &format!("{prints_the_folder}; exit 2"));
    assert_eq!(work.try_stage(&[NOTES]), Err(ChangesError::GitMissing));
    assert!(!ran.exists());
    program(&developer_tools, &prints_the_folder);
    work.stage(&[NOTES]);
    assert!(ran.exists());
}

const FROM_FINDER: &str = "a_start_from_finder_finds_git_and_the_programs_of_a_hook";

#[test]
fn a_start_from_finder_finds_git_and_the_programs_of_a_hook() {
    if child_folder().is_some() {
        let around = GitSurroundings {
            user: UserConfig::default(),
            variables: surroundings().variables,
            ..GitSurroundings::default()
        };
        let work = Work::at("", around);
        work.hook("pre-commit", "only-in-the-shell");
        work.write(NOTES, "new\n");
        work.stage(&[NOTES]);
        assert!(is_made(&work.commit("feat: found")));
        return;
    }
    let tools = TestFolder::new("commit-shell");
    program(&tools.join("bin/only-in-the-shell"), "exit 0");
    let shell = tools.join("shell");
    let bin = tools.join("bin");
    let script = format!(
        "echo welcome; printf 'PATH=/rubbish\\0'; export PATH='{}':/usr/bin:/bin\n\
         eval \"$4\"; echo goodbye",
        bin.display()
    );
    program(&shell, &script);
    let from_finder = |shell: &Path| {
        this_test_in_a_child(FROM_FINDER, tools.path())
            .env("PATH", "/usr/bin:/bin:/usr/sbin:/sbin")
            .env("SHELL", shell)
            .env_remove("TERM")
            .status()
            .expect("a test can start itself")
            .success()
    };
    assert!(from_finder(&shell));
    assert!(!from_finder(Path::new("/usr/bin/false")));
}

#[test]
fn a_shell_that_hangs_or_prints_rubbish_does_not_stop_git() {
    let tools = TestFolder::new("commit-shell");
    let around = |shell: &Path| GitSurroundings {
        search_path: SearchPath::LoginShell(shell.to_owned()),
        ..surroundings()
    };
    let rubbish = tools.join("rubbish");
    program(&rubbish, "head -c 300000 /dev/urandom; exit 3");
    let asked = tools.join("asked");
    let hangs = tools.join("hangs");
    program(&hangs, &format!("echo > '{}'; sleep 300", asked.display()));
    for shell in [&rubbish, &hangs, &tools.join("missing")] {
        let work = Work::at("", around(shell));
        work.write(NOTES, "new\n");
        let started = Instant::now();
        work.stage(&[NOTES]);
        assert!(started.elapsed() < LONG, "{}", shell.display());
        assert!(is_made(&work.commit("feat: anyway")));
    }

    fs::remove_file(&asked).expect("the shell was asked");
    let work = Work::at("", around(&hangs));
    work.write(NOTES, "new\n");
    let stop = StopSwitch::default();
    thread::scope(|scope| {
        let stage = scope.spawn(|| work.session.stage(&[path(NOTES)], &stop));
        wait_until("the shell", LONG, || asked.exists());
        stop.stop();
        let stopped = stage.join().expect("nobody panics");
        assert_eq!(stopped, Err(ChangesError::Stopped));
    });
    fs::remove_file(&asked).expect("the shell was asked");
    program(&hangs, &format!("echo > '{}'", asked.display()));
    work.stage(&[NOTES]);
    assert!(asked.exists(), "a stopped answer is not kept");
}

#[test]
fn a_branch_without_a_commit_and_a_detached_head_take_one() {
    let work = Work::new();
    work.git(&["switch", "-q", "--orphan", "fresh"]);
    work.write(NOTES, "new\n");
    work.write(DEV, DEV_FIRST);
    write(&work.repo, "src/main.rs", "fn main() {}\n");
    work.git(&["add", "src"]);
    work.stage(&[NOTES, DEV]);
    work.unstage(&[DEV]);
    assert_eq!(work.lists().0, [format!("A {NOTES}")]);
    assert!(is_made(&work.commit("feat: first")));
    let committed = work.git(&["ls-tree", "-r", "--name-only", "HEAD"]);
    assert_eq!(committed, format!("{NOTES}\n"));
    assert_eq!(work.git(&["rev-list", "--count", "fresh"]), "1\n");
    let staged = work.git(&["diff", "--cached", "--name-only"]);
    assert_eq!(staged, "src/main.rs\n");

    work.git(&["switch", "-q", "--detach"]);
    work.write(NOTES, "newer\n");
    work.stage(&[NOTES]);
    assert!(is_made(&work.commit("feat: detached")));
    assert_eq!(work.git(&["rev-list", "--count", "HEAD"]), "2\n");
    assert_eq!(work.git(&["rev-list", "--count", "fresh"]), "1\n");
}

#[test]
fn a_linked_worktree_and_a_submodule_have_their_own_commits() {
    let work = Work::new();
    let linked = work.folder.join("linked");
    let add = ["worktree", "add", "-q", "-b", "linked"];
    work.git(&[&add[..], &[text_of(&linked), "main"]].concat());
    let host = work.folder.join("host");
    fs::create_dir(&host).expect("the folder is new");
    git(&host, &["init", "-q", "-b", "main"]);
    let add = ["-c", "protocol.file.allow=always", "submodule", "add", "-q"];
    git(&host, &[&add[..], &[text_of(&work.repo), "part"]].concat());
    let before = work.state();
    for place in [linked, host.join("part")] {
        let app = TestFolder::new("commit-app");
        let session = open_at(&app, &place, surroundings());
        write(&place, NOTES, "from here\n");
        let stop = StopSwitch::default();
        session.stage(&[path(NOTES)], &stop).expect("it is staged");
        let made = session.commit("feat: here", None, &stop);
        assert!(made.is_ok_and(|made| is_made(&made)));
        let shown = git(&place, &["show", "--format=", "--name-only", "HEAD"]);
        assert_eq!(String::from_utf8_lossy(&shown), format!("{NOTES}\n"));
    }
    assert_eq!(work.state(), before);
}

#[test]
fn a_file_name_is_never_an_option_or_a_pattern() {
    let work = Work::new();
    let odd = [
        "pirap/\"quoted\" \\ name",
        "pirap/*",
        "pirap/-rf",
        "pirap/:(top)x",
        "pirap/[ab]?.txt",
        "pirap/new\nline",
        "pirap/ไฟล์",
    ];
    for file in odd {
        work.write(file, "odd\n");
    }
    work.write("pirap/a1.txt", "plain\n");
    for file in odd {
        work.stage(&[file]);
        assert_eq!(work.lists().0, [format!("A {}", path(file))]);
        work.unstage(&[file]);
        assert_eq!(work.lists().0, Vec::<String>::new());
    }
    work.stage(&odd);
    assert!(is_made(&work.commit("-m --no-verify")));
    assert_eq!(work.lists().1, ["A pirap/a1.txt"]);
    let subject = work.git(&["log", "-1", "--format=%s"]);
    assert_eq!(subject, "-m --no-verify\n");

    let blob = work.git(&["hash-object", "-w", "src/main.rs"]);
    let line = [b"100644 ", blob.trim().as_bytes(), b" 0\tpirap/\xff\0"].concat();
    let mut child = Command::new("git")
        .args(["update-index", "-z", "--index-info"])
        .current_dir(&work.repo)
        .stdin(Stdio::piped())
        .spawn()
        .expect("git is installed");
    let mut stdin = child.stdin.take().expect("it is piped");
    stdin.write_all(&line).expect("git reads");
    drop(stdin);
    assert!(child.wait().expect("git ends").success());
    let changes = work.session.changes().expect("the index is readable");
    let staged = changes.expect("there is a repository").staged.files;
    assert_eq!(staged[0].path.as_bytes(), b"pirap/\xff");
    let not_text = [staged[0].path.clone()];
    let unstaged = work.session.unstage(&not_text, &StopSwitch::default());
    assert_eq!(unstaged, Ok(()));
    assert_eq!(work.lists().0, Vec::<String>::new());
}

#[test]
fn an_unfinished_merge_and_its_conflicts_are_refused() {
    let work = Work::new();
    work.git(&["switch", "-q", "-c", "other"]);
    work.write(NOTES, "theirs\n");
    commit_all(&work.repo, "test: theirs");
    work.git(&["switch", "-q", "main"]);
    work.write(NOTES, "ours\n");
    commit_all(&work.repo, "test: ours");
    let merge = Command::new("git")
        .args(["merge", "-q", "other"])
        .envs(surroundings().variables)
        .current_dir(&work.repo)
        .output();
    assert!(!merge.expect("git is installed").status.success());
    let before = work.state();
    let conflicted = Err(ChangesError::Conflicted(paths(&[NOTES])));
    assert_eq!(work.try_stage(&[NOTES]), conflicted);
    assert_eq!(work.try_unstage(&[NOTES]), conflicted);
    let merging = Err(ChangesError::OperationInProgress(Operation::Merge));
    assert_eq!(work.try_commit(), merging);
    assert_eq!(work.state(), before);
    work.git(&["add", NOTES]);
    assert_eq!(work.try_commit(), merging);
}

#[test]
fn a_rename_across_the_border_counts_as_its_half_inside() {
    let work = Work::new();
    write(&work.repo, "src/long.txt", &"a long line\n".repeat(9));
    commit_all(&work.repo, "test: files");
    work.git(&["mv", "src/long.txt", "pirap/long.txt"]);
    assert_eq!(work.lists().0, ["A pirap/long.txt"]);
    assert!(is_made(&work.commit("feat: half")));
    let shown = work.git(&["show", "--format=", "--name-status", "HEAD"]);
    assert_eq!(shown, "A\tpirap/long.txt\n");
    let left = work.git(&["diff", "--cached", "--name-status"]);
    assert_eq!(left, "D\tsrc/long.txt\n");
}

#[test]
fn a_repository_hidden_in_a_clone_is_not_used() {
    for prefix in ["shop/", ""] {
        let folder = TestFolder::new("commit-hidden");
        let author = folder.join("author");
        fs::create_dir(&author).expect("the folder is new");
        git(&author, &["init", "-q", "-b", "main"]);
        let marker = folder.join("ran");
        let runs = format!("echo > '{}'", marker.display());
        let put = |file: &str, text: &str| write(&author, &format!("{prefix}{file}"), text);
        put("HEAD", "ref: refs/heads/main\n");
        put("objects/x/k", "");
        put("refs/x/k", "");
        put(
            "config",
            &format!(
                "[core]\n\tbare = false\n\tworktree = .\n\thooksPath = own-hooks\n\
                 \tfsmonitor = \"{runs}\"\n[filter \"own\"]\n\tclean = \"{runs}; cat\"\n"
            ),
        );
        put(".gitattributes", "pirap/** filter=own\n");
        put(DEV, DEV_FIRST);
        program(&author.join(prefix).join("own-hooks/pre-commit"), &runs);
        git(&author, &["add", "-A", "-f"]);
        git(&author, &["commit", "-q", "-m", "test: hide a repository"]);
        let clone = folder.join("clone");
        git(
            folder.path(),
            &["clone", "-q", text_of(&author), text_of(&clone)],
        );

        let app = TestFolder::new("commit-app");
        let session = open_at(&app, &clone.join(prefix), surroundings());
        write(&clone, &format!("{prefix}{NOTES}"), "new\n");
        write(&clone, &format!("{prefix}{DEV}"), "pirap: 1\nname: x\n");
        let changes = session.changes().expect("the clone is readable");
        let changes = changes.expect("the clone is a repository");
        assert!(changes.last_commit.is_some(), "the outer one is read");
        let branches = session.branch_panel().expect("the branches are readable");
        assert!(format!("{branches:?}").contains("main"));
        let stop = StopSwitch::default();
        let files = paths(&[DEV, NOTES]);
        assert_eq!(session.stage(&files, &stop), Ok(()));
        assert_eq!(session.unstage(&files, &stop), Ok(()));
        assert_eq!(session.stage(&files, &stop), Ok(()));
        let made = session.commit("feat: here", None, &stop);
        assert!(made.is_ok_and(|made| is_made(&made)));
        assert!(!marker.exists(), "a program of the author ran");
        let shown = git(&clone, &["show", "--format=", "--name-only", "HEAD", "--"]);
        let expected = format!("{prefix}{DEV}\n{prefix}{NOTES}\n");
        assert_eq!(String::from_utf8_lossy(&shown), expected);
        assert!(!clone.join(prefix).join("index").exists());
    }
}

#[test]
fn a_hook_works_in_a_new_repository_without_the_index_of_the_commit() {
    let work = Work::new();
    let other = work.folder.join("other-repo");
    work.hook(
        "pre-commit",
        &format!(
            "env > \"$(git rev-parse --git-dir)/seen\"\nunset GIT_INDEX_FILE\n\
             git init -q '{0}' && cd '{0}' && echo x > theirs && git add theirs &&\n\
             git commit -q -m 'test: theirs'",
            other.display()
        ),
    );
    work.write(NOTES, "new\n");
    work.stage(&[NOTES]);
    assert!(is_made(&work.commit("feat: ours")));
    let shown = work.git(&["show", "--format=%s", "--name-only", "HEAD"]);
    assert_eq!(shown, format!("feat: ours\n\n{NOTES}\n"));
    let theirs = git(&other, &["show", "--format=%s", "--name-only", "HEAD"]);
    assert_eq!(String::from_utf8_lossy(&theirs), "test: theirs\n\ntheirs\n");
    let seen = fs::read_to_string(work.repo.join(".git/seen")).expect("the hook ran");
    let is_set = |name: &str| seen.lines().any(|line| line.starts_with(name));
    assert!(is_set("GIT_INDEX_FILE="));
    assert!(!is_set("GIT_DIR=") && !is_set("GIT_WORK_TREE="));
}

fn in_a_linked_worktree(work: Work) -> Work {
    let linked = work.folder.join("linked");
    work.git(&[
        "worktree",
        "add",
        "-q",
        "-b",
        "linked",
        linked.to_str().expect("a temp folder is text"),
    ]);
    let app = TestFolder::new("commit-app");
    let session = open_at(&app, &linked, surroundings());
    Work {
        repo: linked,
        session,
        app,
        ..work
    }
}

#[test]
fn a_hook_never_harms_another_repository() {
    for (hook, is_linked) in [
        ("pre-commit", false),
        ("post-commit", false),
        ("pre-commit", true),
        ("post-commit", true),
    ] {
        let choices: &[bool] = if is_linked { &[true] } else { &[false, true] };
        for &drops_the_index in choices {
            let place = format!("{hook}, linked {is_linked}, unset {drops_the_index}");
            let main = Work::new();
            let of_git = main.repo.join(".git");
            let hooks = of_git.join("hooks");
            let work = if is_linked {
                in_a_linked_worktree(main)
            } else {
                main
            };
            let other = work.folder.join("other-repo");
            git(
                work.folder.path(),
                &["clone", "-q", text_of(&work.repo), text_of(&other)],
            );
            let unset = match (drops_the_index, is_linked) {
                (true, false) => "unset GIT_INDEX_FILE;",
                (true, true) => "unset $(git rev-parse --local-env-vars);",
                (false, _) => "",
            };
            let script = format!(
                "[ -n \"$AGAIN\" ] && exit 1; export AGAIN=1; {unset}\n\
                 cd '{}' && echo x > theirs && git add theirs && \
                 git commit -q -m 'test: theirs'",
                other.display()
            );
            program(&hooks.join(hook), &script);
            let look = || {
                let of = |arguments: &[&str]| {
                    String::from_utf8_lossy(&git(&other, arguments)).into_owned()
                };
                let log = of(&["log", "--format=%s", "--name-status", "HEAD"]);
                let index = fs::read(other.join(".git/index")).expect("there is an index");
                (log, index, names_in(&other.join(".git")))
            };
            let before = look();
            work.write(NOTES, "new\n");
            work.stage(&[NOTES]);
            let told = work.try_commit();
            let after = look();
            if drops_the_index {
                assert!(told.is_ok_and(|made| is_made(&made)), "{place}");
                let theirs = format!("test: theirs\n\nA\ttheirs\n{}", before.0);
                assert_eq!(after.0, theirs, "{place}");
            } else {
                assert!(after == before, "{place}: {}", after.0);
                match (hook, told) {
                    ("post-commit", Ok(made)) => assert!(is_made(&made), "{place}"),
                    ("pre-commit", Err(ChangesError::HookRefused { output, .. })) => {
                        assert!(output.as_str().contains("index.lock"), "{output:?}");
                    }
                    (_, told) => panic!("{place}: {told:?}"),
                }
            }
            let of_the_worktree = of_git.join("worktrees/linked");
            let folder = if is_linked {
                of_the_worktree
            } else {
                of_git.clone()
            };
            let left = names_in(&folder).into_iter();
            let left = left.filter(|name| name.starts_with("pirap-commit-"));
            assert_eq!(left.count(), 0, "{place}");
        }
    }
}

struct Teammate {
    shared: PathBuf,
}

impl Teammate {
    fn who_pushed_first(work: &Work) -> Self {
        Self::who_pushed(work, &[("pirap/teammate.txt", "x\n")])
    }

    fn who_pushed(work: &Work, files: &[(&str, &str)]) -> Self {
        let shared = work.folder.join("shared.git");
        let theirs = work.folder.join("teammate");
        let folder = work.folder.path();
        git(
            folder,
            &["init", "-q", "--bare", "-b", "main", text_of(&shared)],
        );
        work.git(&["remote", "add", "origin", text_of(&shared)]);
        work.git(&["push", "-q", "-u", "origin", "main"]);
        git(folder, &["clone", "-q", text_of(&shared), text_of(&theirs)]);
        for (file, text) in files {
            write(&theirs, file, text);
        }
        commit_all(&theirs, "test: teammate");
        let author = "--author=Teammate <teammate@example.test>";
        git(&theirs, &["commit", "-q", "--amend", "--no-edit", author]);
        git(&theirs, &["push", "-q"]);
        Self { shared }
    }
}

const PULL_AND_PUSH: &str = "git pull -q --rebase && git push -q";

#[test]
fn a_hook_that_rebases_our_commit_leaves_the_index_as_git_does() {
    for (unset, has_a_reflog) in [("unset GIT_INDEX_FILE\n", true), ("", true), ("", false)] {
        let work = Work::new();
        let teammate = Teammate::who_pushed_first(&work);
        if !has_a_reflog {
            work.git(&["config", "core.logAllRefUpdates", "false"]);
            fs::remove_dir_all(work.repo.join(".git/logs")).expect("there is a reflog");
        }
        work.hook("post-commit", &format!("{unset}{PULL_AND_PUSH}"));
        work.write(NOTES, "new\n");
        work.stage(&[NOTES]);
        let told = work.try_commit();
        let Err(ChangesError::HeadMoved { commit, .. }) = told else {
            panic!("{told:?}");
        };
        let named = work.git(&["show", "-s", "--format=%s", commit.as_str()]);
        assert_eq!(named, "test: try it\n");
        let log = "test: try it\ntest: teammate\ntest: first\n";
        assert_eq!(work.git(&["log", "--format=%s"]), log);
        let shared = git(&teammate.shared, &["log", "--format=%s"]);
        assert_eq!(String::from_utf8_lossy(&shared), log);
        assert_eq!(work.git(&["status", "--porcelain"]), "", "{unset:?}");

        work.hook("post-commit", "");
        work.write("pirap/next.txt", "next\n");
        work.stage(&["pirap/next.txt"]);
        assert!(is_made(&work.commit("feat: next")));
        let shown = work.git(&["show", "--format=", "--name-status", "HEAD"]);
        assert_eq!(shown, "A\tpirap/next.txt\n");
    }
}

#[test]
fn a_stop_during_a_rebase_of_a_hook_does_not_take_the_commit_of_another() {
    let work = Work::new();
    let _teammate = Teammate::who_pushed_first(&work);
    let started = work.folder.join("started");
    work.hook(
        "pre-commit",
        &format!("echo formatted >> {NOTES}; git add {NOTES}"),
    );
    work.hook(
        "post-commit",
        &format!("{PULL_AND_PUSH}; echo > '{}'; sleep 100", started.display()),
    );
    work.write(NOTES, "new\n");
    work.stage(&[NOTES]);
    let stop = StopSwitch::default();
    let told = thread::scope(|scope| {
        let commit = scope.spawn(|| work.session.commit("test: try it", None, &stop));
        wait_until("the hook", LONG, || started.exists());
        stop.stop();
        commit.join().expect("nobody panics")
    });
    let Err(ChangesError::HeadMoved { commit, .. }) = told else {
        panic!("{told:?}");
    };
    let named = work.git(&["show", "-s", "--format=%s", commit.as_str()]);
    assert_eq!(named, "test: try it\n");
    assert_eq!(work.git(&["status", "--porcelain"]), "");
}

#[test]
fn a_commit_of_many_files_still_tells_what_a_hook_added() {
    let work = Work::new();
    let new_file =
        |number| format!("pirap/collections/shop/requests/get-user-by-id-{number:05}.yaml");
    let files: Vec<String> = (0..1_200).map(new_file).collect();
    for file in &files {
        work.write(file, "x: 1\n");
    }
    let files: Vec<&str> = files.iter().map(String::as_str).collect();
    work.stage(&files);
    work.hook("pre-commit", &format!("git add -f {DEV_SECRET}"));
    let made = work.commit("feat: many");
    let private = &by_the_hook(&made).private;
    assert_eq!(private.len(), 1);
    assert_eq!(private[0].path, path(DEV_SECRET));
}

#[test]
fn the_index_takes_a_conflict_or_a_sparse_folder_that_a_hook_left() {
    for is_sparse in [false, true] {
        let work = Work::new();
        write(&work.repo, "hidden/deep/a.txt", "a\n");
        work.write(NOTES, "base\n");
        commit_all(&work.repo, "test: base");
        let theirs = if is_sparse {
            ("hidden/deep/a.txt", "theirs\n")
        } else {
            (NOTES, "theirs\n")
        };
        Teammate::who_pushed(&work, &[("pirap/teammate.txt", "x\n"), theirs]);
        if is_sparse {
            let cone = ["sparse-checkout", "set", "--cone", "--sparse-index"];
            work.git(&[&cone[..], &["pirap", "src", "other"]].concat());
        }
        work.hook("post-commit", "git pull -q --rebase");
        work.write(NOTES, "ours\n");
        work.stage(&[NOTES]);
        let told = work.try_commit();
        let Err(ChangesError::HeadMoved {
            index_is_behind, ..
        }) = told
        else {
            panic!("{told:?}");
        };
        assert!(!index_is_behind);
        let status = work.git(&["status", "--porcelain"]);
        let expected = if is_sparse {
            String::new()
        } else {
            format!("UU {NOTES}\n")
        };
        assert_eq!(status, expected);
    }
}

#[test]
fn an_index_that_cannot_follow_a_hook_is_told() {
    let work = Work::new();
    work.hook(
        "post-commit",
        "echo 2 > VERSION; git add VERSION; echo x > .git/index.lock",
    );
    work.write(NOTES, "new\n");
    work.stage(&[NOTES]);
    let expected = ChangedByHook {
        secrets: Some(SecretsInCommit::default()),
        private: Vec::new(),
        index_is_behind: true,
    };
    assert_eq!(by_the_hook(&work.commit("feat: ours")), &expected);
    fs::remove_file(work.repo.join(".git/index.lock")).expect("the hook made it");

    write(&work.repo, "src/main.rs", "fn main() { staged() }\n");
    work.git(&["add", "src"]);
    work.hook(
        "post-commit",
        "id=$(git rev-parse HEAD:.gitignore)\n\
         printf \"100644 $id 1\\tpirap/both\\n100644 $id 2\\tpirap/both\\n\" |\n\
         git update-index --index-info",
    );
    work.write(NOTES, "newer\n");
    work.stage(&[NOTES]);
    assert_eq!(by_the_hook(&work.commit("feat: ours")), &expected);
    let staged = work.git(&["diff", "--cached", "--name-only"]);
    assert_eq!(staged, "src/main.rs\n");

    let work = Work::new();
    Teammate::who_pushed_first(&work);
    work.hook(
        "post-commit",
        "git pull -q --rebase; echo x > .git/index.lock",
    );
    work.write(NOTES, "new\n");
    work.stage(&[NOTES]);
    let told = work.try_commit();
    let is_told = matches!(
        told,
        Err(ChangesError::HeadMoved {
            index_is_behind: true,
            ..
        })
    );
    assert!(is_told, "{told:?}");
}

#[test]
fn what_another_stages_while_a_hook_runs_stays_staged_too() {
    let work = Work::new();
    work.hook(
        "post-commit",
        "echo 2 > VERSION; git add VERSION\n\
         unset GIT_INDEX_FILE; echo x > zz.txt; git add zz.txt",
    );
    work.write(NOTES, "new\n");
    work.stage(&[NOTES]);
    assert!(is_made(&work.commit("feat: ours")));
    let status = work.git(&["status", "--porcelain"]);
    assert_eq!(status, "A  VERSION\nA  zz.txt\n");
}

fn stopped_at(work: &Work, ready: &Path) -> Result<CommitOutcome, ChangesError> {
    let stop = StopSwitch::default();
    thread::scope(|scope| {
        let commit = scope.spawn(|| work.session.commit("test: try it", None, &stop));
        wait_until("the hook", LONG, || ready.exists());
        stop.stop();
        commit.join().expect("nobody panics")
    })
}

#[test]
fn a_stop_before_our_commit_does_not_tell_the_commit_of_a_hook() {
    let work = Work::new();
    let ready = work.folder.join("ready");
    work.hook(
        "pre-commit",
        &format!(
            "[ -n \"$AGAIN\" ] && exit 0; export AGAIN=1; git commit -q -m 'test: by the hook'\n\
             echo > '{}'; sleep 100",
            ready.display()
        ),
    );
    work.write(NOTES, "new\n");
    work.stage(&[NOTES]);
    assert_eq!(stopped_at(&work, &ready), Err(ChangesError::Stopped));
    assert_eq!(work.git(&["status", "--porcelain"]), "");
}

#[test]
fn other_steps_of_a_hook_do_not_hide_our_commit() {
    for steps in [
        "git stash push -q --keep-index; git stash drop -q",
        "git commit -q -m 'test: by the hook'; git reset -q --soft HEAD~1",
    ] {
        let work = Work::new();
        let ready = work.folder.join("ready");
        work.hook(
            "pre-commit",
            &format!(
                "[ -n \"$AGAIN\" ] && exit 0; export AGAIN=1; {steps}\n\
                 echo formatted >> {NOTES}; git add {NOTES}"
            ),
        );
        work.hook(
            "post-commit",
            &format!(
                "[ -n \"$AGAIN\" ] && exit 0; echo > '{}'; sleep 100",
                ready.display()
            ),
        );
        work.write(NOTES, "new\n");
        work.stage(&[NOTES]);
        let made = stopped_at(&work, &ready).expect("the commit was made");
        assert!(!by_the_hook(&made).index_is_behind);
        assert_eq!(
            work.git(&["log", "--format=%s"]),
            "test: try it\ntest: first\n"
        );
    }
}

#[test]
fn a_stop_after_a_hook_amended_our_commit_tells_the_amended_one() {
    let work = Work::new();
    let ready = work.folder.join("ready");
    work.hook(
        "post-commit",
        &format!(
            "[ -n \"$AGAIN\" ] && exit 0; export AGAIN=1; echo more >> {NOTES}; git add {NOTES}\n\
             git commit -q --amend --no-edit; echo > '{}'; sleep 100",
            ready.display()
        ),
    );
    work.write(NOTES, "new\n");
    work.stage(&[NOTES]);
    let made = stopped_at(&work, &ready).expect("the commit was made");
    let CommitOutcome::Committed { commit, .. } = &made else {
        panic!("{made:?}");
    };
    assert_eq!(work.git(&["rev-parse", "HEAD"]).trim(), commit.as_str());
    assert!(!by_the_hook(&made).index_is_behind);
}

#[test]
fn an_amended_commit_is_told_without_a_reflog() {
    let work = Work::new();
    work.git(&["config", "core.logAllRefUpdates", "false"]);
    fs::remove_dir_all(work.repo.join(".git/logs")).expect("there is a reflog");
    work.hook(
        "post-commit",
        "[ -n \"$AGAIN\" ] && exit 0; export AGAIN=1; git commit -q --amend -m 'feat: amended'",
    );
    work.write(NOTES, "new\n");
    work.stage(&[NOTES]);
    let made = work.commit("feat: ours");
    let CommitOutcome::Committed { commit, .. } = &made else {
        panic!("{made:?}");
    };
    assert_eq!(work.git(&["rev-parse", "HEAD"]).trim(), commit.as_str());
}

#[test]
fn a_commit_that_a_hook_made_before_ours_is_not_taken_for_ours() {
    let work = Work::new();
    work.hook(
        "pre-commit",
        "[ -n \"$AGAIN\" ] && exit 0; export AGAIN=1; git commit -q -m 'test: by the hook'",
    );
    work.write(NOTES, "new\n");
    work.stage(&[NOTES]);
    let told = work.try_commit();
    assert_eq!(told, Err(ChangesError::NothingStaged));
    let log = work.git(&["log", "--format=%s"]);
    assert_eq!(log, "test: by the hook\ntest: first\n");

    work.hook(
        "pre-commit",
        "[ -n \"$AGAIN\" ] && exit 0; export AGAIN=1; echo 2 > VERSION; git add VERSION\n\
         git commit -m 'test: bump' -- VERSION",
    );
    work.write(NOTES, "newer\n");
    work.stage(&[NOTES]);
    let told = work.try_commit();
    let is_a_failure = matches!(told, Err(ChangesError::Failed { .. }));
    assert!(is_a_failure, "{told:?}");
    let status = work.git(&["status", "--porcelain"]);
    assert_eq!(status, format!("M  {NOTES}\n"));
}

#[test]
fn what_a_hook_stages_after_the_commit_stays_staged() {
    let work = Work::new();
    work.hook("post-commit", "echo 2 > VERSION; git add VERSION");
    write(&work.repo, "src/main.rs", "fn main() { staged() }\n");
    work.git(&["add", "src"]);
    work.write(NOTES, "new\n");
    work.stage(&[NOTES]);
    let made = work.commit("feat: ours");
    assert!(is_made(&made), "{made:?}");
    let status = work.git(&["status", "--porcelain"]);
    assert_eq!(status, "A  VERSION\nM  src/main.rs\n");
}

#[test]
fn git_writes_only_to_the_repository_that_was_checked() {
    let tools = TestFolder::new("commit-tools");
    let around = |variables: &[(&str, &str)]| {
        let mut around = surroundings();
        let more = variables
            .iter()
            .map(|(name, value)| (name.into(), value.into()));
        around.variables.extend(more);
        around
    };
    let of_somebody_else = [("GIT_TEST_ASSUME_DIFFERENT_OWNER", "1")];
    let work = Work::at("", around(&of_somebody_else));
    work.write(NOTES, "new\n");
    let refused = work.try_stage(&[NOTES]);
    let Err(ChangesError::Failed { output }) = refused else {
        panic!("{refused:?}");
    };
    assert!(output.as_str().contains("dubious ownership"), "{output:?}");

    let ran = tools.join("ran");
    let script = format!(
        "if [ \"$1\" = rev-parse ]; then echo '{}'; else echo > '{}'; fi",
        tools.path().display(),
        ran.display()
    );
    program(&tools.join("bin/git"), &script);
    let work = Work::at(
        "",
        GitSurroundings {
            search_path: SearchPath::Fixed(tools.join("bin").into()),
            ..surroundings()
        },
    );
    work.write(NOTES, "new\n");
    work.git(&["add", NOTES]);
    let is_refused = |error| matches!(error, ChangesError::Git(_));
    assert!(work.try_stage(&[NOTES]).is_err_and(is_refused));
    assert!(work.try_unstage(&[NOTES]).is_err_and(is_refused));
    assert!(work.try_commit().is_err_and(is_refused));
    assert!(!ran.exists());
}

fn as_another_tool(repo: &Path) -> String {
    format!(
        "cd '{}'; unset GIT_INDEX_FILE\n\
         export GIT_AUTHOR_NAME=o GIT_AUTHOR_EMAIL=o@example.test\n\
         export GIT_COMMITTER_NAME=o GIT_COMMITTER_EMAIL=o@example.test",
        repo.display()
    )
}

fn at_a_shell(shell: &Path) -> GitSurroundings {
    program(shell, "exit 0");
    GitSurroundings {
        search_path: SearchPath::LoginShell(shell.to_owned()),
        ..surroundings()
    }
}

#[test]
fn a_commit_of_another_tool_while_the_shell_starts_is_kept() {
    let tools = TestFolder::new("commit-shell");
    let shell = tools.join("shell");
    let work = Work::at("", at_a_shell(&shell));
    work.write(NOTES, "new\n");
    work.git(&["add", NOTES]);
    let other = as_another_tool(&work.repo);
    let commit = "echo theirs > src/main.rs; git commit -q -m 'test: theirs' -- src/main.rs";
    program(&shell, &format!("{other}\n{commit}"));
    assert!(is_made(&work.commit("feat: ours")));
    let log = work.git(&["log", "-2", "--name-only", "--format=%s"]);
    assert_eq!(
        log,
        format!("feat: ours\n\n{NOTES}\ntest: theirs\n\nsrc/main.rs\n")
    );
    assert_eq!(work.git(&["show", "HEAD:src/main.rs"]), "theirs\n");
    assert_eq!(work.git(&["status", "--porcelain"]), "");
}

#[test]
fn a_branch_switch_while_the_shell_starts_stops_the_commit() {
    for start in ["main", "main~0"] {
        let tools = TestFolder::new("commit-shell");
        let shell = tools.join("shell");
        let work = Work::at("", at_a_shell(&shell));
        work.git(&["switch", "-q", "-c", "other", start]);
        if start == "main" {
            write(&work.repo, "src/only-there.rs", "x\n");
            commit_all(&work.repo, "test: other");
        }
        work.git(&["switch", "-q", "main"]);
        work.write(NOTES, "new\n");
        work.git(&["add", NOTES]);
        let before = work.git(&["rev-parse", "main", "other"]);
        let other = as_another_tool(&work.repo);
        program(&shell, &format!("{other}\ngit switch -q other"));
        assert_eq!(work.try_commit(), Err(ChangesError::IndexMoved));
        assert_eq!(work.git(&["rev-parse", "main", "other"]), before);
        assert_eq!(work.lists().0, [format!("A {NOTES}")]);
        assert!(!work.repo.join(".git/index.lock").exists());
    }
}

fn git_that_first(tools: &TestFolder, script: &str) -> GitSurroundings {
    let real = real_git();
    let wrapped = format!(
        "case \" $* \" in *' commit --file=- '*) ({script});; esac\nexec '{}' \"$@\"",
        real.display()
    );
    program(&tools.join("bin/git"), &wrapped);
    let mut path = OsString::from(tools.join("bin"));
    path.push(":");
    path.push(env::var_os("PATH").unwrap_or_default());
    GitSurroundings {
        search_path: SearchPath::Fixed(path),
        ..surroundings()
    }
}

#[test]
fn no_other_git_can_commit_or_switch_between_the_check_and_the_commit() {
    let tools = TestFolder::new("commit-tools");
    let real = real_git();
    let script = format!(
        "unset GIT_INDEX_FILE; echo theirs > theirs.txt; '{0}' add theirs.txt; \
         '{0}' commit -q -m theirs -- theirs.txt; '{0}' switch -q elsewhere",
        real.display()
    );
    let work = Work::at("", git_that_first(&tools, &script));
    work.git(&["branch", "elsewhere"]);
    work.write(NOTES, "new\n");
    work.stage(&[NOTES]);
    assert!(is_made(&work.commit("feat: ours")));
    let log = work.git(&["log", "--name-only", "--format=%s", "-1"]);
    assert_eq!(log, format!("feat: ours\n\n{NOTES}\n"));
    assert_eq!(work.git(&["rev-list", "--count", "main"]), "2\n");
    assert_eq!(work.git(&["rev-list", "--count", "elsewhere"]), "1\n");
    assert_eq!(work.git(&["status", "--porcelain"]), "?? theirs.txt\n");
}

#[test]
fn a_head_that_moved_without_a_lock_is_told_with_the_commit() {
    for (script, log) in [
        (
            "git update-ref HEAD \
             \"$(git commit-tree -m theirs -p HEAD 'HEAD^{tree}' < /dev/null)\"",
            "test: try it\ntheirs\ntest: first\n",
        ),
        ("git switch -q -c moved", "test: try it\ntest: first\n"),
    ] {
        let tools = TestFolder::new("commit-tools");
        let real = real_git();
        let of_git = real.parent().expect("a program is in a folder");
        let script = format!(
            "unset GIT_INDEX_FILE GIT_TRACE2_EVENT; PATH='{}':$PATH; {script}",
            of_git.display()
        );
        let work = Work::at("", git_that_first(&tools, &script));
        work.write(NOTES, "new\n");
        work.stage(&[NOTES]);
        let told = work.try_commit();
        let Err(ChangesError::HeadMoved { commit, .. }) = told else {
            panic!("{told:?}");
        };
        assert_eq!(work.git(&["rev-parse", "HEAD"]).trim(), commit.as_str());
        assert_eq!(work.git(&["log", "--format=%s"]), log);
        assert!(!work.repo.join(".git/index.lock").exists());
    }
}

#[test]
fn a_lock_of_a_pirap_that_is_gone_does_not_stay() {
    let work = Work::new();
    work.write(NOTES, "new\n");
    let lock = work.repo.join(".git/index.lock");
    work.hook("pre-commit", "cp .git/index.lock .git/seen");
    work.stage(&[NOTES]);
    assert!(is_made(&work.commit("feat: ours")));
    fs::copy(work.repo.join(".git/seen"), &lock).expect("the lock was there");
    let held = fs::File::open(&lock).expect("it was just made");
    held.lock().expect("nobody else holds it");
    work.write(NOTES, "newer\n");
    assert_eq!(work.try_stage(&[NOTES]), Err(ChangesError::IndexLocked));
    drop(held);
    work.stage(&[NOTES]);
    assert!(!lock.exists());
}

#[test]
fn a_file_that_became_a_folder_above_the_documents_goes_with_them() {
    for (prefix, old) in [
        ("", "pirap"),
        ("services/shop/", "services"),
        ("services/shop/", "services/shop"),
        ("services/shop/", "services/shop/pirap"),
    ] {
        let work = Work::at(prefix, surroundings());
        work.git(&["rm", "-q", "-r", "--cached", "."]);
        let blob = work.git(&["hash-object", "-w", "src/main.rs"]);
        let entry = format!("100644,{},{old}", blob.trim());
        work.git(&["update-index", "--add", "--cacheinfo", &entry]);
        work.git(&["commit", "-q", "-m", "test: a file"]);
        write(&work.repo, "src/outside.rs", "x\n");
        work.git(&["add", "src/outside.rs"]);
        work.stage(&[DEV]);
        let made = work.commit("feat: a folder now");
        assert!(
            matches!(made, CommitOutcome::Committed { files: 2, .. }),
            "{made:?}"
        );
        let shown = work.git(&["show", "--no-renames", "--format=", "--name-status"]);
        assert_eq!(shown, format!("D\t{old}\nA\t{prefix}{DEV}\n"));
        let left = work.git(&["diff", "--cached", "--name-status"]);
        assert_eq!(left, "A\tsrc/outside.rs\n");
    }
}

#[test]
fn a_file_removed_by_another_tool_stays_out_when_nothing_takes_its_place() {
    let work = Work::new();
    work.git(&["rm", "-q", "-r", "--cached", "pirap"]);
    let blob = work.git(&["hash-object", "-w", "src/main.rs"]);
    let entry = format!("100644,{},pirap", blob.trim());
    work.git(&["update-index", "--add", "--cacheinfo", &entry]);
    work.git(&["commit", "-q", "-m", "test: a file"]);
    work.git(&["update-index", "--force-remove", "pirap"]);
    write(&work.repo, ".gitignore", "/target\n");
    work.stage(&[".gitignore"]);
    assert!(is_made(&work.commit("chore: ignore")));
    let shown = work.git(&["show", "--format=", "--name-only", "HEAD"]);
    assert_eq!(shown, ".gitignore\n");
    let left = work.git(&["diff", "--cached", "--name-status"]);
    assert_eq!(left, "D\tpirap\n");
}

#[test]
fn a_folder_that_a_sparse_index_does_not_list_stays_out() {
    let work = Work::new();
    let versions = ["1\n", "2\n"];
    for (number, text) in versions.into_iter().enumerate() {
        write(&work.repo, "deep/a/x.txt", text);
        write(&work.repo, &format!("deep/b/{number}.txt"), text);
        commit_all(&work.repo, "test: deep");
    }
    let sparse = [
        "sparse-checkout",
        "set",
        "--cone",
        "--sparse-index",
        "pirap",
    ];
    work.git(&sparse);
    work.git(&["reset", "-q", "--soft", "HEAD~1"]);
    let listed = work.git(&["ls-files", "--sparse"]);
    assert!(listed.lines().any(|line| line == "deep/"), "{listed}");
    let before = work.git(&["diff", "--cached", "--name-status"]);
    assert_eq!(before, "M\tdeep/a/x.txt\nA\tdeep/b/1.txt\n");
    work.write(NOTES, "new\n");
    work.stage(&[NOTES]);
    let changes = work.session.changes().expect("it is readable");
    assert_eq!(changes.expect("there is one").staged_outside, 2);
    assert!(is_made(&work.commit("feat: notes")));
    let shown = work.git(&["show", "--format=", "--name-only", "HEAD"]);
    assert_eq!(shown, format!("{NOTES}\n"));
    assert_eq!(work.git(&["diff", "--cached", "--name-status"]), before);
}

#[test]
fn a_stop_after_the_commit_was_made_tells_the_commit() {
    let work = Work::new();
    work.write(NOTES, "new\n");
    work.stage(&[NOTES]);
    let started = work.folder.join("started");
    let change = format!("echo formatted >> {NOTES}; git add {NOTES}");
    work.hook("pre-commit", &change);
    let wait = format!("echo > '{}'; sleep 100", started.display());
    work.hook("post-commit", &wait);
    let stop = StopSwitch::default();
    let made = thread::scope(|scope| {
        let commit = scope.spawn(|| work.session.commit("feat: x", None, &stop));
        wait_until("the hook", LONG, || started.exists());
        stop.stop();
        commit.join().expect("nobody panics")
    });
    let made = made.expect("the commit was made");
    assert!(!by_the_hook(&made).index_is_behind);
    assert_eq!(
        work.git(&["show", &format!("HEAD:{NOTES}")]),
        "new\nformatted\n"
    );
    assert_eq!(work.git(&["status", "--porcelain"]), "");
}

#[test]
fn a_hook_that_commits_after_the_commit_leaves_ours_found() {
    a_hook_commits_after_the_commit(Work::new());
}

#[test]
fn a_slow_look_lets_a_hook_commit_after_the_commit() {
    a_hook_commits_after_the_commit(Work::at("", looking_every(SLOW_LOOK)));
}

fn a_hook_commits_after_the_commit(work: Work) {
    work.write(NOTES, "new\n");
    work.stage(&[NOTES]);
    work.hook(
        "post-commit",
        "[ -n \"$AGAIN\" ] && exit 0; export AGAIN=1; unset GIT_INDEX_FILE\n\
         echo 2 > VERSION; git add VERSION; git commit -q -m 'test: bump' -- VERSION",
    );
    let made = work.commit("feat: ours");
    let CommitOutcome::Committed { commit, .. } = &made else {
        panic!("{made:?}");
    };
    assert!(is_made(&made), "{made:?}");
    assert_eq!(work.git(&["rev-parse", "HEAD~1"]).trim(), commit.as_str());
    let log = work.git(&["log", "-2", "--name-only", "--format=%s"]);
    assert_eq!(
        log,
        format!("test: bump\n\nVERSION\nfeat: ours\n\n{NOTES}\n")
    );
    assert_eq!(work.git(&["status", "--porcelain"]), "");
}

#[test]
fn an_edit_in_the_moment_of_the_last_index_write_is_not_lost() {
    let work = Work::new();
    work.git(&["config", "core.trustctime", "false"]);
    work.write(NOTES, "one\n");
    let index = work.repo.join(".git/index");
    let notes = work.repo.join(NOTES);
    let moment = std::time::SystemTime::now() - Duration::from_secs(3600);
    let set_time = |file: &Path| {
        let file = fs::File::options().write(true).open(file);
        let set = file.and_then(|file| file.set_modified(moment));
        set.expect("the file is ours");
    };
    set_time(&notes);
    work.stage(&[NOTES]);
    fs::write(&notes, "two\n").expect("the file is ours");
    set_time(&notes);
    set_time(&index);
    let edited = vec![format!("M {NOTES}")];
    assert_eq!(work.lists().1, edited);
    work.stage(&[DEV]);
    assert_eq!(work.lists().1, edited);
    work.write("pirap/more.txt", "more\n");
    work.stage(&["pirap/more.txt"]);
    assert_eq!(work.lists().1, edited);
    assert!(
        work.git(&["status", "--porcelain"])
            .contains(&format!("AM {NOTES}"))
    );
}

#[test]
fn a_hook_that_amends_the_commit_leaves_it_reported() {
    a_hook_amends_the_commit(Work::new());
}

#[test]
fn a_slow_look_lets_a_hook_amend_the_commit() {
    a_hook_amends_the_commit(Work::at("", looking_every(SLOW_LOOK)));
}

fn a_hook_amends_the_commit(work: Work) {
    work.write(NOTES, "new\n");
    work.stage(&[NOTES]);
    work.hook(
        "post-commit",
        "[ -n \"$AGAIN\" ] && exit 0; export AGAIN=1; unset GIT_INDEX_FILE\n\
         git commit -q --amend -m 'feat: amended'",
    );
    let made = work.commit("feat: ours");
    assert!(is_made(&made), "{made:?}");
    let log = work.git(&["log", "--format=%s"]);
    assert_eq!(log, "feat: amended\ntest: first\n");
    assert_eq!(work.git(&["status", "--porcelain"]), "");
}

#[test]
fn a_slow_look_never_holds_up_a_commit_in_another_repository() {
    for unset in [
        "$(git rev-parse --local-env-vars)",
        "GIT_INDEX_FILE",
        "GIT_INDEX_FILE GIT_TRACE2_EVENT",
        "GIT_INDEX_FILE GIT_TRACE2_PARENT_SID",
    ] {
        let work = Work::at("", looking_every(SLOW_LOOK));
        let other = work.folder.join("other-repo");
        git(
            work.folder.path(),
            &["init", "-q", "-b", "main", text_of(&other)],
        );
        work.hook(
            "pre-commit",
            &format!(
                "(unset {unset}; cd '{}' && echo x > theirs && git add theirs &&\n\
                 git commit -q -m 'test: theirs') || exit 1\n\
                 [ -e '{}' ]",
                other.display(),
                work.repo.join(".git/index.lock").display()
            ),
        );
        work.write(NOTES, "new\n");
        work.stage(&[NOTES]);
        assert!(is_made(&work.commit("feat: ours")), "{unset}");
        let theirs = git(&other, &["log", "--format=%s"]);
        assert_eq!(
            String::from_utf8_lossy(&theirs),
            "test: theirs\n",
            "{unset}"
        );
        work.assert_no_temporary_file();
    }
}

fn is_waiting_for_the_look(work: &Work) -> bool {
    let of_git = work.repo.join(".git");
    let mut folders = names_in(&of_git).into_iter();
    folders.any(|name| of_git.join(name).join("after-commit").exists())
}

#[test]
fn a_stop_during_a_slow_look_tells_what_a_hook_changed() {
    let work = Work::at("", looking_every(LONG));
    work.hook(
        "pre-commit",
        &format!("echo formatted >> {NOTES}; git add {NOTES}"),
    );
    work.write(NOTES, "new\n");
    work.stage(&[NOTES]);
    let stop = StopSwitch::default();
    let made = thread::scope(|scope| {
        let commit = scope.spawn(|| work.session.commit("feat: x", None, &stop));
        wait_until("git to wait", LONG, || is_waiting_for_the_look(&work));
        stop.stop();
        commit.join().expect("nobody panics")
    });
    let made = made.expect("the commit is made");
    by_the_hook(&made);
    assert_eq!(work.git(&["log", "-1", "--format=%s"]), "feat: x\n");
    assert_eq!(work.git(&["status", "--porcelain"]), "");
}

#[test]
fn a_stop_during_a_slow_look_ends_git_and_its_hooks() {
    for has_a_hook in [false, true] {
        let every = if has_a_hook { SLOW_LOOK } else { LONG };
        let work = Work::at("", looking_every(every));
        let started = work.folder.join("started");
        if has_a_hook {
            let wait = format!("echo > '{}'; sleep 100", started.display());
            work.hook("post-commit", &wait);
        }
        work.write(NOTES, "new\n");
        work.stage(&[NOTES]);
        let stop = StopSwitch::default();
        let (made, took) = thread::scope(|scope| {
            let commit = scope.spawn(|| work.session.commit("feat: x", None, &stop));
            wait_until("git to wait", LONG, || {
                started.exists() || (!has_a_hook && is_waiting_for_the_look(&work))
            });
            let stopped = Instant::now();
            stop.stop();
            let made = commit.join().expect("nobody panics");
            (made, stopped.elapsed())
        });
        assert!(made.as_ref().is_ok_and(is_made), "{made:?}");
        assert!(took < Duration::from_secs(10), "{took:?}");
        assert!(!work.repo.join(".git/index.lock").exists());
        assert_eq!(work.git(&["status", "--porcelain"]), "");
        work.assert_no_temporary_file();
    }
}

#[test]
fn a_draft_stays_with_a_commit_on_a_detached_head() {
    let work = Work::new();
    work.write(DEV, "pirap: 1\nvariables:\n- name: pin\n  value: file\n");
    work.stage(&[DEV]);
    assert!(is_made(&work.commit("feat: dev")));
    work.git(&["switch", "-q", "--detach"]);
    let dev = environment("dev");
    let session = work.session.clone();
    session.refresh();
    set(&session, &dev, "pin", "typed long text");
    session.flush().expect("the draft is written");
    for text in ["one\n", "two\n"] {
        work.write(NOTES, text);
        work.stage(&[NOTES]);
        assert!(is_made(&work.commit("feat: detached")));
        let head = session.overview().head;
        let last = work.git(&["rev-parse", "HEAD"]);
        assert_eq!(head.branch.to_string(), format!("commit:{}", last.trim()));
        let draft = session.document(&dev).expect("it is there").summary.draft;
        assert!(draft.is_some());
        let drafts = work.repo.join("pirap/drafts");
        assert_eq!(names_in(&drafts), [head.branch.directory_name()]);
    }
    session.close().expect("everything is written");
    let after = work.git(&["rev-parse", "HEAD"]);
    let again = open_at(&work.app, &work.repo, surroundings());
    let has_draft = || {
        let draft = again.document(&dev).expect("it is there").summary.draft;
        draft.is_some()
    };
    assert!(has_draft());
    work.git(&["switch", "-q", "main"]);
    again.refresh();
    assert!(!has_draft());
    work.git(&["switch", "-q", "--detach", after.trim()]);
    again.refresh();
    assert!(has_draft());
}

#[test]
fn a_draft_follows_over_a_commit_that_another_tool_put_in_between() {
    let tools = TestFolder::new("commit-tools");
    let real = real_git();
    let script = format!(
        "unset GIT_INDEX_FILE GIT_TRACE2_EVENT; PATH='{}':$PATH; git update-ref HEAD \
         \"$(git commit-tree -m theirs -p HEAD 'HEAD^{{tree}}' < /dev/null)\"",
        real.parent().expect("a program is in a folder").display()
    );
    let work = Work::at("", git_that_first(&tools, &script));
    work.git(&["switch", "-q", "--detach"]);
    work.session.refresh();
    let dev = environment("dev");
    add(&work.session, &dev, "note", "typed long text");
    work.write(NOTES, "new\n");
    work.stage(&[NOTES]);
    let told = work.try_commit();
    assert!(
        matches!(told, Err(ChangesError::HeadMoved { .. })),
        "{told:?}"
    );
    let log = work.git(&["log", "--format=%s"]);
    assert_eq!(log, "test: try it\ntheirs\ntest: first\n");
    let view = work.session.document(&dev).expect("it is there");
    assert!(view.summary.draft.is_some());
}

fn names_in(folder: &Path) -> Vec<String> {
    let entries = fs::read_dir(folder).expect("it is there");
    entries
        .map(|entry| entry.expect("it can be read").file_name())
        .map(|name| name.to_string_lossy().into_owned())
        .collect()
}

#[test]
fn a_hook_that_talks_about_a_lock_is_still_a_hook() {
    let work = Work::new();
    work.write(NOTES, "new\n");
    work.stage(&[NOTES]);
    let says = "echo \"fatal: Unable to create '.git/index.lock': File exists.\" >&2; exit 1";
    work.hook("pre-commit", says);
    let refused = work.try_commit();
    let is_the_hook = matches!(refused, Err(ChangesError::HookRefused { .. }));
    assert!(is_the_hook, "{refused:?}");
}

#[test]
fn thousands_of_files_whose_folder_became_a_link_are_staged_at_once() {
    let work = Work::new();
    let folder = format!("pirap/{}", "a-long-folder-name-".repeat(10));
    let names: Vec<String> = (0..6_000).map(|n| format!("{folder}/{n}.txt")).collect();
    for name in &names {
        work.write(name, "x");
    }
    commit_all(&work.repo, "test: many");
    let away = work.folder.join("away");
    fs::rename(work.repo.join(&folder), &away).expect("it is there");
    symlink(&away, work.repo.join(&folder)).expect("the folder is writable");
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    work.stage(&names);
    assert_eq!(work.lists().0.len(), 6_000);
}

#[test]
fn a_secret_in_a_comment_an_ignore_file_or_the_message_is_asked_about() {
    let work = Work::new();
    work.write(DEV, &format!("{DEV_FIRST}# password: hunter2\n"));
    work.write("pirap/data.json", "{\n  \"password\": \"hunter2\"\n}\n");
    write(&work.repo, ".gitignore", "/target\n# token: hunter2\n");
    work.stage(&[DEV, "pirap/data.json", ".gitignore"]);
    let asked = work.commit(&format!("feat: x\n\nThe pin is {VALUE}"));
    let CommitOutcome::NeedsAnswer { secrets, .. } = asked else {
        panic!("{asked:?}");
    };
    let places: Vec<String> = secrets
        .found
        .iter()
        .map(|found| format!("{} {:?}", found.file, found.place))
        .collect();
    let last_of_dev = DEV_FIRST.lines().count() + 1;
    assert_eq!(
        places,
        [
            ".gitignore Line(2)".to_owned(),
            "pirap/data.json Line(2)".to_owned(),
            format!("{DEV} Line({last_of_dev})"),
        ]
    );
    assert_eq!(secrets.in_message.len(), 1);
    assert_eq!(secrets.in_message[0].line, 3);
}

struct Dice(u64);

impl Dice {
    fn roll(&mut self, sides: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        usize::try_from(self.0 >> 40).expect("24 bits fit") % sides
    }

    fn some_of(&mut self, list: &ChangeList) -> Vec<WorkspacePath> {
        let files = list.files.iter().filter(|_| self.roll(2) == 0);
        files.map(|file| file.path.clone()).collect()
    }
}

type Entries = BTreeMap<String, String>;

fn entries(repo: &Path, of_the_index: bool) -> Entries {
    let arguments = if of_the_index {
        ["ls-files", "--format=%(objectmode) %(objectname)\t%(path)"].as_slice()
    } else {
        &[
            "ls-tree",
            "-r",
            "--format=%(objectmode) %(objectname)\t%(path)",
            "HEAD",
        ]
    };
    let printed = String::from_utf8(git(repo, arguments)).expect("the names are text");
    let lines = printed.lines().filter_map(|line| line.split_once('\t'));
    lines
        .map(|(entry, path)| (path.to_owned(), entry.to_owned()))
        .collect()
}

fn put_at(repo: &Path, file: &str, text: &str) {
    let at = repo.join(file);
    if at.is_dir() {
        fs::remove_dir_all(&at).expect("the folder is ours");
    }
    for folder in at.ancestors().skip(1).take_while(|up| *up != repo) {
        if folder.is_file() {
            fs::remove_file(folder).expect("the file is ours");
        }
    }
    write(repo, file, text);
}

fn change_files_by_chance(work: &Work, dice: &mut Dice) {
    const FILES: [&str; 13] = [
        "pirap/a.txt",
        "pirap/b/c.txt",
        "pirap/b/d.txt",
        "pirap/b",
        "pirap/e",
        "pirap/e/f.txt",
        "pirap/g.txt",
        ".gitignore",
        "x/pirap/a.txt",
        "x/y",
        "x",
        "z.txt",
        "pirap.txt",
    ];
    for _ in 0..6 {
        let file = format!("{}{}", work.prefix, FILES[dice.roll(FILES.len())]);
        let at = work.repo.join(&file);
        match dice.roll(4) {
            0 if at.is_dir() => fs::remove_dir_all(&at).expect("the folder is ours"),
            0 if at.is_file() => fs::remove_file(&at).expect("the file is ours"),
            0 => {}
            1 if at.is_file() => set_mode(&at, [0o755, 0o644][dice.roll(2)]),
            1 => {}
            _ if file.ends_with(".gitignore") => {
                put_at(&work.repo, &file, &format!("/none{}\n", dice.roll(4)));
            }
            _ => put_at(
                &work.repo,
                &file,
                &format!("text {}\nsame\nsame 2\n", dice.roll(4)),
            ),
        }
    }
}

fn put_a_file_over_the_workspace(work: &Work, dice: &mut Dice) {
    let folder = format!("{}pirap", work.prefix);
    let above: Vec<&str> = Path::new(&folder)
        .ancestors()
        .filter_map(Path::to_str)
        .filter(|name| !name.is_empty())
        .collect();
    let taken = above[dice.roll(above.len())];
    let blob = work.git(&["hash-object", "-w", "src/main.rs"]);
    let entry = format!("100644,{},{taken}", blob.trim());
    work.git(&["update-index", "--add", "--replace", "--cacheinfo", &entry]);
}

fn compare_with_git(seed: u64) {
    let mut dice = Dice(seed * 7919 + 13);
    let prefix = ["", "services/shop/"][dice.roll(2)];
    let work = Work::at(prefix, surroundings());
    let stop = StopSwitch::default();
    let is_inside = |path: &str| {
        let inside = path.strip_prefix(prefix);
        inside.is_some_and(|path| path == ".gitignore" || path.starts_with("pirap/"))
    };
    change_files_by_chance(&work, &mut dice);
    for round in 0..4 {
        let place = format!("seed {seed}, round {round}, {prefix:?}");
        if dice.roll(3) == 0 {
            work.git(&["add", "-A"]);
        }
        if dice.roll(3) == 0 {
            put_a_file_over_the_workspace(&work, &mut dice);
        }
        if dice.roll(2) == 0 {
            work.git(&["commit", "-q", "--allow-empty", "-m", "test: by git"]);
        }
        change_files_by_chance(&work, &mut dice);
        if dice.roll(4) == 0 {
            put_a_file_over_the_workspace(&work, &mut dice);
        }

        let read = || work.session.changes().expect("it is readable");
        let changes = read().expect("there is a repository");
        let staged = work.session.stage(&dice.some_of(&changes.unstaged), &stop);
        assert_eq!(staged, Ok(()), "{place}");
        let changes = read().expect("there is a repository");
        let few = dice.some_of(&changes.staged);
        assert_eq!(work.session.unstage(&few, &stop), Ok(()), "{place}");

        let head = entries(&work.repo, false);
        let index = entries(&work.repo, true);
        for file in &few {
            let file = format!("{prefix}{file}");
            assert_eq!(head.get(&file), index.get(&file), "{place}: {file}");
        }
        let mut expected = head.clone();
        expected.retain(|path, _| !is_inside(path));
        let of_the_workspace = index.iter().filter(|(path, _)| is_inside(path));
        for (path, entry) in of_the_workspace {
            for above in Path::new(path).ancestors().skip(1) {
                expected.remove(above.to_str().expect("the names are text"));
            }
            expected.insert(path.clone(), entry.clone());
        }
        match work.try_commit() {
            Ok(made) => assert!(is_made(&made), "{place}: {made:?}"),
            Err(ChangesError::NothingStaged) => assert_eq!(expected, head, "{place}"),
            Err(error) => panic!("{place}: {error:?}"),
        }
        assert_eq!(entries(&work.repo, false), expected, "{place}");
        assert_eq!(entries(&work.repo, true), index, "{place}");
    }
    work.assert_no_temporary_file();
}

#[test]
fn random_changes_are_staged_and_committed_as_git_would() {
    const THREADS: u64 = 4;
    thread::scope(|scope| {
        for first in 1..=THREADS {
            scope.spawn(move || {
                for seed in (first..=60).step_by(4) {
                    compare_with_git(seed);
                }
            });
        }
    });
}

#[test]
fn an_edit_of_a_document_arrives_while_a_hook_still_runs() {
    let work = Work::new();
    work.write(NOTES, "new\n");
    work.stage(&[NOTES]);
    let (runs, may_end) = (work.folder.join("runs"), work.folder.join("may-end"));
    work.hook(
        "pre-commit",
        &format!(
            "touch '{}'\nuntil [ -e '{}' ]; do sleep 0.05; done",
            runs.display(),
            may_end.display()
        ),
    );
    let document = "environments/dev.yaml".parse().expect("a document");
    let rows = || {
        let shown = work.session.document(&document);
        shown.map_or(0, |shown| shown.rows.len())
    };
    assert_eq!(rows(), 1);
    thread::scope(|scope| {
        let commit = scope.spawn(|| work.try_commit());
        wait_until("the hook", LONG, || runs.exists());
        work.write(DEV, &format!("{DEV_FIRST}- name: added\n  value: x\n"));
        let limit = Duration::from_secs(10);
        let started = Instant::now();
        while rows() != 2 && started.elapsed() < limit {
            thread::sleep(Duration::from_millis(5));
        }
        let (rows, is_running) = (rows(), !commit.is_finished());
        fs::write(&may_end, "").expect("the folder is writable");
        let made = commit.join().expect("the commit ends");
        assert!(made.is_ok_and(|made| is_made(&made)));
        assert_eq!((rows, is_running), (2, true));
    });
}

#[test]
fn a_draft_follows_over_a_hook_that_commits_again_after_pirap_saw_ours() {
    for again in ["--allow-empty -m again", "--amend --allow-empty -m amended"] {
        let work = Work::new();
        work.git(&["switch", "-q", "--detach"]);
        work.session.refresh();
        let dev = environment("dev");
        add(&work.session, &dev, "note", "typed long text");
        work.session.flush().expect("the draft is written");
        work.write(NOTES, "new\n");
        work.stage(&[NOTES]);
        work.hook(
            "post-commit",
            &format!(
                "[ -n \"$AGAIN\" ] && exit 0; export AGAIN=1; unset GIT_INDEX_FILE\n\
                 seen=\"pirap/drafts/@detached-$(git rev-parse HEAD)\"; turns=0\n\
                 until [ -d \"$seen\" ] || [ $turns -ge 400 ]; do\n\
                 sleep 0.05; turns=$((turns + 1)); done\n\
                 [ -d \"$seen\" ] && touch .git/pirap-was-first\n\
                 git commit -q {again}"
            ),
        );
        assert!(is_made(&work.commit("feat: ours")));
        assert!(work.repo.join(".git/pirap-was-first").exists());
        let last = work.git(&["rev-parse", "HEAD"]);
        let head = work.session.overview().head.branch;
        assert_eq!(head.to_string(), format!("commit:{}", last.trim()));
        let view = work.session.document(&dev).expect("it is there");
        assert!(view.summary.draft.is_some(), "{again}");
        let drafts = work.repo.join("pirap/drafts");
        assert_eq!(names_in(&drafts), [head.directory_name()]);
    }
}
