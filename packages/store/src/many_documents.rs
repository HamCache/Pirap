use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, Permissions};
use std::os::unix::fs::PermissionsExt;
use std::sync::Arc;

use pirap_application::ports::{
    AsRead, CertificatePaths, FilesBefore, ManyChanges, NewContent, NewText, PrivateFiles,
    PrivateValues, SharedFilesBefore, StoreError,
};
use pirap_domain::{ContentHash, DocPath, Document};

use crate::disk::At;
use crate::documents::ClearedFile;
use crate::folder::{LockName, WorkspaceFolder};
use crate::format::{Formats, unreadable};
use crate::many_files::{self, FileChange, conflict};
use crate::order_text::with_only_the_order_changed;
use crate::{certificates, sidecar, yaml};

struct ChangedFiles {
    folder: WorkspaceFolder,
    changes: Vec<FileChange>,
}

impl FilesBefore for ChangedFiles {
    fn put_back(&self) -> Result<(), StoreError> {
        let _alone = self.folder.lock(LockName::Documents)?;
        let back: Vec<FileChange> = self.changes.iter().map(FileChange::reversed).collect();
        for one in back.iter().filter(|one| !one.is_needed()) {
            one.check_it_is_as_before(&self.folder)?;
        }
        many_files::change(&self.folder, &back)
    }
}

pub(crate) fn change(
    folder: &WorkspaceFolder,
    formats: &Formats,
    changes: &ManyChanges,
) -> Result<SharedFilesBefore, StoreError> {
    let _ = folder.protect_repository();
    let mut plan = Plan {
        folder,
        formats,
        moved: changes.removals.iter().map(|(path, _)| path).collect(),
        as_read: BTreeMap::new(),
        files: Vec::new(),
    };
    for read in &changes.as_read {
        plan.check_it_is_as_read(read)?;
    }
    for new in &changes.writes {
        plan.write(new)?;
    }
    for (path, private) in &changes.removals {
        plan.remove(path, *private)?;
    }
    let files = plan.files;
    many_files::change(folder, &files)?;
    Ok(Arc::new(ChangedFiles {
        folder: folder.clone(),
        changes: files
            .into_iter()
            .filter(|one| one.is_needed() || one.before.is_none())
            .collect(),
    }))
}

struct Plan<'a> {
    folder: &'a WorkspaceFolder,
    formats: &'a Formats,
    moved: BTreeSet<&'a DocPath>,
    as_read: BTreeMap<&'a DocPath, Vec<u8>>,
    files: Vec<FileChange>,
}

impl<'a> Plan<'a> {
    fn check_it_is_as_read(&mut self, read: &'a AsRead) -> Result<(), StoreError> {
        let AsRead {
            path,
            hash,
            private,
        } = read;
        let bytes = self.folder.read(path.as_str())?;
        let bytes = bytes.filter(|bytes| ContentHash::of(bytes) == *hash);
        let bytes = bytes.ok_or_else(|| conflict(self.folder, path))?;
        self.formats.refuse_newer(path.as_str(), &bytes)?;
        let secrets = sidecar::load_secrets(self.folder, &path.secret_file())?;
        let locals = sidecar::load_locals(self.folder, &path.local_file())?;
        if (&secrets, &locals) != (&private.secrets, &private.locals) {
            return Err(conflict(self.folder, path));
        }
        self.as_read.insert(path, bytes);
        Ok(())
    }

