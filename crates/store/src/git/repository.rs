use std::path::{Path, PathBuf};

use gix::discover::upwards;
use gix::sec::trust::Mapping;
use gix::{Repository, ThreadSafeRepository};
use pirap_application::ports::GitError;

use super::unreadable;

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
    match ThreadSafeRepository::discover_opts(root, upwards::Options::default(), options) {
        Ok(repository) => Ok(Some(repository.to_thread_local())),
        Err(error) if error.is_not_found() && !has_git_entry_above(root) => Ok(None),
        Err(error) => Err(unreadable(error)),
    }
}

fn has_git_entry_above(root: &Path) -> bool {
    root.ancestors()
        .any(|folder| folder.join(".git").symlink_metadata().is_ok())
}
