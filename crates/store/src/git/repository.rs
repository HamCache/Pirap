use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use gix::discover::upwards;
use gix::sec::trust::Mapping;
use gix::{Repository, ThreadSafeRepository};
use pirap_application::ports::GitError;

use super::Part;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct GitFolders {
    pub own: PathBuf,
    pub shared: PathBuf,
}

impl GitFolders {
    pub(crate) fn find(root: &Path) -> Option<Self> {
        let repository = open(root).ok()??;
        Some(Self {
            own: repository.git_dir().canonicalize().ok()?,
            shared: repository.common_dir().canonicalize().ok()?,
        })
    }
}

pub(super) fn open(root: &Path) -> Result<Option<Repository>, GitError> {
    let isolated = || gix::open::Options::isolated();
    let options = Mapping {
        full: isolated(),
        reduced: isolated(),
    };
    let only_through_a_git_entry = upwards::Options {
        dot_git_only: true,
        ..upwards::Options::default()
    };
    match ThreadSafeRepository::discover_opts(root, only_through_a_git_entry, options) {
        Ok(repository) => {
            let repository = repository.to_thread_local();
            if uses_reftables(&repository) {
                return Err(Part::Reftables.into());
            }
            Ok(Some(repository))
        }
        Err(error) if error.is_not_found() && worktree_around(root).is_none() => Ok(None),
        Err(_) => Err(Part::Repository.into()),
    }
}

fn uses_reftables(repository: &Repository) -> bool {
    let config = repository.config_snapshot();
    let format = config.string("extensions.refStorage");
    format.is_some_and(|format| format.eq_ignore_ascii_case(b"reftable"))
}

pub(crate) fn kind_of_failure(error: &GitError) -> ErrorKind {
    if *error == Part::Reftables.into() {
        ErrorKind::Unsupported
    } else {
        ErrorKind::InvalidData
    }
}

pub(crate) fn worktree_around(folder: &Path) -> Option<&Path> {
    folder
        .ancestors()
        .find(|folder| folder.join(".git").symlink_metadata().is_ok())
}