    fn write(&mut self, new: &NewContent) -> Result<(), StoreError> {
        let path = &new.path;
        let (secret_file, local_file) = (path.secret_file(), path.local_file());
        let before = self.as_read.get(path).cloned();
        let is_new = before.is_none();
        let secret_before = self.folder.read_private(&secret_file)?;
        let local_before = self.folder.read_private(&local_file)?;
        let mut secrets = sidecar::load_secrets(self.folder, &secret_file)?;
        let mut locals = sidecar::load_locals(self.folder, &local_file)?;
        if is_new {
            let PrivateValues {
                secrets: known_secrets,
                locals: known_locals,
            } = &new.beside;
            let is_free = self.folder.read(path.as_str())?.is_none()
                && (secret_before.is_none() || !known_secrets.is_empty())
                && (local_before.is_none() || !known_locals.is_empty())
                && (&secrets, &locals) == (known_secrets, known_locals);
            if !is_free {
                return Err(conflict(self.folder, path));
            }
        }
        let is_another_secret = new
            .secrets
            .iter()
            .any(|(slot, value)| secrets.get(slot).is_some_and(|there| there != value));
        let is_another_local = new
            .locals
            .iter()
            .any(|(name, value)| locals.get(name).is_some_and(|there| there != value));
        if is_another_secret || is_another_local {
            return Err(conflict(self.folder, path));
        }

        if new.secrets.keys().any(|slot| !secrets.contains_key(slot)) {
            secrets.extend(new.secrets.clone());
            let text = sidecar::secret_text(&secret_file, &secrets)?;
            self.put(path, secret_file, secret_before, Some(text.into_bytes()));
        } else if is_new {
            self.put(path, secret_file, secret_before.clone(), secret_before);
        }
        if new.locals.keys().any(|name| !locals.contains_key(name)) {
            locals.extend(new.locals.clone());
            let text = sidecar::local_text(&local_file, &locals)?;
            self.put(path, local_file, local_before, Some(text.into_bytes()));
        } else if is_new {
            self.put(path, local_file, local_before.clone(), local_before);
        }
        if let Some(source) = new.as_open_as.as_ref().filter(|_| is_new) {
            self.take_the_certificates_along(source, path)?;
        }
        let text = self.text_of(new, before.as_deref())?;
        let permissions = new
            .as_open_as
            .as_ref()
            .map(|other| self.permissions_of(other));
        self.files.push(FileChange {
            document: path.clone(),
            file: path.to_string(),
            before,
            after: Some(text),
            permissions: permissions.transpose()?,
        });
        Ok(())
    }

    fn take_the_certificates_along(
        &mut self,
        source: &DocPath,
        path: &DocPath,
    ) -> Result<(), StoreError> {
        let (Some(from), Some(to)) = (source.certificates_file(), path.certificates_file()) else {
            return Ok(());
        };
        let list = self.folder.read_private(&from)?;
        let before = self.folder.read_private(&to)?;
        let taken = match certificates::paths_in(&from, list.as_deref()) {
            Err(StoreError::Parse { .. }) if !self.moved.contains(source) => {
                CertificatePaths::new()
            }
            Err(StoreError::Parse { .. }) if before.is_none() => {
                self.put(path, to, None, list);
                return Ok(());
            }
            read => read?,
        };
        if taken.is_empty() {
            self.put(path, to, before.clone(), before);
            return Ok(());
        }
        let mut paths = certificates::paths_in(&to, before.as_deref())?;
        paths.extend(taken);
        let after = certificates::bytes_of(&to, &paths)?;
        self.put(path, to, before, Some(after));
        Ok(())
    }

    fn text_of(&self, new: &NewContent, before: Option<&[u8]>) -> Result<Vec<u8>, StoreError> {
        let path = &new.path;
        match &new.text {
            NewText::CopyOf(source) => {
                let copied = self.as_read.get(source).cloned();
                copied.ok_or_else(|| conflict(self.folder, source))
            }
            NewText::Written(document) => {
                let kept =
                    before.and_then(|before| self.order_changed_in(path, before, document.get()));
                let whole = || {
                    yaml::write(&ClearedFile(document))
                        .map_err(|error| unreadable(path.as_str(), error))
                };
                Ok(kept.map_or_else(whole, Ok)?.into_bytes())
            }
        }
    }

    fn order_changed_in(&self, path: &DocPath, before: &[u8], wanted: &Document) -> Option<String> {
        let text = yaml::text(before).ok()?;
        let current = self
            .formats
            .upgraded(path.as_str(), path.kind(), text)
            .ok()?;
        with_only_the_order_changed(path.kind(), &current, wanted)
    }

    fn remove(&mut self, path: &DocPath, private: PrivateFiles) -> Result<(), StoreError> {
        let before = self.as_read.get(path).cloned();
        let before = before.ok_or_else(|| conflict(self.folder, path))?;
        self.files.push(FileChange {
            document: path.clone(),
            file: path.to_string(),
            before: Some(before),
            after: None,
            permissions: Some(self.permissions_of(path)?),
        });
        if private == PrivateFiles::Remove {
            for file in path.private_files() {
                let before = self.folder.read_private(&file)?;
                self.put(path, file, before, None);
            }
        }
        Ok(())
    }

    fn put(
        &mut self,
        document: &DocPath,
        file: String,
        before: Option<Vec<u8>>,
        after: Option<Vec<u8>>,
    ) {
        self.files.push(FileChange {
            document: document.clone(),
            file,
            before,
            after,
            permissions: None,
        });
    }

    fn permissions_of(&self, path: &DocPath) -> Result<Permissions, StoreError> {
        let file = self.folder.locate(path.as_str())?;
        let permissions = fs::metadata(&file).at(&file)?.permissions();
        Ok(Permissions::from_mode(permissions.mode() & 0o777))
    }
}
