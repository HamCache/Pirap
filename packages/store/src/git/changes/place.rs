use std::ffi::OsStr;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};

use gix::bstr::{BStr, BString, ByteSlice};
use gix::{ObjectId, Repository};
use pirap_application::ports::GitError;
use pirap_domain::WorkspacePath;
use pirap_domain::changes::belongs_to_the_workspace;

use super::user_config::{Drivers, UserConfig};
use super::{Part, repository, unreadable};

pub(super) fn path_of(path: &BStr) -> &Path {
    Path::new(OsStr::from_bytes(path.as_bytes()))
}

pub(super) fn bytes_of(path: &Path) -> &BStr {
    path.as_os_str().as_bytes().as_bstr()
}

pub(super) struct Place {
    root: PathBuf,
    user: UserConfig,
    pub repository: Repository,
    pub worktree: PathBuf,
    pub drivers: Drivers,
    prefix: BString,
}

impl Place {
    pub(super) fn find(root: &Path, user: &UserConfig) -> Result<Option<Self>, GitError> {
        let Some(mut repository) = repository::open(root)? else {
            return Ok(None);
        };
        let drivers = user.apply(&mut repository);
        let worktree = repository
            .workdir()
            .and_then(|worktree| worktree.canonicalize().ok())
            .ok_or(Part::Worktree)?;
        let real_root = root.canonicalize().map_err(unreadable(Part::Worktree))?;
        let inside = real_root
            .strip_prefix(&worktree)
            .map_err(unreadable(Part::Worktree))?;
        let mut prefix = super::worktree::as_git_spells(&repository, bytes_of(inside));
        if !prefix.is_empty() {
            prefix.push(b'/');
        }
        Ok(Some(Self {
            root: root.to_owned(),
            user: user.clone(),
            repository,
            worktree,
            drivers,
            prefix,
        }))
    }

    pub(super) fn for_another_thread(&self) -> impl Fn() -> Result<Self, GitError> + Sync + use<> {
        let (root, user) = (self.root.clone(), self.user.clone());
        move || Self::find(&root, &user)?.ok_or_else(|| Part::Repository.into())
    }

    pub(super) fn full(&self, path: &WorkspacePath) -> BString {
        self.under(path.as_bytes())
    }

    pub(super) fn under(&self, path: &[u8]) -> BString {
        [self.prefix.as_slice(), path].concat().into()
    }

    pub(super) fn in_workspace(&self, path: &BStr) -> Option<WorkspacePath> {
        let inside = path.strip_prefix(self.prefix.as_slice())?;
        if !belongs_to_the_workspace(inside) {
            return None;
        }
        WorkspacePath::from_bytes(inside).ok()
    }

    pub(super) fn on_disk(&self, path: &BStr) -> PathBuf {
        self.worktree.join(path_of(path))
    }

    pub(super) fn named_for_git(&self, file: &Path) -> PathBuf {
        let usual = self.worktree.join(".git");
        let in_the_usual_folder = || {
            let folder = file.parent()?.canonicalize().ok()?;
            let inside = folder.strip_prefix(&usual).ok()?;
            Some(Path::new(".git").join(inside).join(file.file_name()?))
        };
        in_the_usual_folder().unwrap_or_else(|| file.to_owned())
    }

    pub(super) fn head_tree(&self) -> Result<Option<ObjectId>, GitError> {
        let head = self.repository.head().map_err(unreadable(Part::Head))?;
        if head.is_unborn() {
            return Ok(None);
        }
        let tree = self
            .repository
            .head_tree_id()
            .map_err(unreadable(Part::Commits))?;
        Ok(Some(tree.detach()))
    }
}
