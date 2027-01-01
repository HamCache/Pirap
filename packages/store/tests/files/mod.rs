#![allow(dead_code)]

use std::collections::BTreeMap;
use std::env;
use std::fs::{self, File};
use std::io::{self, BufRead, BufReader, ErrorKind, Write};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::thread;

use pirap_application::ports::{SaveRequest, SecretChanges};
use pirap_application::save_guard;
use pirap_domain::{
    BranchKey, ContentHash, DocPath, Document, Environment, SecretMap, SecretSlot, SecretValue,
    VarName, Variable, WorkspaceRoot,
};
use pirap_store::{Disk, FileOptions, RealDisk, WorkspaceFiles};
use tempfile::TempDir;

pub const ROLE: &str = "PIRAP_STORE_TEST_ROLE";
pub const FOLDER: &str = "PIRAP_STORE_TEST_FOLDER";
pub const READY: &str = "CHILD READY";

pub fn temporary() -> TempDir {
    tempfile::tempdir().expect("a temporary folder")
}

pub fn root(path: &Path) -> WorkspaceRoot {
    WorkspaceRoot::new(path).expect("an absolute path")
}

pub fn open(path: &Path) -> WorkspaceFiles {
    WorkspaceFiles::open(&root(path), FileOptions::default()).expect("the workspace opens")
}

pub fn open_on(path: &Path, disk: Arc<dyn Disk>) -> WorkspaceFiles {
    let options = FileOptions {
        disk,
        ..FileOptions::default()
    };
    WorkspaceFiles::open(&root(path), options).expect("the workspace opens")
}

pub fn path(raw: &str) -> DocPath {
    raw.parse().expect("a valid path")
}

pub fn dev() -> DocPath {
    path("environments/dev.yaml")
}

pub fn branch(raw: &str) -> BranchKey {
    raw.parse().expect("a valid branch")
}

pub fn token() -> SecretSlot {
    SecretSlot::parse("variables/api_token").expect("a valid slot")
}

pub fn secret(value: &str) -> SecretMap {
    SecretMap::from([(token(), SecretValue::new(value))])
}

pub fn environment(value: &str) -> Document {
    let name = |raw| VarName::parse(raw).expect("a valid name");
    Document::Environment(Environment {
        variables: vec![
            Variable::plain(name("base_url"), value),
            Variable::secret(name("api_token")),
        ],
        ..Environment::default()
    })
}

pub fn save(value: &str, base: Option<ContentHash>) -> SaveRequest {
    SaveRequest {
        path: dev(),
        document: save_guard::clear(environment(value)),
        secrets: SecretChanges::default(),
        base,
    }
}

pub fn save_with_secret(value: &str, secret_value: &str, base: Option<ContentHash>) -> SaveRequest {
    SaveRequest {
        secrets: SecretChanges {
            set: secret(secret_value),
            ..SecretChanges::default()
        },
        ..save(value, base)
    }
}

pub fn mode(path: &Path) -> u32 {
    fs::metadata(path)
        .expect("the file is there")
        .permissions()
        .mode()
        & 0o777
}

pub fn snapshot(folder: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut files = BTreeMap::new();
    collect(folder, &mut files);
    files.retain(|path, _| path.extension().is_none_or(|extension| extension != "lock"));
    files
}

fn collect(folder: &Path, files: &mut BTreeMap<PathBuf, Vec<u8>>) {
    let Ok(entries) = fs::read_dir(folder) else {
        return;
    };
    for entry in entries {
        let path = entry.expect("a readable entry").path();
        if path.is_dir() && !path.is_symlink() {
            collect(&path, files);
        } else {
            let bytes = fs::read(&path).unwrap_or_default();
            files.insert(path, bytes);
        }
    }
}

pub fn write(path: &Path, text: &str) {
    fs::create_dir_all(path.parent().expect("a file is in a folder")).expect("a folder");
    fs::write(path, text).expect("a file is written");
}

