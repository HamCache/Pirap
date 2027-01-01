#![allow(dead_code)]

pub mod shop;
pub mod stall;

use std::collections::BTreeMap;
use std::fs::{self, ReadDir};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use pirap_application::save_guard::{Answer, Answers};
use pirap_application::session::{NoticeSink, SaveOutcome, WorkspaceSession};
use pirap_application::testing::{CountingIds, ManualClock, RecordingEditor};
use pirap_application::{App, AppPorts, VariableEdit};
use pirap_codec::EnvironmentCodec;
use pirap_domain::{Actor, ContentHash, DocPath, SecretValue, Timestamp, VarName, WorkspaceRoot};
use pirap_store::{AppFolder, FolderWorkspaces, UserFiles};

pub fn start(app_folder: &Path) -> App {
    start_with(app_folder, FolderWorkspaces::default())
}

pub fn start_with(app_folder: &Path, workspaces: FolderWorkspaces) -> App {
    App::start(AppPorts {
        workspaces: Arc::new(workspaces),
        store: Arc::new(AppFolder::at(app_folder)),
        codec: Arc::new(EnvironmentCodec),
        files: Arc::new(UserFiles::default()),
        clock: Arc::new(ManualClock::at(Timestamp::from_millis(1_800_000_000_000))),
        ids: Arc::new(CountingIds::default()),
        editor: Arc::new(RecordingEditor::default()),
    })
}

pub fn open(app: &App, folder: &Path) -> Arc<WorkspaceSession> {
    let root = WorkspaceRoot::new(folder).expect("a test folder is absolute");
    let nobody: NoticeSink = Arc::new(|_| {});
    app.open(&root, nobody).expect("the workspace opens")
}

pub struct TestFolder(PathBuf);

impl TestFolder {
    pub fn new(name: &str) -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let number = NEXT.fetch_add(1, Ordering::SeqCst);
        let folder = format!("pirap-e2e-{name}-{}-{number}", std::process::id());
        let path = std::env::temp_dir().join(folder);
        fs::create_dir_all(&path).expect("the temp folder is writable");
        Self(path.canonicalize().expect("the folder was just made"))
    }

    pub fn path(&self) -> &Path {
        &self.0
    }

    pub fn join(&self, below: &str) -> PathBuf {
        self.0.join(below)
    }
}

impl Drop for TestFolder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

pub fn write(folder: &Path, file: &str, text: &str) {
    let path = folder.join(file);
    let above = path.parent().expect("a file is in a folder");
    fs::create_dir_all(above).expect("the folder is writable");
    fs::write(path, text).expect("the file is writable");
}

