use std::fs::{File, OpenOptions, TryLockError};
use std::io::{self, ErrorKind};
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;
use std::thread;
use std::time::{Duration, Instant};

use crate::regular_file::{self, Links};

const PATIENCE: Duration = Duration::from_secs(10);
const RETRY_AFTER: Duration = Duration::from_millis(1);

#[derive(Debug)]
#[must_use]
pub(crate) struct FileLock {
    _held_until_dropped: File,
}

impl FileLock {
    pub(crate) fn exclusive(path: &Path, links: Links) -> io::Result<Self> {
        Self::wait_for(open(path, links)?, File::try_lock)
    }

    pub(crate) fn shared(path: &Path, links: Links) -> io::Result<Self> {
        Self::wait_for(open(path, links)?, File::try_lock_shared)
    }

    pub(crate) fn exclusive_now(path: &Path, links: Links) -> io::Result<Option<Self>> {
        Self::now(open(path, links)?)
    }

    pub(crate) fn now(file: File) -> io::Result<Option<Self>> {
        match file.try_lock() {
            Ok(()) => Ok(Some(Self {
                _held_until_dropped: file,
            })),
            Err(TryLockError::WouldBlock) => Ok(None),
            Err(TryLockError::Error(error)) => Err(error),
        }
    }

    pub(crate) fn wait_for(
        file: File,
        try_lock: fn(&File) -> Result<(), TryLockError>,
    ) -> io::Result<Self> {
        let deadline = Instant::now() + PATIENCE;
        loop {
            match try_lock(&file) {
                Ok(()) => {
                    return Ok(Self {
                        _held_until_dropped: file,
                    });
                }
                Err(TryLockError::Error(error)) => return Err(error),
                Err(TryLockError::WouldBlock) if Instant::now() >= deadline => {
                    return Err(ErrorKind::TimedOut.into());
                }
                Err(TryLockError::WouldBlock) => thread::sleep(RETRY_AFTER),
            }
        }
    }
}

fn open(path: &Path, links: Links) -> io::Result<File> {
    let mut options = OpenOptions::new();
    options.write(true).create(true).truncate(false).mode(0o600);
    regular_file::open(path, &mut options, links)
}
