use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use pirap_application::ports::{FileReaders, StoreError};
use pirap_domain::{ContentHash, DocPath};

use crate::disk::At;
use crate::folder::WorkspaceFolder;
use crate::lock::FileLock;
use crate::replace::{remove_if_present, temporary_name, write_temporary};

#[derive(Clone)]
pub(crate) struct FileChange {
    pub document: DocPath,
    pub file: String,
    pub before: Option<Vec<u8>>,
    pub after: Option<Vec<u8>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Turn {
    WriteSecrets,
    WriteLocalValues,
    WriteDocuments,
    RemoveDocuments,
    RemovePrivateFiles,
}

impl FileChange {
    pub fn is_needed(&self) -> bool {
        self.before != self.after
    }

    pub fn reversed(&self) -> Self {
        Self {
            before: self.after.clone(),
            after: self.before.clone(),
            ..self.clone()
        }
    }

    fn turn(&self) -> Turn {
        let is_secret = self.file.ends_with(".secret");
        let is_local = self.file.ends_with(".local");
        match (&self.after, is_secret, is_local) {
            (Some(_), true, _) => Turn::WriteSecrets,
            (Some(_), _, true) => Turn::WriteLocalValues,
            (Some(_), _, _) => Turn::WriteDocuments,
            (None, false, false) => Turn::RemoveDocuments,
            (None, _, _) => Turn::RemovePrivateFiles,
        }
    }

    fn readers(&self) -> FileReaders {
        match self.turn() {
            Turn::WriteDocuments | Turn::RemoveDocuments => FileReaders::AsTheUserSet,
            Turn::WriteSecrets | Turn::WriteLocalValues | Turn::RemovePrivateFiles => {
                FileReaders::OnlyTheOwner
            }
        }
    }

    fn check_it_is_as_before(&self, folder: &WorkspaceFolder) -> Result<(), StoreError> {
        if folder.read(&self.file)? == self.before {
            Ok(())
        } else {
            Err(conflict(folder, &self.document))
        }
    }
}

pub(crate) fn conflict(folder: &WorkspaceFolder, document: &DocPath) -> StoreError {
    let on_disk = folder.read(document.as_str()).ok().flatten();
    StoreError::Conflict {
        path: document.clone(),
        on_disk: on_disk.map(|bytes| ContentHash::of(&bytes)),
    }
}

pub(crate) fn change(folder: &WorkspaceFolder, changes: &[FileChange]) -> Result<(), StoreError> {
    let changes = in_a_safe_order(changes);
    for one in &changes {
        one.check_it_is_as_before(folder)?;
    }
    let mut batch = Batch::start(folder)?;
    let staged = changes
        .into_iter()
        .map(|one| batch.stage(one))
        .collect::<Result<Vec<_>, _>>()?;
    for one in staged {
        batch.put_in_place(one)?;
    }
    batch.finish()
}

fn in_a_safe_order(changes: &[FileChange]) -> Vec<&FileChange> {
    let mut changes: Vec<_> = changes.iter().filter(|one| one.is_needed()).collect();
    changes.sort_by_key(|one| one.turn());
    changes
}

struct Staged<'a> {
    change: &'a FileChange,
    target: PathBuf,
    new: PathBuf,
    old: PathBuf,
}

struct Batch<'a> {
    folder: &'a WorkspaceFolder,
    temporary: PathBuf,
    leftovers: Vec<PathBuf>,
    new_files: Vec<&'a FileChange>,
    done: Vec<Staged<'a>>,
    is_finished: bool,
    _in_use: FileLock,
}

impl<'a> Batch<'a> {
    fn start(folder: &'a WorkspaceFolder) -> Result<Self, StoreError> {
        folder.protect()?;
        let (temporary, in_use) = folder.hold_temporary()?;
        Ok(Self {
            folder,
            temporary,
            leftovers: Vec::new(),
            new_files: Vec::new(),
            done: Vec::new(),
            is_finished: false,
            _in_use: in_use,
        })
    }

    fn temporary_for(&mut self, target: &Path) -> PathBuf {
        let path = self.temporary.join(temporary_name(target));
        self.leftovers.push(path.clone());
        path
    }

    fn stage(&mut self, change: &'a FileChange) -> Result<Staged<'a>, StoreError> {
        let folder = self.folder;
        let readers = change.readers();
        if change.before.is_none() {
            self.new_files.push(change);
        }
        let target = match &change.after {
            Some(_) => folder.place_for(&change.file, readers)?,
            None => folder.locate(&change.file)?,
        };
        let staged = Staged {
            change,
            new: self.temporary_for(&target),
            old: self.temporary_for(&target),
            target,
        };
        if let Some(after) = &change.after {
            let write = |to: &Path, bytes: &[u8]| {
                write_temporary(folder.disk(), to, &staged.target, bytes, readers)
                    .at(&staged.target)
            };
            write(&staged.new, after)?;
            if let Some(before) = &change.before {
                write(&staged.old, before)?;
            }
        }
        Ok(staged)
    }

    fn put_in_place(&mut self, staged: Staged<'a>) -> Result<(), StoreError> {
        let change = staged.change;
        change.check_it_is_as_before(self.folder)?;
        let from_and_to = match &change.after {
            Some(_) => (staged.new.as_path(), staged.target.as_path()),
            None => (staged.target.as_path(), staged.old.as_path()),
        };
        self.folder
            .rename_as_own(&change.file, change.after.as_deref(), from_and_to)?;
        self.done.push(staged);
        Ok(())
    }

    fn finish(mut self) -> Result<(), StoreError> {
        let folders: BTreeSet<&Path> = self
            .done
            .iter()
            .filter_map(|staged| staged.target.parent())
            .collect();
        for folder in folders {
            self.folder.disk().sync_folder(folder).at(folder)?;
        }
        self.is_finished = true;
        for staged in &self.done {
            if staged.change.after.is_none() {
                self.forget_empty_folders(staged.change);
            }
        }
        Ok(())
    }

    fn forget_empty_folders(&self, change: &FileChange) {
        let _ = self.folder.remove_empty_directories(&change.file, "");
    }

    fn undo(&self, staged: &Staged<'_>) {
        let change = staged.change;
        let _ = match &change.before {
            Some(before) => {
                let back = (staged.old.as_path(), staged.target.as_path());
                self.folder.rename_as_own(&change.file, Some(before), back)
            }
            None => self.folder.remove(&change.file),
        };
    }
}

impl Drop for Batch<'_> {
    fn drop(&mut self) {
        if !self.is_finished {
            for staged in self.done.iter().rev() {
                self.undo(staged);
            }
            for change in &self.new_files {
                self.forget_empty_folders(change);
            }
        }
        for path in &self.leftovers {
            let _ = remove_if_present(path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn secrets_are_written_first_and_removed_last() {
        let change = |file: &str, is_written: bool| FileChange {
            document: DocPath::globals(),
            file: file.to_owned(),
            before: (!is_written).then(Vec::new),
            after: is_written.then(Vec::new),
        };
        let changes = [
            change("a.local", false),
            change("a.yaml", false),
            change("a.secret", false),
            change("b.yaml", true),
            change("collection.yaml", true),
            change("b.local", true),
            change("b.secret", true),
        ];
        let changes = in_a_safe_order(&changes);
        let files: Vec<&str> = changes.iter().map(|change| &*change.file).collect();
        assert_eq!(
            files[..4],
            ["b.secret", "b.local", "b.yaml", "collection.yaml"]
        );
        assert_eq!(files[4..], ["a.yaml", "a.local", "a.secret"]);
    }
}
