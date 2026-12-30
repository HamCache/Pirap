use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::{fs, io};

use gix::Repository;
use pirap_application::ports::GitError;

use super::{Part, unreadable};

const FILE: &str = ".gitignore";

pub(super) fn any_uncommitted(
    repository: &Repository,
    root: &Path,
    wanted: &BTreeSet<String>,
) -> Result<bool, GitError> {
    let Some(worktree) = repository.workdir() else {
        return Ok(false);
    };
    let worktree = worktree
        .canonicalize()
        .map_err(unreadable(Part::IgnoreFile))?;
    let root = root.canonicalize().map_err(unreadable(Part::IgnoreFile))?;
    for folder in root.ancestors().take_while(|at| at.starts_with(&worktree)) {
        let file = folder.join(FILE);
        let on_disk = match fs::read(&file) {
            Ok(bytes) => lines(&bytes, wanted),
            Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
            Err(_) => return Err(Part::IgnoreFile.into()),
        };
        let in_repository = file
            .strip_prefix(&worktree)
            .map_err(unreadable(Part::IgnoreFile))?
            .to_path_buf();
        if !on_disk.is_subset(&committed_lines(repository, &in_repository, wanted)?) {
            return Ok(true);
        }
    }
    Ok(false)
}

fn committed_lines(
    repository: &Repository,
    file: &PathBuf,
    wanted: &BTreeSet<String>,
) -> Result<BTreeSet<String>, GitError> {
    let head = repository.head().map_err(unreadable(Part::IgnoreFile))?;
    if head.is_unborn() {
        return Ok(BTreeSet::new());
    }
    let tree = repository
        .head_tree()
        .map_err(unreadable(Part::IgnoreFile))?;
    let Some(entry) = tree
        .lookup_entry_by_path(file)
        .map_err(unreadable(Part::IgnoreFile))?
    else {
        return Ok(BTreeSet::new());
    };
    let object = entry.object().map_err(unreadable(Part::IgnoreFile))?;
    Ok(lines(&object.data, wanted))
}

fn lines(bytes: &[u8], wanted: &BTreeSet<String>) -> BTreeSet<String> {
    String::from_utf8_lossy(bytes)
        .lines()
        .map(str::trim)
        .filter(|line| wanted.contains(*line))
        .map(str::to_owned)
        .collect()
}
