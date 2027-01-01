#![allow(dead_code)]

use std::collections::BTreeMap;
use std::fs;
use std::io::Write;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};

use pirap_domain::{ContentHash, WorkspaceRoot};
use tempfile::TempDir;

pub const FIRST_COMMIT_AT: u64 = 1_700_000_000;

pub struct Sandbox {
    folder: TempDir,
    clock: AtomicU64,
}

impl Sandbox {
    pub fn new() -> Self {
        Self {
            folder: tempfile::tempdir().unwrap(),
            clock: AtomicU64::new(FIRST_COMMIT_AT),
        }
    }

    pub fn with_repository() -> (Self, PathBuf) {
        let sandbox = Self::new();
        let repo = sandbox.path().join("repo");
        fs::create_dir(&repo).unwrap();
        sandbox.git(&repo, &["init", "--quiet", "--initial-branch=main"]);
        (sandbox, repo)
    }

    pub fn path(&self) -> PathBuf {
        self.folder.path().canonicalize().unwrap()
    }

    pub fn command(&self, folder: &Path, args: &[&str]) -> Command {
        let mut command = Command::new("git");
        for (name, _) in std::env::vars_os() {
            if name.as_bytes().starts_with(b"GIT_") {
                command.env_remove(name);
            }
        }
        let now = format!("{} +0700", self.clock.load(Ordering::Relaxed));
        command
            .current_dir(folder)
            .args(args)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_COUNT", "2")
            .env("GIT_CONFIG_KEY_0", "maintenance.auto")
            .env("GIT_CONFIG_VALUE_0", "false")
            .env("GIT_CONFIG_KEY_1", "gc.auto")
            .env("GIT_CONFIG_VALUE_1", "0")
            .env("GIT_AUTHOR_NAME", "มานี")
            .env("GIT_AUTHOR_EMAIL", "author@example.test")
            .env("GIT_COMMITTER_NAME", "Committer")
            .env("GIT_COMMITTER_EMAIL", "committer@example.test")
            .env("GIT_AUTHOR_DATE", &now)
            .env("GIT_COMMITTER_DATE", &now)
            .env("GIT_EDITOR", "true")
            .stdin(Stdio::null());
        command
    }

    pub fn git(&self, folder: &Path, args: &[&str]) -> String {
        let output = self.command(folder, args).output().unwrap();
        assert!(
            output.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8_lossy(&output.stdout).into_owned()
    }

    pub fn git_with_input(&self, folder: &Path, args: &[&str], input: &[u8]) -> Vec<u8> {
        let mut child = self
            .command(folder, args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        child.stdin.take().unwrap().write_all(input).unwrap();
        let output = child.wait_with_output().unwrap();
        assert!(output.status.success(), "git {args:?}");
        output.stdout
    }

    pub fn commit(&self, folder: &Path, message: &str) -> String {
        self.clock.fetch_add(60, Ordering::Relaxed);
        self.commit_in_the_same_second(folder, message)
    }

    pub fn commit_in_the_same_second(&self, folder: &Path, message: &str) -> String {
        self.git(folder, &["add", "--all"]);
        self.git(
            folder,
            &["commit", "--quiet", "--allow-empty", "--message", message],
        );
        self.rev(folder, "HEAD")
    }

    pub fn merge(&self, folder: &Path, others: &[&str]) {
        self.clock.fetch_add(60, Ordering::Relaxed);
        let mut args = vec![
            "merge",
            "--quiet",
            "--no-ff",
            "--allow-unrelated-histories",
            "--message=merge",
        ];
        args.extend(others);
        self.git(folder, &args);
    }

    pub fn rev(&self, folder: &Path, name: &str) -> String {
        self.git(folder, &["rev-parse", name]).trim().to_owned()
    }
}

pub fn root(folder: &Path) -> WorkspaceRoot {
    WorkspaceRoot::new(folder).unwrap()
}

pub fn write(file: &Path, text: &str) {
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(file, text).unwrap();
}

pub fn contents(folder: &Path) -> BTreeMap<PathBuf, ContentHash> {
    let mut files = BTreeMap::new();
    collect(folder, &mut files);
    files
}

pub fn contents_outside_pirap(folder: &Path) -> BTreeMap<PathBuf, ContentHash> {
    let pirap = folder.join("pirap");
    let mut files = contents(folder);
    files.retain(|file, _| !file.starts_with(&pirap));
    files
}

fn collect(folder: &Path, files: &mut BTreeMap<PathBuf, ContentHash>) {
    for entry in fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            collect(&path, files);
        } else {
            let hash = ContentHash::of(&fs::read(&path).unwrap());
            files.insert(path, hash);
        }
    }
}
