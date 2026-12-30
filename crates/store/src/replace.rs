use std::ffi::OsStr;
use std::fs::{self, DirBuilder, File, OpenOptions};
use std::io::{self, ErrorKind};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::process;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use pirap_application::ports::FileReaders;

use crate::disk::{Disk, if_present};
use crate::lock::FileLock;
use crate::regular_file::Links;

#[derive(Debug, Clone)]
pub(crate) struct Replacer {
    disk: Arc<dyn Disk>,
    temporary: PathBuf,
    in_use: PathBuf,
    links: Links,
}

impl Replacer {
    pub(crate) fn new(disk: Arc<dyn Disk>, temporary: PathBuf, links: Links) -> Self {
        let in_use = temporary.with_extension("lock");
        Self {
            disk,
            temporary,
            in_use,
            links,
        }
    }

    pub(crate) fn replace(
        &self,
        target: &Path,
        bytes: &[u8],
        readers: FileReaders,
    ) -> io::Result<()> {
        create_private_directory(&self.temporary)?;
        let _in_use = FileLock::shared(&self.in_use, self.links)?;
        let temporary = self.temporary.join(temporary_name(target));
        replace_from(&*self.disk, &temporary, target, bytes, readers)
    }

    pub(crate) fn remove_leftovers(&self) -> io::Result<()> {
        let Some(entries) = if_present(fs::read_dir(&self.temporary))? else {
            return Ok(());
        };
        let Some(_nobody_writes) = FileLock::exclusive_now(&self.in_use, self.links)? else {
            return Ok(());
        };
        for entry in entries {
            let entry = entry?;
            if !entry.file_type()?.is_dir() {
                if_present(fs::remove_file(entry.path()))?;
            }
        }
        Ok(())
    }
}

pub(crate) fn replace_from(
    disk: &dyn Disk,
    temporary: &Path,
    target: &Path,
    bytes: &[u8],
    readers: FileReaders,
) -> io::Result<()> {
    let written = write_temporary(disk, temporary, target, bytes, readers)
        .and_then(|()| fs::rename(temporary, target))
        .and_then(|()| sync_parent(target));
    if written.is_err() {
        let _ = fs::remove_file(temporary);
    }
    written
}

fn write_temporary(
    disk: &dyn Disk,
    temporary: &Path,
    target: &Path,
    bytes: &[u8],
    readers: FileReaders,
) -> io::Result<()> {
    let mode = match readers {
        FileReaders::OnlyTheOwner => 0o600,
        FileReaders::AsTheUserSet => 0o666,
    };
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(mode)
        .open(temporary)?;
    if readers == FileReaders::AsTheUserSet
        && let Some(existing) = if_present(fs::metadata(target))?
    {
        file.set_permissions(existing.permissions())?;
    }
    disk.write_all(&mut file, bytes)?;
    file.sync_all()
}

fn temporary_name(target: &Path) -> String {
    let ending = target.extension().and_then(OsStr::to_str);
    ending.map_or_else(unique_name, |ending| format!("{}.{ending}", unique_name()))
}

pub(crate) fn unique_name() -> String {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let since_epoch = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_nanos());
    let number = NEXT.fetch_add(1, Ordering::Relaxed);
    format!("{}-{since_epoch}-{number}", process::id())
}

pub(crate) fn sync_parent(path: &Path) -> io::Result<()> {
    path.parent()
        .map_or(Ok(()), |folder| File::open(folder)?.sync_all())
}

pub(crate) fn create_private_directory(path: &Path) -> io::Result<()> {
    DirBuilder::new().recursive(true).mode(0o700).create(path)
}

pub(crate) fn remove_if_present(path: &Path) -> io::Result<()> {
    match if_present(fs::remove_file(path))? {
        Some(()) => sync_parent(path),
        None => Ok(()),
    }
}

pub(crate) fn remove_empty_directories(from: &Path, up_to: &Path) -> io::Result<()> {
    let mut folder = from;
    while folder.starts_with(up_to) && folder != up_to {
        match fs::remove_dir(folder) {
            Ok(()) => {}
            Err(error) if error.kind() == ErrorKind::NotFound => {}
            Err(error) if error.kind() == ErrorKind::DirectoryNotEmpty => return Ok(()),
            Err(error) => return Err(error),
        }
        let Some(above) = folder.parent() else {
            return Ok(());
        };
        folder = above;
    }
    Ok(())
}
