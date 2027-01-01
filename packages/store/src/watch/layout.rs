use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use notify::RecursiveMode;

use super::documents::{IgnoreFiles, KEPT_BY_PIRAP};
use super::worker::Signal;
use crate::git::{GitFolders, OwnIndex, is_a_lock_of_pirap};
use crate::ignore_rules;
use crate::stamp::Stamp;

const PIRAP: &str = "pirap";
const DOT_GIT: &str = ".git";
const LONGEST_GIT_COMMAND: Duration = Duration::from_secs(30);
const LOCKS: [&str; 2] = ["index.lock", "HEAD.lock"];
const REBASE: &str = "rebase-merge";
const SEVERAL_STEPS: [&str; 3] = [REBASE, "rebase-apply", "sequencer"];
const STOPPED_REBASE: [&str; 2] = ["rebase-merge/stopped-sha", "REBASE_HEAD"];
const DONE_BY_THE_REBASE: &str = "rebase-merge/done";
const INDEX: &str = "index";
const UNFINISHED: [&str; 7] = [
    "MERGE_HEAD",
    "CHERRY_PICK_HEAD",
    "REVERT_HEAD",
    "BISECT_LOG",
    "rebase-merge",
    "rebase-apply",
    "sequencer",
];

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct IndexState {
    index: Option<Stamp>,
    unfinished: Vec<bool>,
}

