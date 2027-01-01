use std::collections::{BTreeMap, BTreeSet};
use std::fs;

use pirap_application::ports::{
    FileReaders, FilesOfADocument, LocalChanges, SaveRequest, StoreError, UndoableSave,
};
use pirap_domain::{ContentHash, DocPath};

use super::{FileDocuments, text_of};
use crate::disk::{At, if_present};
use crate::folder::LockName;
use crate::sidecar;

struct Step<'a> {
    file: String,
    from: &'a Option<Vec<u8>>,
    to: &'a Option<Vec<u8>>,
    readers: FileReaders,
}

impl Step<'_> {
    fn back(self) -> Self {
        Self {
            from: self.to,
            to: self.from,
            ..self
        }
    }
}

fn steps<'a>(
    path: &DocPath,
    from: &'a FilesOfADocument,
    to: &'a FilesOfADocument,
) -> impl Iterator<Item = Step<'a>> {
    let step = |file, from, to, readers| Step {
        file,
        from,
        to,
        readers,
    };
    let private = FileReaders::OnlyTheOwner;
    let steps = [
        step(
            path.as_str().to_owned(),
            &from.yaml,
            &to.yaml,
            FileReaders::AsTheUserSet,
        ),
        step(path.secret_file(), &from.secret, &to.secret, private),
        step(path.local_file(), &from.local, &to.local, private),
    ];
    steps.into_iter().filter(|step| step.from != step.to)
}

impl FileDocuments {
    pub(super) fn save_and_look(
        &self,
        request: SaveRequest,
        locals: LocalChanges,
    ) -> Result<UndoableSave, StoreError> {
        let _alone = self.folder.lock(LockName::Documents)?;
        let path = request.path.clone();
        let changes_secrets = request.secrets != Default::default();
        let changes_locals = locals != LocalChanges::default();
        self.refuse_read_only(path.as_str())?;
        if changes_secrets {
            self.refuse_read_only(&path.secret_file())?;
        }
        if changes_locals {
            self.refuse_read_only(&path.local_file())?;
            self.folder.check_private(&path.local_file())?;
        }
        let ours = text_of(&path, &request.document)?.into_bytes();
        let before = self.files_of(&path)?;
        let saved = self.save_alone(request).and_then(|_| {
            let file = path.local_file();
            sidecar::change_locals(&self.folder, &file, locals.set, &locals.remove)?;
            self.files_of(&path)
        });
        match saved {
            Ok(after) => Ok(UndoableSave {
                path,
                before,
                after,
            }),
            Err(error) => {
                if let Ok(now) = self.files_of(&path)
                    && now.yaml.as_ref() == Some(&ours)
                {
                    let _ = self.change_files(&path, &now, &before);
                }
                Err(error)
            }
        }
    }

    pub(super) fn take_back(&self, saved: &UndoableSave) -> Result<(), StoreError> {
        let UndoableSave {
            path,
            before,
            after,
        } = saved;
        let _alone = self.folder.lock(LockName::Documents)?;
        let now = self.files_of(path)?;
        let changed_since = || StoreError::Conflict {
            path: path.clone(),
            on_disk: now.yaml.as_deref().map(ContentHash::of),
        };
        if now.yaml != after.yaml {
            return Err(changed_since());
        }
        let target = FilesOfADocument {
            yaml: before.yaml.clone(),
            secret: self
                .secret_taken_back(&now, saved)?
                .ok_or_else(changed_since)?,
            local: self
                .local_taken_back(&now, saved)?
                .ok_or_else(changed_since)?,
        };
        for step in steps(path, &now, &target) {
            self.refuse_read_only(&step.file)?;
        }
        self.change_files(path, &now, &target)
    }

