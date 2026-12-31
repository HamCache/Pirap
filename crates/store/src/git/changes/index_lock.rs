use std::fs::{self, File, OpenOptions};
use std::io::{ErrorKind, Read, Write};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, Instant};

use gix::Repository;
use pirap_application::ports::{ChangesError, StopSwitch};
use pirap_domain::RawText;

use super::{Part, unreadable};

const RETRY: Duration = Duration::from_millis(50);
const MARK_OF_PIRAP: &[u8] = b"held by Pirap\n";

pub(super) struct IndexLock {
    index: PathBuf,
    held: Option<File>,
}

impl IndexLock {
    pub(super) fn take(
        repository: &Repository,
        stop: &StopSwitch,
        patience: Duration,
    ) -> Result<Self, ChangesError<RawText>> {
        let named = repository.index_path();
        let index = named.canonicalize().unwrap_or(named);
        let lock = lock_of(&index);
        let started = Instant::now();
        loop {
            match OpenOptions::new().write(true).create_new(true).open(&lock) {
                Ok(file) => {
                    let held = hold(file);
                    if held.is_none() {
                        let _ = fs::remove_file(&lock);
                        return Err(ChangesError::Git(Part::Index.into()));
                    }
                    return Ok(Self { index, held });
                }
                Err(error) if error.kind() == ErrorKind::AlreadyExists => {}
                Err(error) => return Err(unreadable(Part::Index)(error).into()),
            }
            if remove_a_dead_lock_of_pirap(&lock) {
                continue;
            }
            if stop.is_stopped() {
                return Err(ChangesError::Stopped);
            }
            if started.elapsed() >= patience {
                return Err(ChangesError::IndexLocked);
            }
            thread::sleep(RETRY);
        }
    }

    pub(super) fn index(&self) -> &Path {
        &self.index
    }

    pub(super) fn is_held(&self) -> bool {
        self.held.is_some()
    }

    pub(super) fn release(&mut self) {
        if self.held.is_some() {
            let _ = fs::remove_file(lock_of(&self.index));
            self.held = None;
        }
    }
}

impl Drop for IndexLock {
    fn drop(&mut self) {
        self.release();
    }
}

fn lock_of(index: &Path) -> PathBuf {
    let mut name = index.as_os_str().to_owned();
    name.push(".lock");
    name.into()
}

pub(crate) fn is_a_lock_of_pirap(lock: &Path) -> bool {
    let size = lock.symlink_metadata().map(|metadata| metadata.len());
    size.is_ok_and(|size| size == MARK_OF_PIRAP.len() as u64)
        && fs::read(lock).is_ok_and(|content| content == MARK_OF_PIRAP)
}

fn hold(mut file: File) -> Option<File> {
    file.try_lock().ok()?;
    file.write_all(MARK_OF_PIRAP).ok()?;
    Some(file)
}

fn remove_a_dead_lock_of_pirap(lock: &Path) -> bool {
    let Ok(mut file) = File::open(lock) else {
        return false;
    };
    let mut content = Vec::new();
    let is_marked = file.read_to_end(&mut content).is_ok() && content == MARK_OF_PIRAP;
    if !is_marked || file.try_lock().is_err() {
        return false;
    }
    let place = |metadata: fs::Metadata| (metadata.dev(), metadata.ino());
    let opened = file.metadata().map(place).ok();
    let on_disk = lock.symlink_metadata().map(place).ok();
    opened.is_some() && opened == on_disk && fs::remove_file(lock).is_ok()
}
