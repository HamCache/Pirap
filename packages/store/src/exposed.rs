use std::path::{Path, PathBuf};

use pirap_application::ports::{ExposedFile, StoreError};

use crate::documents::{Entry, entries};
use crate::folder::{DRAFTS, HISTORY, STATE, WorkspaceFolder};

const PRIVATE_ENDINGS: [&str; 2] = ["secret", "local"];

pub(crate) fn exposed_files(folder: &WorkspaceFolder) -> Result<Vec<ExposedFile>, StoreError> {
    match folder.protect() {
        Err(StoreError::DiskFull | StoreError::Permission(_)) => {}
        protected => protected?,
    }
    let pirap = folder.locate("")?;
    let mut files = Vec::new();
    for (name, entry) in entries(&pirap)? {
        let path = pirap.join(&name);
        let is_kept_private = [HISTORY, DRAFTS, STATE].contains(&name.as_str());
        match entry {
            Entry::Folder => collect(&path, is_kept_private, &mut files)?,
            Entry::File if is_private(&name) => files.push(path),
            Entry::File | Entry::Link => {}
        }
    }
    folder.which_git_could_take(&files)
}

fn collect(
    folder: &Path,
    is_kept_private: bool,
    files: &mut Vec<PathBuf>,
) -> Result<(), StoreError> {
    for (name, entry) in entries(folder)? {
        let path = folder.join(&name);
        match entry {
            Entry::Folder if name.eq_ignore_ascii_case(".git") => {}
            Entry::Folder => collect(&path, is_kept_private, files)?,
            Entry::File if is_private(&name) || is_kept_private && holds_values(&name) => {
                files.push(path);
            }
            Entry::File | Entry::Link => {}
        }
    }
    Ok(())
}

fn is_private(name: &str) -> bool {
    let ending = name.rsplit_once('.').map(|(_, ending)| ending);
    ending.is_some_and(|ending| {
        PRIVATE_ENDINGS
            .iter()
            .any(|private| ending.eq_ignore_ascii_case(private))
    })
}

fn holds_values(name: &str) -> bool {
    !name.starts_with('.') && !name.ends_with(".lock")
}
