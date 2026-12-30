use std::fs::{self, DirBuilder, File, OpenOptions};
use std::io::{self, ErrorKind};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::process;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::disk::{Disk, if_present};
use crate::lock::FileLock;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Readers {
    OnlyTheOwner,
    AsTheUserSet,
}

#[derive(Debug, Clone)]
pub(crate) struct Replacer {
    disk: Arc<dyn Disk>,
    temporary: PathBuf,
    in_use: PathBuf,
}

impl Replacer {
    pub(crate) fn new(disk: Arc<dyn Disk>, temporary: PathBuf) -> Self {
        let in_use = temporary.with_extension("lock");
        Self {
            disk,
            temporary,
            in_use,
        }
    }

    pub(crate) fn replace(&self, target: &Path, bytes: &[u8], readers: Readers) -> io::Result<()> {
        create_private_directory(&self.temporary)?;
        let _in_use = FileLock::shared(&self.in_use)?;
        let temporary = self.temporary.join(unique_name());
        let written = self
            .write_temporary(&temporary, target, bytes, readers)
            .and_then(|()| fs::rename(&temporary, target))
            .and_then(|()| sync_parent(target));
        if written.is_err() {
            let _ = fs::remove_file(&temporary);
        }
        written
    }

    fn write_temporary(
        &self,
        temporary: &Path,
        target: &Path,
        bytes: &[u8],
        readers: Readers,
    ) -> io::Result<()> {
        let mode = match readers {
            Readers::OnlyTheOwner => 0o600,
            Readers::AsTheUserSet => 0o666,
        };
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(mode)
            .open(temporary)?;
        if readers == Readers::AsTheUserSet
            && let Some(existing) = if_present(fs::metadata(target))?
        {
            file.set_permissions(existing.permissions())?;
        }
        self.disk.write_all(&mut file, bytes)?;
        file.sync_all()
    }

    pub(crate) fn remove_leftovers(&self) -> io::Result<()> {
        let Some(entries) = if_present(fs::read_dir(&self.temporary))? else {
            return Ok(());
        };
        let Some(_nobody_writes) = FileLock::exclusive_now(&self.in_use)? else {
            return Ok(());
        };
        for entry in entries {
            if_present(fs::remove_file(entry?.path()))?;
        }
        Ok(())
    }
}

fn unique_name() -> String {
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
