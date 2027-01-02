use std::fs;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime};

const OF_A_COMMIT: &str = "pirap-commit-";
const INDEX: &str = "index";
const AFTER_COMMIT: &str = "after-commit";
const FILES: [&str; 4] = [INDEX, "index.lock", "trace", AFTER_COMMIT];
const OLD: Duration = Duration::from_secs(24 * 60 * 60);

pub(super) struct Workbench {
    folder: PathBuf,
    pub index: PathBuf,
    pub trace: PathBuf,
    pub after_commit: PathBuf,
}

impl Workbench {
    pub(super) fn in_folder(git: &Path) -> io::Result<Self> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        remove_what_a_crash_left(git);
        loop {
            let number = NEXT.fetch_add(1, Ordering::Relaxed);
            let folder = git.join(format!("{OF_A_COMMIT}{}-{number}", std::process::id()));
            match fs::create_dir(&folder) {
                Err(error) if error.kind() == ErrorKind::AlreadyExists => {}
                made => {
                    return made.map(|()| Self {
                        index: folder.join(INDEX),
                        trace: folder.join("trace"),
                        after_commit: folder.join(AFTER_COMMIT),
                        folder,
                    });
                }
            }
        }
    }
}

impl Drop for Workbench {
    fn drop(&mut self) {
        remove(&self.folder);
    }
}

fn remove(folder: &Path) {
    for file in FILES {
        let _ = fs::remove_file(folder.join(file));
    }
    let _ = fs::remove_dir(folder);
}

fn remove_what_a_crash_left(git: &Path) {
    let Ok(entries) = fs::read_dir(git) else {
        return;
    };
    for entry in entries.filter_map(Result::ok) {
        let is_old = || {
            let written = entry.metadata().and_then(|metadata| metadata.modified());
            let age = written.map(|written| SystemTime::now().duration_since(written));
            age.is_ok_and(|age| age.is_ok_and(|age| age > OLD))
        };
        if entry.file_name().to_str().is_some_and(is_our_name)
            && is_old()
            && holds_only_our_files(&entry)
        {
            remove(&entry.path());
        }
    }
}

fn is_our_name(name: &str) -> bool {
    let numbers = name
        .strip_prefix(OF_A_COMMIT)
        .and_then(|rest| rest.split_once('-'));
    let is_a_number = |text: &str| !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit());
    numbers.is_some_and(|(process, number)| is_a_number(process) && is_a_number(number))
}

fn holds_only_our_files(entry: &fs::DirEntry) -> bool {
    if !entry.file_type().is_ok_and(|kind| kind.is_dir()) {
        return false;
    }
    fs::read_dir(entry.path()).is_ok_and(|mut files| {
        files.all(|file| {
            file.is_ok_and(|file| {
                let is_known = FILES.iter().any(|known| file.file_name() == *known);
                is_known && file.file_type().is_ok_and(|kind| kind.is_file())
            })
        })
    })
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::symlink;
    use std::process::Command;

    use super::*;

    fn make_old(file: &Path) {
        let long_ago = SystemTime::now() - 2 * OLD;
        fs::File::open(file)
            .unwrap()
            .set_modified(long_ago)
            .unwrap();
    }

    #[test]
    fn only_our_own_old_folders_are_removed() {
        let git = tempfile::tempdir().unwrap();
        let elsewhere = tempfile::tempdir().unwrap();
        let at = |name: &str| git.path().join(name);
        let folders = [
            ("pirap-commit-1-0", "index"),
            ("pirap-commit-1-1", "theirs"),
            ("pirap-commit-x-1", "index"),
            ("pirap-commit-1", "index"),
            ("other", "index"),
        ];
        for (folder, file) in folders {
            fs::create_dir(at(folder)).unwrap();
            fs::write(at(folder).join(file), "x").unwrap();
            make_old(&at(folder));
        }
        fs::write(at("pirap-commit-1-1").join(INDEX), "x").unwrap();
        make_old(&at("pirap-commit-1-1"));
        fs::create_dir(at("pirap-commit-2-0")).unwrap();
        fs::write(elsewhere.path().join("index"), "x").unwrap();
        make_old(elsewhere.path());
        symlink(elsewhere.path(), at("pirap-commit-3-0")).unwrap();
        let touched = Command::new("touch")
            .args(["-h", "-t", "202001010000"])
            .arg(at("pirap-commit-3-0"))
            .status();
        assert!(touched.unwrap().success());
        fs::write(at("pirap-commit-4-0"), "a file").unwrap();
        make_old(&at("pirap-commit-4-0"));

        drop(Workbench::in_folder(git.path()).unwrap());
        assert!(!at("pirap-commit-1-0").exists());
        for (folder, file) in &folders[1..] {
            assert!(at(folder).join(file).exists(), "{folder}");
        }
        assert!(at("pirap-commit-1-1").join(INDEX).exists());
        for kept in ["pirap-commit-2-0", "pirap-commit-3-0", "pirap-commit-4-0"] {
            assert!(at(kept).symlink_metadata().is_ok(), "{kept}");
        }
        assert!(elsewhere.path().join("index").exists());
        assert_eq!(fs::read_dir(git.path()).unwrap().count(), 7);
    }
}