pub fn git(folder: &Path, arguments: &[&str]) -> Vec<u8> {
    let output = Command::new("git")
        .args(["-c", "maintenance.auto=false", "-c", "gc.auto=0"])
        .args(arguments)
        .current_dir(folder)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_AUTHOR_NAME", "Test")
        .env("GIT_AUTHOR_EMAIL", "test@example.test")
        .env("GIT_COMMITTER_NAME", "Test")
        .env("GIT_COMMITTER_EMAIL", "test@example.test")
        .output()
        .expect("git is installed");
    assert!(
        output.status.success(),
        "git {arguments:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    output.stdout
}

pub fn commit_all(folder: &Path, message: &str) {
    git(folder, &["add", "-A"]);
    git(folder, &["commit", "-q", "--allow-empty", "-m", message]);
}

pub fn files_below(folder: &Path) -> Vec<PathBuf> {
    let entries = fs::read_dir(folder).expect("a folder of the test is readable");
    let mut files = files_of(entries);
    files.sort();
    files
}

fn files_of(entries: ReadDir) -> Vec<PathBuf> {
    let mut files = Vec::new();
    for entry in entries {
        let path = entry.expect("a folder entry is readable").path();
        if !path.is_dir() {
            files.push(path);
            continue;
        }
        match fs::read_dir(&path) {
            Ok(below) => files.extend(files_of(below)),
            Err(gone) if gone.kind() == ErrorKind::NotFound => {}
            Err(error) => panic!("{} is not readable: {error}", path.display()),
        }
    }
    files
}

pub fn hashes_below(folder: &Path) -> BTreeMap<PathBuf, ContentHash> {
    files_below(folder)
        .into_iter()
        .filter_map(|path| Some((path.clone(), ContentHash::of(&fs::read(&path).ok()?))))
        .collect()
}

pub fn holds(bytes: &[u8], value: &str) -> bool {
    let hidden = pirap_domain::Redactor::new([&SecretValue::new(value)]);
    hidden.finds_a_secret_in(&String::from_utf8_lossy(bytes))
}

pub fn files_that_hold(folder: &Path, value: &str) -> Vec<PathBuf> {
    files_below(folder)
        .into_iter()
        .filter(|path| fs::read(path).is_ok_and(|bytes| holds(&bytes, value)))
        .collect()
}

pub fn assert_only_in_secret_files(folder: &Path, value: &str) {
    let open: Vec<PathBuf> = files_that_hold(folder, value)
        .into_iter()
        .filter(|path| path.extension().is_none_or(|ending| ending != "secret"))
        .collect();
    assert!(open.is_empty(), "a secret is in a readable file: {open:?}");
}

pub fn index_files(folder: &Path) -> Vec<String> {
    let names = git(folder, &["ls-files", "-z"]);
    String::from_utf8_lossy(&names)
        .split('\0')
        .filter(|name| !name.is_empty())
        .map(str::to_owned)
        .collect()
}

pub fn assert_index_is_clean(folder: &Path, values: &[&str]) {
    for file in index_files(folder) {
        let is_private = file.ends_with(".secret")
            || file.ends_with(".local")
            || ["pirap/history/", "pirap/drafts/", "pirap/.state/"]
                .iter()
                .any(|start| file.contains(start));
        assert!(!is_private, "{file} is in the index");
        let bytes = git(folder, &["show", &format!(":{file}")]);
        for value in values {
            assert!(!holds(&bytes, value), "{file} in the index holds a secret");
        }
    }
}

pub fn wait_until(what: &str, limit: Duration, mut is_done: impl FnMut() -> bool) -> Duration {
    let start = Instant::now();
    while !is_done() {
        assert!(start.elapsed() < limit, "waited too long for {what}");
        std::thread::sleep(Duration::from_millis(2));
    }
    start.elapsed()
}

pub fn name(text: &str) -> VarName {
    VarName::parse(text).expect("a valid name")
}

pub fn environment(stem: &str) -> DocPath {
    let path = format!("environments/{stem}.yaml");
    path.parse().expect("a valid path")
}

pub fn add(session: &WorkspaceSession, path: &DocPath, variable: &str, value: &str) {
    let edit = VariableEdit::Add {
        name: name(variable),
        value: SecretValue::new(value),
    };
    session.edit_variable(path, edit).expect("a new variable");
}

pub fn set(session: &WorkspaceSession, path: &DocPath, variable: &str, value: &str) {
    let edit = VariableEdit::SetValue {
        name: name(variable),
        value: SecretValue::new(value),
    };
    session.edit_variable(path, edit).expect("a known variable");
}

pub fn save(session: &WorkspaceSession, path: &DocPath) -> SaveOutcome {
    session
        .save(path, &Answers::default(), &Actor::User)
        .expect("the save runs")
}

pub fn save_now(session: &WorkspaceSession, path: &DocPath) {
    let saved = save(session, path);
    assert!(matches!(saved, SaveOutcome::Saved { .. }), "{saved:?}");
}

pub fn answer(session: &WorkspaceSession, path: &DocPath, answer: Answer) {
    let SaveOutcome::NeedsAnswer(findings) = save(session, path) else {
        panic!("the guard asks first");
    };
    let answers = Answers::the_same_for(&findings, answer);
    let saved = session.save(path, &answers, &Actor::User);
    assert!(matches!(saved, Ok(SaveOutcome::Saved { .. })), "{saved:?}");
}

pub const CHILD_FOLDER: &str = "PIRAP_E2E_CHILD_FOLDER";

pub fn child_folder() -> Option<PathBuf> {
    std::env::var_os(CHILD_FOLDER).map(PathBuf::from)
}

pub fn this_test_in_a_child(test: &str, folder: &Path) -> Command {
    let mut child = Command::new(std::env::current_exe().expect("a test knows its own program"));
    child
        .args([test, "--exact", "--nocapture"])
        .env(CHILD_FOLDER, folder)
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    child
}
