use std::ffi::OsStr;
use std::fs::{self, DirBuilder, File, OpenOptions};
use std::io::{self, Read};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::disk::{Disk, if_present};
use crate::lock::FileLock;
use crate::regular_file::{self, Links};
use crate::replace::unique_name;

const PREFIX: &str = ".pirap-export-";
const RULES: &str = ".gitignore";
const CONTENTS: &str = "contents";
const TIME_TO_START: Duration = Duration::from_secs(60);
const IGNORE_EVERYTHING: &[u8] = b"*\n";

#[derive(Debug)]
pub(crate) struct ExportFolder {
    path: PathBuf,
    _in_use: FileLock,
}

impl ExportFolder {
    pub(crate) fn beside(target: &Path, disk: &dyn Disk) -> io::Result<Self> {
        let path = target.with_file_name(format!("{PREFIX}{}", unique_name()));
        DirBuilder::new().mode(0o700).create(&path)?;
        Self::with_rules(path.clone(), disk).inspect_err(|_| clear(&path))
    }

    fn with_rules(path: PathBuf, disk: &dyn Disk) -> io::Result<Self> {
        let mut rules = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(path.join(RULES))?;
        let in_use = FileLock::wait_for(rules.try_clone()?, File::try_lock)?;
        disk.write_all(&mut rules, IGNORE_EVERYTHING)?;
        rules.sync_all()?;
        Ok(Self {
            path,
            _in_use: in_use,
        })
    }

    pub(crate) fn contents(&self) -> PathBuf {
        self.path.join(CONTENTS)
    }
}

impl Drop for ExportFolder {
    fn drop(&mut self) {
        clear(&self.path);
    }
}

pub(crate) fn remove_leftovers(folder: &Path) {
    let Ok(folder) = folder.canonicalize() else {
        return;
    };
    let Ok(entries) = fs::read_dir(folder) else {
        return;
    };
    for entry in entries.filter_map(Result::ok) {
        let is_folder = entry.file_type().is_ok_and(|kind| kind.is_dir());
        if is_folder && entry.file_name().to_string_lossy().starts_with(PREFIX) {
            let _ = remove_leftover(&entry.path());
        }
    }
}

fn remove_leftover(path: &Path) -> io::Result<()> {
    let age = fs::metadata(path)?.modified()?.elapsed();
    let is_abandoned = age.is_ok_and(|age| age > TIME_TO_START);
    let rules = regular_file::open_to_read(&path.join(RULES), Links::Refuse);
    let Some(rules) = if_present(rules)? else {
        return if is_abandoned {
            fs::remove_dir(path)
        } else {
            Ok(())
        };
    };
    let mut text = Vec::new();
    let limit = 1 + IGNORE_EVERYTHING.len();
    (&rules)
        .take(u64::try_from(limit).map_err(|_| io::ErrorKind::FileTooLarge)?)
        .read_to_end(&mut text)?;
    let was_cut_short = is_abandoned
        && IGNORE_EVERYTHING.starts_with(&text)
        && path.join(CONTENTS).symlink_metadata().is_err();
    if (text == IGNORE_EVERYTHING || was_cut_short)
        && has_only_what_an_export_makes(path)?
        && let Some(_nobody_writes) = FileLock::now(rules)?
    {
        clear(path);
    }
    Ok(())
}

fn has_only_what_an_export_makes(path: &Path) -> io::Result<bool> {
    for entry in fs::read_dir(path)? {
        let name = entry?.file_name();
        if name != OsStr::new(RULES) && name != OsStr::new(CONTENTS) {
            return Ok(false);
        }
    }
    Ok(true)
}

fn clear(path: &Path) {
    let contents = path.join(CONTENTS);
    let has_no_contents = fs::remove_file(&contents).is_ok() || !contents.exists();
    if has_no_contents {
        let _ = fs::remove_file(path.join(RULES));
        let _ = fs::remove_dir(path);
    }
}