pub fn git(folder: &Path, arguments: &[&str]) -> String {
    let output = Command::new("git")
        .args(["-c", "user.name=Test", "-c", "user.email=test@example.com"])
        .args(["-c", "commit.gpgsign=false", "-c", "core.quotepath=off"])
        .args(["-c", "maintenance.auto=false", "-c", "gc.auto=0"])
        .args(arguments)
        .current_dir(folder)
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .env_remove("GIT_INDEX_FILE")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .output()
        .expect("git runs");
    assert!(
        output.status.success(),
        "git {arguments:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout).into_owned()
}

pub fn new_repository(folder: &Path) {
    fs::create_dir_all(folder).expect("a folder");
    git(folder, &["init", "--quiet", "--initial-branch=main"]);
    git(
        folder,
        &["commit", "--quiet", "--allow-empty", "-m", "first"],
    );
}

pub fn private_files_in_index(folder: &Path) -> Vec<String> {
    git(folder, &["add", "-A"]);
    git(folder, &["ls-files"])
        .lines()
        .filter(|file| {
            file.ends_with(".secret")
                || file.ends_with(".local")
                || ["pirap/history/", "pirap/drafts/", "pirap/.state/"]
                    .iter()
                    .any(|private| file.contains(private))
                || file.ends_with("pirap/.gitignore")
        })
        .map(str::to_owned)
        .collect()
}

pub fn is_in_index(folder: &Path, text: &str) -> bool {
    git(folder, &["add", "-A"]);
    git(folder, &["ls-files"])
        .lines()
        .any(|file| git(folder, &["show", &format!(":./{file}")]).contains(text))
}

#[derive(Debug, Default)]
pub struct FullDisk {
    is_full: AtomicBool,
}

impl FullDisk {
    pub fn set_full(&self, is_full: bool) {
        self.is_full.store(is_full, Ordering::SeqCst);
    }
}

impl Disk for FullDisk {
    fn write_all(&self, file: &mut File, bytes: &[u8]) -> io::Result<()> {
        if self.is_full.load(Ordering::SeqCst) {
            RealDisk.write_all(file, &bytes[..bytes.len() / 2])?;
            return Err(ErrorKind::StorageFull.into());
        }
        RealDisk.write_all(file, bytes)
    }
}

#[derive(Debug, Default)]
pub struct FailingFolderSync {
    left: AtomicUsize,
}

impl FailingFolderSync {
    pub fn fail_at(&self, number: usize) {
        self.left.store(number, Ordering::SeqCst);
    }
}

impl Disk for FailingFolderSync {
    fn write_all(&self, file: &mut File, bytes: &[u8]) -> io::Result<()> {
        RealDisk.write_all(file, bytes)
    }

    fn sync_folder(&self, folder: &Path) -> io::Result<()> {
        let left = self.left.load(Ordering::SeqCst);
        self.left.store(left.saturating_sub(1), Ordering::SeqCst);
        if left == 1 {
            return Err(ErrorKind::Other.into());
        }
        RealDisk.sync_folder(folder)
    }
}

#[derive(Debug)]
pub struct StallAtWrite {
    left: AtomicUsize,
}

impl StallAtWrite {
    pub fn number(number: usize) -> Arc<Self> {
        Arc::new(Self {
            left: AtomicUsize::new(number),
        })
    }
}

impl Disk for StallAtWrite {
    fn write_all(&self, file: &mut File, bytes: &[u8]) -> io::Result<()> {
        if self.left.fetch_sub(1, Ordering::SeqCst) > 1 {
            return RealDisk.write_all(file, bytes);
        }
        RealDisk.write_all(file, &bytes[..bytes.len() / 2])?;
        say(READY);
        loop {
            thread::park();
        }
    }
}

pub fn say(line: &str) {
    let mut output = io::stdout().lock();
    writeln!(output, "\n{line}").expect("the parent listens");
    output.flush().expect("the parent listens");
}

pub fn role() -> Option<(String, PathBuf)> {
    let role = env::var(ROLE).ok()?;
    let folder = env::var_os(FOLDER).expect("a child gets its folder");
    Some((role, folder.into()))
}

pub struct Running {
    child: Child,
    output: BufReader<std::process::ChildStdout>,
}

impl Running {
    pub fn start(role: &str, folder: &Path) -> Self {
        let mut child = Command::new(env::current_exe().expect("this test has a path"))
            .args(["--exact", "child", "--nocapture"])
            .env(ROLE, role)
            .env(FOLDER, folder)
            .stdout(Stdio::piped())
            .spawn()
            .expect("the child starts");
        let output = BufReader::new(child.stdout.take().expect("the output is piped"));
        Self { child, output }
    }

    pub fn line(&mut self) -> Option<String> {
        let mut line = String::new();
        let read = self.output.read_line(&mut line).expect("readable output");
        (read > 0).then(|| line.trim_end().to_owned())
    }

    pub fn wait_until_ready(&mut self) {
        while let Some(line) = self.line() {
            if line == READY {
                return;
            }
        }
        panic!("the child ended before it was ready");
    }

    pub fn kill(mut self) -> Vec<String> {
        self.child.kill().expect("the child is killed");
        self.child.wait().expect("the child is gone");
        std::iter::from_fn(|| self.line()).collect()
    }

    pub fn finish(mut self) -> Vec<String> {
        let lines = std::iter::from_fn(|| self.line()).collect();
        assert!(self.child.wait().expect("the child ends").success());
        lines
    }
}