impl IndexState {
    pub(super) fn differs_by_our_write(&self, before: &Self, own: &OwnIndex) -> bool {
        self.unfinished == before.unfinished && own.wrote(self.index.as_ref())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum GitActivity {
    Idle,
    BetweenSteps,
    InAStep,
    Writing,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Layout {
    root: PathBuf,
    pub pirap: PathBuf,
    has_pirap: bool,
    git: Option<GitFolders>,
    ignore_files: Vec<PathBuf>,
    watched: Vec<(PathBuf, RecursiveMode)>,
}

impl Layout {
    pub(super) fn read(root: &Path) -> Self {
        let named = root.join(PIRAP);
        let has_pirap = named
            .symlink_metadata()
            .is_ok_and(|metadata| metadata.is_dir());
        let pirap = match named.canonicalize() {
            Ok(real) if has_pirap => real,
            Ok(_) | Err(_) => named,
        };
        let git = GitFolders::find(root).or_else(|| unfinished_git(root));
        let mut watched = Vec::new();
        if has_pirap {
            watched.push((pirap.clone(), RecursiveMode::Recursive));
        }
        watched.push((root.to_owned(), RecursiveMode::NonRecursive));
        let mut ignore_files = Vec::new();
        if let Some(git) = &git {
            for folder in folders_of_the_worktree(root) {
                ignore_files.push(folder.join(ignore_rules::FILE));
                if folder != root {
                    watched.push((folder.to_owned(), RecursiveMode::NonRecursive));
                }
            }
            let info = git.shared.join("info");
            ignore_files.push(info.join("exclude"));
            if info.is_dir() {
                watched.push((info, RecursiveMode::NonRecursive));
            }
            watched.push((git.shared.clone(), RecursiveMode::NonRecursive));
            if git.own != git.shared {
                watched.push((git.own.clone(), RecursiveMode::NonRecursive));
            }
            for name in ["refs", "worktrees"] {
                let folder = git.shared.join(name);
                if folder.is_dir() {
                    watched.push((folder, RecursiveMode::Recursive));
                }
            }
        }
        Self {
            root: root.to_owned(),
            pirap,
            has_pirap,
            git,
            ignore_files,
            watched,
        }
    }

    pub(super) fn watched(&self) -> &[(PathBuf, RecursiveMode)] {
        &self.watched
    }

    pub(super) fn ignore_files(&self) -> IgnoreFiles {
        let files = self.ignore_files.iter();
        files.map(|file| (file.clone(), Stamp::at(file))).collect()
    }

    pub(super) fn meaning_of(&self, path: &Path) -> Option<Signal> {
        if let Ok(inside) = path.strip_prefix(&self.pirap) {
            let is_kept = KEPT_BY_PIRAP.iter().any(|name| inside.starts_with(name));
            let is_private = ["secret", "local"]
                .iter()
                .any(|private| path.extension().is_some_and(|ending| ending == *private));
            return match (is_kept, is_private) {
                (true, _) => None,
                (false, true) => Some(Signal::Changed),
                (false, false) => Some(Signal::FilesChanged),
            };
        }
        if self.ignore_files.iter().any(|file| file == path) {
            return Some(Signal::FilesChanged);
        }
        if let Some(git) = &self.git {
            for folder in [&git.own, &git.shared] {
                if let Ok(inside) = path.strip_prefix(folder) {
                    return meaning_in_git(inside);
                }
            }
        }
        (path == self.root.join(DOT_GIT)).then_some(Signal::Changed)
    }

    pub(super) fn index_state(&self) -> IndexState {
        let Some(git) = &self.git else {
            return IndexState::default();
        };
        let is_there = |name: &str| git.own.join(name).symlink_metadata().is_ok();
        IndexState {
            index: Stamp::at(&git.own.join(INDEX)),
            unfinished: UNFINISHED.iter().map(|name| is_there(name)).collect(),
        }
    }

    pub(super) fn git_activity(&self, now: SystemTime) -> GitActivity {
        let Some(git) = &self.git else {
            return GitActivity::Idle;
        };
        let is_of_another = |lock: &Path| is_fresh(lock, now) && !is_a_lock_of_pirap(lock);
        if LOCKS.iter().any(|lock| is_of_another(&git.own.join(lock))) {
            GitActivity::Writing
        } else if is_rebasing_on(&git.own) {
            GitActivity::InAStep
        } else if SEVERAL_STEPS.iter().any(|name| git.own.join(name).exists()) {
            GitActivity::BetweenSteps
        } else {
            GitActivity::Idle
        }
    }
}

fn is_rebasing_on(git: &Path) -> bool {
    let waits_for_the_user = || {
        let done = fs::read_to_string(git.join(DONE_BY_THE_REBASE)).unwrap_or_default();
        let last = done.lines().last().unwrap_or_default().trim();
        matches!(last, "break" | "b")
    };
    let has = |name: &&str| git.join(name).exists();
    has(&REBASE) && !STOPPED_REBASE.iter().any(has) && !waits_for_the_user()
}

fn unfinished_git(root: &Path) -> Option<GitFolders> {
    let folder = root.join(DOT_GIT).canonicalize().ok()?;
    folder.is_dir().then(|| GitFolders {
        own: folder.clone(),
        shared: folder,
    })
}

fn folders_of_the_worktree(root: &Path) -> impl Iterator<Item = &Path> {
    let worktree = root
        .ancestors()
        .find(|folder| folder.join(DOT_GIT).symlink_metadata().is_ok());
    root.ancestors()
        .take_while(move |folder| worktree.is_some_and(|worktree| folder.starts_with(worktree)))
}

fn meaning_in_git(inside: &Path) -> Option<Signal> {
    let is_lock = inside
        .extension()
        .is_some_and(|extension| extension == "lock");
    let first = inside.components().next()?.as_os_str().to_str()?;
    match first {
        _ if is_lock => Some(Signal::GitIsWriting),
        "HEAD" | "packed-refs" | "refs" | "shallow" => Some(Signal::Changed),
        "worktrees" if inside == Path::new("worktrees") || inside.ends_with("HEAD") => {
            Some(Signal::Changed)
        }
        "sequencer" | "rebase-merge" | "rebase-apply" => Some(Signal::GitIsWriting),
        _ if first == INDEX || UNFINISHED.contains(&first) => Some(Signal::Changed),
        _ => None,
    }
}

fn is_fresh(lock: &Path, now: SystemTime) -> bool {
    fs::metadata(lock)
        .and_then(|metadata| metadata.modified())
        .is_ok_and(|written| {
            now.duration_since(written)
                .is_ok_and(|age| age < LONGEST_GIT_COMMAND)
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn worktrees_that_come_and_go_change_the_graph() {
        for (path, meaning) in [
            ("worktrees", Some(Signal::Changed)),
            ("worktrees/linked/HEAD", Some(Signal::Changed)),
            ("worktrees/linked/index", None),
            ("worktrees/linked/HEAD.lock", Some(Signal::GitIsWriting)),
        ] {
            assert_eq!(meaning_in_git(Path::new(path)), meaning, "{path}");
        }
    }
}
