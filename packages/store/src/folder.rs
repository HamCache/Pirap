use std::ffi::OsStr;
use std::fmt;
use std::fs;
use std::io::{ErrorKind, Read};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use pirap_application::ports::{ExposedFile, FileReaders, NotPrivate, StoreError};
use pirap_domain::WorkspaceRoot;

use crate::disk::{At, Disk, if_present};
use crate::git::PrivacyCheck;
use crate::ignore_rules::{self, RepositoryRules};
use crate::lock::FileLock;
use crate::regular_file::{self, Links, is_a_link};
use crate::replace::{
    Replacer, create_private_directory, remove_empty_directories, remove_if_present,
};
use crate::watch::OwnWrites;

pub(crate) const PIRAP: &str = "pirap";
pub(crate) const HISTORY: &str = "history";
pub(crate) const DRAFTS: &str = "drafts";
pub(crate) const STATE: &str = ".state";
const TEMPORARY: &str = "tmp";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum LockName {
    Documents,
    History,
}

impl LockName {
    fn file(self) -> &'static str {
        match self {
            Self::Documents => "documents.lock",
            Self::History => "history.lock",
        }
    }
}

#[derive(Clone)]
pub(crate) struct WorkspaceFolder {
    root: PathBuf,
    disk: Arc<dyn Disk>,
    replacer: Replacer,
    own_writes: Arc<OwnWrites>,
    privacy: Arc<PrivacyCheck>,
}

impl fmt::Debug for WorkspaceFolder {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("WorkspaceFolder").field(&self.root).finish()
    }
}

pub(crate) fn without_links(folder: &Path) -> PathBuf {
    fs::canonicalize(folder).unwrap_or_else(|_| folder.to_owned())
}

impl WorkspaceFolder {
    pub(crate) fn at(
        root: &WorkspaceRoot,
        disk: Arc<dyn Disk>,
        own_writes: Arc<OwnWrites>,
    ) -> Result<Self, StoreError> {
        let given = root.as_path();
        let root = fs::canonicalize(given).at(given)?;
        if !root.is_dir() {
            return Err(StoreError::NotFound(given.to_owned()));
        }
        let temporary = root.join(PIRAP).join(STATE).join(TEMPORARY);
        Ok(Self {
            replacer: Replacer::new(disk.clone(), temporary, Links::Refuse),
            root,
            disk,
            own_writes,
            privacy: Arc::default(),
        })
    }

    pub(crate) fn root(&self) -> &Path {
        &self.root
    }

    pub(crate) fn disk(&self) -> &dyn Disk {
        &*self.disk
    }

    pub(crate) fn locate(&self, relative: &str) -> Result<PathBuf, StoreError> {
        let mut path = self.root.join(PIRAP);
        refuse_link(&path)?;
        for part in relative.split('/').filter(|part| !part.is_empty()) {
            path.push(part);
            refuse_link(&path)?;
        }
        Ok(path)
    }

    pub(crate) fn protect(&self) -> Result<(), StoreError> {
        if !self.root.is_dir() {
            return Err(StoreError::NotFound(self.root.clone()));
        }
        let pirap = self.locate("")?;
        fs::create_dir_all(&pirap).at(&pirap)?;
        let inner = self.locate(ignore_rules::FILE)?;
        ignore_rules::protect_folder(self.disk(), &inner).at(&inner)
    }

    pub(crate) fn protect_repository(&self) -> Result<(), StoreError> {
        RepositoryRules::for_workspace(&self.root).map_or(Ok(()), |rules| {
            rules.write_missing(self.disk()).at(&rules.file)
        })
    }

    pub(crate) fn private_directory(&self, name: &str) -> Result<PathBuf, StoreError> {
        self.protect()?;
        let path = self.locate(name)?;
        create_private_directory(&path).at(&path)?;
        Ok(path)
    }

    pub(crate) fn lock(&self, name: LockName) -> Result<FileLock, StoreError> {
        let path = self.private_directory(STATE)?.join(name.file());
        FileLock::exclusive(&path, Links::Refuse).at(&path)
    }

    pub(crate) fn lock_to_read(&self, name: LockName) -> Result<Option<FileLock>, StoreError> {
        let path = self.locate(STATE)?.join(name.file());
        match FileLock::shared(&path, Links::Refuse) {
            Ok(lock) => Ok(Some(lock)),
            Err(error) if error.kind() == ErrorKind::TimedOut || is_a_link(&error) => {
                Err(error).at(&path)
            }
            Err(_) => Ok(None),
        }
    }

    pub(crate) fn read(&self, relative: &str) -> Result<Option<Vec<u8>>, StoreError> {
        let path = self.locate(relative)?;
        if_present(regular_file::read(&path, Links::Refuse)).at(&path)
    }

    pub(crate) fn read_private(&self, relative: &str) -> Result<Option<Vec<u8>>, StoreError> {
        let path = self.locate(relative)?;
        let Some(mut file) =
            if_present(regular_file::open_to_read(&path, Links::Refuse)).at(&path)?
        else {
            return Ok(None);
        };
        let mode = file.metadata().at(&path)?.permissions().mode();
        if mode & 0o077 != 0 {
            let _ = file.set_permissions(fs::Permissions::from_mode(0o600));
        }
        let mut bytes = Vec::new();
        file.read_to_end(&mut bytes).at(&path)?;
        Ok(Some(bytes))
    }