    fn secret_taken_back(
        &self,
        now: &FilesOfADocument,
        saved: &UndoableSave,
    ) -> Result<Option<Option<Vec<u8>>>, StoreError> {
        if saved.before.secret == saved.after.secret {
            return Ok(Some(now.secret.clone()));
        }
        if now.secret == saved.after.secret {
            return Ok(Some(saved.before.secret.clone()));
        }
        let file = saved.path.secret_file();
        let read = |bytes: &Option<Vec<u8>>| sidecar::secrets_in(&file, bytes.as_deref());
        let (before, after) = (read(&saved.before.secret)?, read(&saved.after.secret)?);
        let mixed = values_taken_back(read(&now.secret)?, &before, &after);
        mixed
            .map(|secrets| sidecar::bytes_of_secrets(&file, &secrets))
            .transpose()
    }

    fn local_taken_back(
        &self,
        now: &FilesOfADocument,
        saved: &UndoableSave,
    ) -> Result<Option<Option<Vec<u8>>>, StoreError> {
        if saved.before.local == saved.after.local {
            return Ok(Some(now.local.clone()));
        }
        if now.local == saved.after.local {
            return Ok(Some(saved.before.local.clone()));
        }
        let file = saved.path.local_file();
        let read = |bytes: &Option<Vec<u8>>| sidecar::locals_in(&file, bytes.as_deref());
        let (before, after) = (read(&saved.before.local)?, read(&saved.after.local)?);
        let mixed = values_taken_back(read(&now.local)?, &before, &after);
        mixed
            .map(|locals| sidecar::bytes_of_locals(&file, &locals))
            .transpose()
    }

    fn files_of(&self, path: &DocPath) -> Result<FilesOfADocument, StoreError> {
        Ok(FilesOfADocument {
            yaml: self.folder.read(path.as_str())?,
            secret: self.folder.read_private(&path.secret_file())?,
            local: self.folder.read_private(&path.local_file())?,
        })
    }

    fn change_files(
        &self,
        path: &DocPath,
        from: &FilesOfADocument,
        to: &FilesOfADocument,
    ) -> Result<(), StoreError> {
        let mut tried = Vec::new();
        for step in steps(path, from, to) {
            let taken = self.take(path, &step);
            tried.push(step);
            if let Err(error) = taken {
                for step in tried.into_iter().rev() {
                    let _ = self.take(path, &step.back());
                }
                return Err(error);
            }
        }
        Ok(())
    }

    fn take(&self, path: &DocPath, step: &Step<'_>) -> Result<(), StoreError> {
        let is_still_there = || {
            if self.folder.read(&step.file)? == *step.from {
                return Ok(());
            }
            let yaml = self.folder.read(path.as_str())?;
            Err(StoreError::Conflict {
                path: path.clone(),
                on_disk: yaml.as_deref().map(ContentHash::of),
            })
        };
        match step.to {
            Some(bytes) => {
                (self.folder).replace_if(&step.file, bytes, step.readers, is_still_there)
            }
            None => {
                is_still_there()?;
                self.folder.remove(&step.file)
            }
        }
    }

    pub(super) fn refuse_read_only(&self, file: &str) -> Result<(), StoreError> {
        let path = self.folder.locate(file)?;
        let found = if_present(fs::metadata(&path)).at(&path)?;
        if found.is_some_and(|found| found.permissions().readonly()) {
            Err(StoreError::Permission(path))
        } else {
            Ok(())
        }
    }
}

fn values_taken_back<K: Ord + Clone, V: PartialEq + Clone>(
    mut now: BTreeMap<K, V>,
    before: &BTreeMap<K, V>,
    after: &BTreeMap<K, V>,
) -> Option<BTreeMap<K, V>> {
    let names: BTreeSet<&K> = before.keys().chain(after.keys()).collect();
    for name in names {
        if before.get(name) == after.get(name) {
            continue;
        }
        if now.get(name) != after.get(name) {
            return None;
        }
        match before.get(name) {
            Some(value) => now.insert(name.clone(), value.clone()),
            None => now.remove(name),
        };
    }
    Some(now)
}
