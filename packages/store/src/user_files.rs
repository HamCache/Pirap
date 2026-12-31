use std::fs;
use std::io::{self, ErrorKind, Read};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use pirap_application::ports::{ExternalFileError, ExternalFiles, FileReaders};
use pirap_domain::env_file::MAX_IMPORT_BYTES;
use pirap_domain::{SecretValue, WorkspaceRoot};

use crate::disk::{Disk, RealDisk, if_present, is_full, is_refused};
use crate::export_folder::{self, ExportFolder};
use crate::regular_file;
use crate::replace::Prepared;
use crate::source_file::{SourceFile, SourceRoot};

#[derive(Debug, Clone)]
pub struct UserFiles {
    disk: Arc<dyn Disk>,
}

impl Default for UserFiles {
    fn default() -> Self {
        Self::on_disk(Arc::new(RealDisk))
    }
}

impl UserFiles {
    const LIMIT: u64 = MAX_IMPORT_BYTES as u64;

    pub fn on_disk(disk: Arc<dyn Disk>) -> Self {
        Self { disk }
    }
}

fn error_at(path: &Path) -> impl Fn(io::Error) -> ExternalFileError + '_ {
    |error| match error.kind() {
        kind if is_full(kind) => ExternalFileError::DiskFull,
        kind if is_refused(kind) => ExternalFileError::Permission(path.to_owned()),
        ErrorKind::NotFound | ErrorKind::NotADirectory => {
            ExternalFileError::NotFound(path.to_owned())
        }
        kind => ExternalFileError::Io {
            path: path.to_owned(),
            kind,
        },
    }
}

fn check_is_a_file(path: &Path, metadata: &fs::Metadata) -> Result<(), ExternalFileError> {
    if metadata.is_file() {
        return Ok(());
    }
    let kind = if metadata.is_dir() {
        ErrorKind::IsADirectory
    } else {
        ErrorKind::InvalidInput
    };
    Err(error_at(path)(kind.into()))
}

impl ExternalFiles for UserFiles {
    fn read_text(
        &self,
        path: &Path,
        workspace: &WorkspaceRoot,
    ) -> Result<SecretValue, ExternalFileError> {
        let failed = error_at(path);
        let found = SourceRoot::of(workspace.as_path())
            .and_then(|root| root.find(path))
            .map_err(&failed)?;
        let SourceFile::At { path: real, links } = found else {
            return Err(ExternalFileError::OutsideWorkspace(path.to_owned()));
        };
        let file = regular_file::open_to_read(&real, links).map_err(&failed)?;
        let mut bytes = Vec::new();
        file.take(Self::LIMIT + 1)
            .read_to_end(&mut bytes)
            .map_err(&failed)?;
        if bytes.len() > MAX_IMPORT_BYTES {
            return Err(ExternalFileError::TooLarge {
                path: path.to_owned(),
                limit_bytes: Self::LIMIT,
            });
        }
        String::from_utf8(bytes)
            .map(SecretValue::new)
            .map_err(|_| ExternalFileError::NotText(path.to_owned()))
    }

    fn real_file(&self, path: &Path) -> Result<PathBuf, ExternalFileError> {
        let failed = error_at(path);
        let real = fs::canonicalize(path).map_err(&failed)?;
        check_is_a_file(path, &fs::metadata(&real).map_err(&failed)?)?;
        Ok(real)
    }

    fn write_whole_file(
        &self,
        path: &Path,
        text: &SecretValue,
        readers: FileReaders,
    ) -> Result<(), ExternalFileError> {
        let failed = error_at(path);
        let existing = if_present(fs::metadata(path)).map_err(&failed)?;
        let target: PathBuf = match &existing {
            Some(metadata) => {
                check_is_a_file(path, metadata)?;
                fs::canonicalize(path).map_err(&failed)?
            }
            None => path.to_owned(),
        };
        if let Some(folder) = target.parent() {
            export_folder::remove_leftovers(folder);
        }
        let bytes = text.expose().as_bytes();
        ExportFolder::beside(&target, &*self.disk)
            .and_then(|folder| {
                Prepared::write(&*self.disk, folder.contents(), &target, bytes, readers)?.finish()
            })
            .map_err(&failed)
    }
}