    pub(crate) fn check_private(&self, relative: &str) -> Result<(), StoreError> {
        self.protect()?;
        self.refuse_if_git_could_take(relative, relative)?;
        let ending = Path::new(relative).extension().and_then(OsStr::to_str);
        let temporary = format!("{STATE}/{TEMPORARY}");
        let file = format!("{temporary}/file.{}", ending.unwrap_or_default());
        self.refuse_if_git_could_take(&file, &temporary)
    }

    pub(crate) fn which_git_could_take(
        &self,
        files: &[PathBuf],
    ) -> Result<Vec<ExposedFile>, StoreError> {
        let found = self.privacy.which_git_could_take(files);
        let named = |(file, reason): (PathBuf, NotPrivate)| ExposedFile {
            file: file
                .strip_prefix(&self.root)
                .unwrap_or(&file)
                .to_string_lossy()
                .into_owned(),
            reason,
        };
        found
            .map(|found| found.into_iter().map(named).collect())
            .map_err(|_| ErrorKind::InvalidData.into())
            .at(&self.root.join(PIRAP))
    }

    fn refuse_if_git_could_take(&self, relative: &str, named: &str) -> Result<(), StoreError> {
        let path = self.locate(relative)?;
        let reason = self.privacy.why_git_could_take(&path);
        match reason
            .map_err(|_| ErrorKind::InvalidData.into())
            .at(&path)?
        {
            None => Ok(()),
            Some(reason) => Err(StoreError::NotPrivate {
                file: format!("{PIRAP}/{named}"),
                reason,
            }),
        }
    }

    pub(crate) fn replace(
        &self,
        relative: &str,
        bytes: &[u8],
        readers: FileReaders,
    ) -> Result<(), StoreError> {
        self.replace_if(relative, bytes, readers, || Ok(()))
    }

    pub(crate) fn keep_aside(
        &self,
        name: impl Fn(u32) -> String,
        bytes: &[u8],
    ) -> Result<(), StoreError> {
        for copy in (1..).map(name) {
            let place = self.locate(&copy)?;
            if if_present(fs::symlink_metadata(&place))
                .at(&place)?
                .is_none()
            {
                return self.replace(&copy, bytes, FileReaders::OnlyTheOwner);
            }
        }
        Ok(())
    }

    pub(crate) fn replace_if(
        &self,
        relative: &str,
        bytes: &[u8],
        readers: FileReaders,
        check_at_the_last_moment: impl FnOnce() -> Result<(), StoreError>,
    ) -> Result<(), StoreError> {
        let target = self.place_for(relative, readers)?;
        self.own_writes.record(relative, Some(bytes), || {
            let prepared = self.replacer.prepare(&target, bytes, readers).at(&target)?;
            check_at_the_last_moment()?;
            prepared.finish().at(&target)
        })
    }

    pub(crate) fn replace_after(
        &self,
        first: impl FnOnce() -> Result<(), StoreError>,
        relative: &str,
        bytes: &[u8],
        readers: FileReaders,
    ) -> Result<(), StoreError> {
        let target = self.place_for(relative, readers)?;
        let prepared = self.replacer.prepare(&target, bytes, readers).at(&target)?;
        first()?;
        self.own_writes
            .record(relative, Some(bytes), || prepared.finish().at(&target))
    }

    pub(crate) fn place_for(
        &self,
        relative: &str,
        readers: FileReaders,
    ) -> Result<PathBuf, StoreError> {
        self.private_directory(STATE)?;
        self.locate(&format!("{STATE}/{TEMPORARY}"))?;
        if relative.starts_with(&format!("{DRAFTS}/")) {
            self.private_directory(DRAFTS)?;
        }
        if readers == FileReaders::OnlyTheOwner {
            self.check_private(relative)?;
        }
        let target = self.locate(relative)?;
        if let Some(folder) = target.parent() {
            fs::create_dir_all(folder).at(folder)?;
        }
        Ok(target)
    }

    pub(crate) fn hold_temporary(&self) -> Result<(PathBuf, FileLock), StoreError> {
        let folder = self.locate(&format!("{STATE}/{TEMPORARY}"))?;
        self.replacer.hold().at(&folder)
    }

    pub(crate) fn rename_as_own(
        &self,
        relative: &str,
        content: Option<&[u8]>,
        (from, to): (&Path, &Path),
        target: &Path,
    ) -> Result<(), StoreError> {
        self.own_writes
            .record(relative, content, || fs::rename(from, to).at(target))
    }

    pub(crate) fn remove(&self, relative: &str) -> Result<(), StoreError> {
        let path = self.locate(relative)?;
        self.own_writes
            .record(relative, None, || remove_if_present(&path).at(&path))
    }

    pub(crate) fn remove_empty_directories(
        &self,
        around: &str,
        up_to: &str,
    ) -> Result<(), StoreError> {
        let up_to = self.locate(up_to)?;
        self.locate(around)?.parent().map_or(Ok(()), |folder| {
            remove_empty_directories(folder, &up_to).at(folder)
        })
    }

    pub(crate) fn remove_leftovers(&self) -> Result<(), StoreError> {
        let state = self.locate(&format!("{STATE}/{TEMPORARY}"))?;
        self.replacer.remove_leftovers().at(&state)
    }
}

fn refuse_link(path: &Path) -> Result<(), StoreError> {
    match if_present(fs::symlink_metadata(path)).at(path)? {
        Some(metadata) if metadata.is_symlink() => Err(StoreError::Symlink(path.to_owned())),
        Some(_) | None => Ok(()),
    }
}
