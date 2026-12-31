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
use crate::regular_file::{self, Links};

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
    open_our_lock(lock).is_some()
}

fn open_our_lock(lock: &Path) -> Option<File> {
    let mut file = regular_file::open_to_read(lock, Links::Refuse).ok()?;
    let mut start = [0; MARK_OF_PIRAP.len()];
    let is_the_whole_size = file.metadata().ok()?.len() == MARK_OF_PIRAP.len() as u64;
    let is_ours = is_the_whole_size && file.read_exact(&mut start).is_ok();
    (is_ours && start == MARK_OF_PIRAP).then_some(file)
}

fn hold(mut file: File) -> Option<File> {
    file.try_lock().ok()?;
    file.write_all(MARK_OF_PIRAP).ok()?;
    Some(file)
}

fn remove_a_dead_lock_of_pirap(lock: &Path) -> bool {
    let Some(file) = open_our_lock(lock).filter(|file| file.try_lock().is_ok()) else {
        return false;
    };
    let place = |metadata: fs::Metadata| (metadata.dev(), metadata.ino());
    let opened = file.metadata().map(place).ok();
    let on_disk = lock.symlink_metadata().map(place).ok();
    opened.is_some() && opened == on_disk && fs::remove_file(lock).is_ok()
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::symlink;
    use std::process::Command;
    use std::sync::mpsc::channel;

    use super::*;

    #[test]
    fn only_a_plain_file_with_the_mark_is_a_lock_of_pirap() {
        let folder = tempfile::tempdir().unwrap();
        let folder = folder.path().canonicalize().unwrap();
        let at = |name: &str| folder.join(name);
        fs::write(at("ours"), MARK_OF_PIRAP).unwrap();
        fs::write(at("longer"), [MARK_OF_PIRAP, b"x"].concat()).unwrap();
        fs::write(at("shorter"), &MARK_OF_PIRAP[1..]).unwrap();
        fs::write(at("other"), "DIRC is not Pir").unwrap();
        symlink(at("ours"), at("link")).unwrap();
        fs::create_dir(at("folder")).unwrap();
        let made = Command::new("mkfifo").arg(at("pipe")).status();
        assert!(made.unwrap().success());

        let (sender, answers) = channel();
        let there = folder.clone();
        thread::spawn(move || {
            for name in ["longer", "shorter", "other", "link", "folder", "pipe"] {
                let lock = there.join(name);
                let answer = (
                    is_a_lock_of_pirap(&lock),
                    remove_a_dead_lock_of_pirap(&lock),
                );
                sender.send((name, answer)).unwrap();
            }
        });
        for _ in 0..6 {
            let answer = answers.recv_timeout(Duration::from_secs(20));
            let (name, answer) = answer.expect("nothing waits on a pipe");
            assert_eq!(answer, (false, false), "{name}");
            assert!(at(name).symlink_metadata().is_ok(), "{name}");
        }

        assert!(is_a_lock_of_pirap(&at("ours")));
        let held = File::open(at("ours")).unwrap();
        held.try_lock().unwrap();
        assert!(!remove_a_dead_lock_of_pirap(&at("ours")));
        drop(held);
        let dropped = Instant::now();
        while !remove_a_dead_lock_of_pirap(&at("ours")) {
            let is_early = dropped.elapsed() < Duration::from_secs(10);
            assert!(is_early, "a child of another test holds it only until exec");
            thread::sleep(Duration::from_millis(1));
        }
        assert!(!at("ours").exists());
    }
}
