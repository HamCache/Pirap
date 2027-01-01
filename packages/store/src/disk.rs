use std::fmt;
use std::fs::File;
use std::io::{self, ErrorKind, Write};
use std::path::Path;

use pirap_application::ports::{AppStoreError, HistoryError, StoreError};

use crate::regular_file::is_a_link;

pub trait Disk: fmt::Debug + Send + Sync {
    fn write_all(&self, file: &mut File, bytes: &[u8]) -> io::Result<()>;

    fn sync_folder(&self, folder: &Path) -> io::Result<()> {
        File::open(folder)?.sync_all()
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub struct RealDisk;

impl Disk for RealDisk {
    fn write_all(&self, file: &mut File, bytes: &[u8]) -> io::Result<()> {
        file.write_all(bytes)
    }
}

pub(crate) fn is_full(kind: ErrorKind) -> bool {
    matches!(kind, ErrorKind::StorageFull | ErrorKind::QuotaExceeded)
}

pub(crate) fn is_refused(kind: ErrorKind) -> bool {
    matches!(
        kind,
        ErrorKind::PermissionDenied | ErrorKind::ReadOnlyFilesystem
    )
}

pub(crate) trait At<T> {
    fn at(self, path: &Path) -> Result<T, StoreError>;
}

impl<T> At<T> for io::Result<T> {
    fn at(self, path: &Path) -> Result<T, StoreError> {
        self.map_err(|error| match error.kind() {
            _ if is_a_link(&error) => StoreError::Symlink(path.to_owned()),
            kind if is_full(kind) => StoreError::DiskFull,
            kind if is_refused(kind) => StoreError::Permission(path.to_owned()),
            ErrorKind::NotFound => StoreError::NotFound(path.to_owned()),
            kind => StoreError::Io {
                path: path.to_owned(),
                kind,
            },
        })
    }
}

pub(crate) fn history_error(path: &Path, kind: ErrorKind) -> HistoryError {
    if is_refused(kind) {
        HistoryError::Permission(path.to_owned())
    } else {
        HistoryError::Io {
            path: path.to_owned(),
            kind,
        }
    }
}

pub(crate) fn app_error(path: &Path, kind: ErrorKind) -> AppStoreError {
    if is_full(kind) {
        AppStoreError::DiskFull
    } else if is_refused(kind) {
        AppStoreError::Permission(path.to_owned())
    } else {
        AppStoreError::Io {
            path: path.to_owned(),
            kind,
        }
    }
}

pub(crate) fn if_present<T>(result: io::Result<T>) -> io::Result<Option<T>> {
    match result {
        Ok(value) => Ok(Some(value)),
        Err(error) if matches!(error.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory) => {
            Ok(None)
        }
        Err(error) => Err(error),
    }
}
