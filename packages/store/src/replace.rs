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
        self.prepare(target, bytes, readers)?.finish()
    }

    pub(crate) fn prepare<'a>(
        &'a self,
        target: &'a Path,
        bytes: &[u8],
        readers: FileReaders,
    ) -> io::Result<Prepared<'a>> {
        let (folder, in_use) = self.hold()?;
        let temporary = folder.join(temporary_name(target));
        let mut prepared = Prepared::write(&*self.disk, temporary, target, bytes, readers)?;
        prepared._in_use = Some(in_use);
        Ok(prepared)
    }

    pub(crate) fn hold(&self) -> io::Result<(PathBuf, FileLock)> {
        create_private_directory(&self.temporary)?;
        let in_use = FileLock::shared(&self.in_use, self.links)?;
        Ok((self.temporary.clone(), in_use))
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

#[must_use]
pub(crate) struct Prepared<'a> {
    disk: &'a dyn Disk,
    temporary: PathBuf,
    target: &'a Path,
    _in_use: Option<FileLock>,
}

impl<'a> Prepared<'a> {
    pub(crate) fn write(
        disk: &'a dyn Disk,
        temporary: PathBuf,
        target: &'a Path,
        bytes: &[u8],
        readers: FileReaders,
    ) -> io::Result<Self> {
        let prepared = Self {
            disk,
            temporary,
            target,
            _in_use: None,
        };
        write_temporary(
            disk,
            &prepared.temporary,
            target,
            (bytes, readers),
            File::sync_all,
        )?;
        Ok(prepared)
    }

    pub(crate) fn finish(self) -> io::Result<()> {
        fs::rename(&self.temporary, self.target)?;
        self.target
            .parent()
            .map_or(Ok(()), |folder| self.disk.sync_folder(folder))
    }
}

impl Drop for Prepared<'_> {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.temporary);
    }
}

pub(crate) fn write_temporary(
    disk: &dyn Disk,
    temporary: &Path,
    target: &Path,
    (bytes, readers): (&[u8], FileReaders),
    sync: impl Fn(&File) -> io::Result<()>,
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
    sync(&file)
}

pub(crate) fn temporary_name(target: &Path) -> String {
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
