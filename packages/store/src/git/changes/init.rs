use std::ffi::OsStr;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use gix::bstr::ByteSlice as _;
use pirap_application::ports::{ChangesError, StopSwitch};
use pirap_domain::RawText;

use super::RepositoryChanges;
use super::place::path_of;
use super::repository::worktree_around;
use crate::disk::RealDisk;
use crate::ignore_rules::RepositoryRules;

const NAME_OF_THE_REF_FORMAT: &str = "GIT_DEFAULT_REF_FORMAT";

type Made = Result<(), ChangesError<RawText>>;

fn told(error: impl ToString) -> ChangesError<RawText> {
    ChangesError::Failed {
        output: RawText::new(error.to_string()),
    }
}

fn git_around(folder: &Path) -> Option<PathBuf> {
    worktree_around(folder).map(|around| around.join(".git"))
}

fn has_objects(git: &Path) -> bool {
    fs::read_dir(git.join("objects")).is_ok_and(|entries| {
        entries.filter_map(Result::ok).any(|entry| {
            let is_empty_at_first =
                ["info", "pack"].contains(&&*entry.file_name().to_string_lossy());
            !is_empty_at_first
                || fs::read_dir(entry.path()).is_ok_and(|mut files| files.next().is_some())
        })
    })
}

impl RepositoryChanges {
    pub(super) fn init_here(&self, stop: &StopSwitch) -> Made {
        let folder = self.root.canonicalize().map_err(told)?;
        let is_free = || match git_around(&folder).or_else(|| git_around(&self.root)) {
            Some(git) => Err(ChangesError::GitIsThere(git)),
            None => Ok(()),
        };
        is_free()?;
        let run = |arguments: &[&str]| {
            let variables = [(NAME_OF_THE_REF_FORMAT, OsStr::new("files"))];
            (self.program).run(&folder, arguments, &variables, Vec::new(), stop, &mut || {})
        };
        let found = run(&["rev-parse", "--git-dir"])?;
        if found.was_stopped {
            return Err(ChangesError::Stopped);
        }
        if found.status.success() {
            let git = path_of(found.bytes().trim_ascii().as_bstr());
            return Err(ChangesError::GitIsThere(folder.join(git)));
        }
        is_free()?;
        let git = folder.join(".git");
        fs::create_dir(&git).map_err(|error| match error.kind() {
            ErrorKind::AlreadyExists => ChangesError::GitIsThere(git.clone()),
            _ => told(format!("{}: {error}", git.display())),
        })?;
        let mut said = String::new();
        let made = run(&["init"]).and_then(|ran| {
            said = ran.readable();
            if ran.was_stopped {
                Err(ChangesError::Stopped)
            } else if ran.status.success() {
                Ok(())
            } else {
                Err(told(&said))
            }
        });
        if made.is_ok() {
            if let Some(rules) = RepositoryRules::for_workspace(&folder) {
                let _ = rules.write_missing(&RealDisk);
            }
        } else {
            let is_gone = !has_objects(&git) && fs::remove_dir_all(&git).is_ok();
            if !is_gone {
                let output = RawText::new(said);
                return Err(ChangesError::InitLeftGit { git, output });
            }
        }
        made
    }
}
