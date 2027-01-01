use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use gix::Repository;
use gix::bstr::{BStr, ByteSlice};
use gix::index::entry::Mode;
use gix::worktree::stack::state::ignore::Source;
use pirap_application::ports::{GitError, NotPrivate};
use unicode_normalization::UnicodeNormalization;

use super::repository::worktree_around;
use super::{Part, repository, unreadable};
use crate::stamp::Stamp;

#[derive(Debug, Default)]
pub(crate) struct PrivacyCheck {
    known: Mutex<HashMap<PathBuf, Known>>,
}

#[derive(Debug, Default)]
struct Known {
    places: Places,
    index: Option<Stamp>,
    tracked: Tracked,
    answers: HashMap<PathBuf, (Vec<Option<Stamp>>, Option<NotPrivate>)>,
}

#[derive(Debug, Default)]
struct Places {
    index: PathBuf,
    rules: [PathBuf; 2],
}

#[derive(Debug, Default)]
struct Tracked {
    files: HashSet<String>,
    unlisted_folders: Vec<String>,
}

impl PrivacyCheck {
    pub(crate) fn why_git_could_take(&self, file: &Path) -> Result<Option<NotPrivate>, GitError> {
        let on_disk = (!file.as_os_str().is_ascii()).then(|| as_on_disk(file));
        let file = on_disk.as_deref().unwrap_or(file);
        let Some(worktree) = file.parent().and_then(worktree_around) else {
            return Ok(None);
        };
        let mut known = self.known.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(known) = known.get(worktree)
            && let Some((stamps, answer)) = known.answers.get(file)
            && *stamps == known.places.stamps(worktree, file)
        {
            return Ok(*answer);
        }
        let Some(repository) = repository::open(worktree)? else {
            return Ok(None);
        };
        let Some(real_worktree) = repository.workdir() else {
            return Ok(None);
        };
        let real_worktree = real_worktree
            .canonicalize()
            .map_err(unreadable(Part::Index))?;
        let known = known.entry(worktree.to_owned()).or_default();
        known.places = Places::of(&repository);
        let stamps = known.places.stamps(worktree, file);
        let index = Stamp::at(&known.places.index);
        if known.index != index || index.is_none() {
            known.tracked = Tracked::read(&repository)?;
            known.index = index;
        }
        let relative = file
            .strip_prefix(&real_worktree)
            .map_err(unreadable(Part::Index))?;
        let answer = if known.tracked.has(relative) {
            Some(NotPrivate::TrackedByGit)
        } else {
            let index = repository
                .index_or_empty()
                .map_err(unreadable(Part::Index))?;
            let is_ignored = IgnoreRules::of(&repository, &index)?.cover(relative)?;
            (!is_ignored).then_some(NotPrivate::NotIgnored)
        };
        known.answers.insert(file.to_owned(), (stamps, answer));
        Ok(answer)
    }

    pub(crate) fn which_git_could_take(
        &self,
        files: &[PathBuf],
    ) -> Result<Vec<(PathBuf, NotPrivate)>, GitError> {
        let mut worktrees: HashMap<&Path, Option<&Path>> = HashMap::new();
        let mut files_of: BTreeMap<&Path, Vec<&Path>> = BTreeMap::new();
        for file in files {
            let Some(folder) = file.parent() else {
                continue;
            };
            let worktree = worktrees
                .entry(folder)
                .or_insert_with(|| worktree_around(folder));
            if let Some(worktree) = *worktree {
                files_of.entry(worktree).or_default().push(file);
            }
        }
        let mut found = Vec::new();
        for (worktree, files) in files_of {
            self.look_at(worktree, &files, &mut found)?;
        }
        found.sort_by(|(a, _), (b, _)| a.cmp(b));
        Ok(found)
    }

    fn look_at(
        &self,
        worktree: &Path,
        files: &[&Path],
        found: &mut Vec<(PathBuf, NotPrivate)>,
    ) -> Result<(), GitError> {
        let Some(repository) = repository::open(worktree)? else {
            return Ok(());
        };
        let Some(real_worktree) = repository.workdir() else {
            return Ok(());
        };
        let real_worktree = real_worktree
            .canonicalize()
            .map_err(unreadable(Part::Index))?;
        let mut known = self.known.lock().unwrap_or_else(PoisonError::into_inner);
        let known = known.entry(worktree.to_owned()).or_default();
        known.places = Places::of(&repository);
        let stamp = Stamp::at(&known.places.index);
        if known.index != stamp || stamp.is_none() {
            known.tracked = Tracked::read(&repository)?;
            known.index = stamp;
        }
        let index = repository
            .index_or_empty()
            .map_err(unreadable(Part::Index))?;
        let mut rules = IgnoreRules::of(&repository, &index)?;
        for file in files {
            let relative = file
                .strip_prefix(&real_worktree)
                .map_err(unreadable(Part::Index))?;
            if known.tracked.has(relative) {
                found.push(((*file).to_owned(), NotPrivate::TrackedByGit));
                continue;
            }
            if !rules.cover(relative)? {
                found.push(((*file).to_owned(), NotPrivate::NotIgnored));
            }
        }
        Ok(())
    }
}

impl Places {
    fn of(repository: &Repository) -> Self {
        let shared = repository.common_dir();
        Self {
            index: repository.index_path(),
            rules: [shared.join("config"), shared.join("info/exclude")],
        }
    }

    fn stamps(&self, worktree: &Path, file: &Path) -> Vec<Option<Stamp>> {
        let folders = file
            .ancestors()
            .skip(1)
            .take_while(|folder| folder.starts_with(worktree));
        std::iter::once(Stamp::at(&self.index))
            .chain(self.rules.iter().map(|rules| Stamp::at(rules)))
            .chain(folders.map(|folder| Stamp::at(&folder.join(".gitignore"))))
            .collect()
    }
}

impl Tracked {
    fn read(repository: &Repository) -> Result<Self, GitError> {
        let index = repository
            .index_or_empty()
            .map_err(unreadable(Part::Index))?;
        let mut tracked = Self::default();
        for entry in index.entries() {
            let path = entry.path(&index);
            if entry.mode.is_sparse() {
                tracked.unlisted_folders.push(spelling(path));
            } else {
                tracked.files.insert(spelling(path));
            }
        }
        Ok(tracked)
    }

    fn has(&self, file: &Path) -> bool {
        let file = spelling(file.as_os_str().as_encoded_bytes().as_bstr());
        self.files.contains(&file)
            || self
                .unlisted_folders
                .iter()
                .any(|folder| file.starts_with(folder))
    }
}

pub(super) fn spelling(path: &BStr) -> String {
    if path.is_ascii() {
        return path.to_str_lossy().to_ascii_lowercase();
    }
    path.to_str_lossy()
        .nfd()
        .flat_map(char::to_uppercase)
        .flat_map(char::to_lowercase)
        .nfd()
        .collect()
}

pub(super) fn git_spellings(repository: Option<&Repository>, path: &Path) -> Vec<PathBuf> {
    let on_disk = path.to_owned();
    let Some(name) = path.to_str().filter(|name| !name.is_ascii()) else {
        return vec![on_disk];
    };
    let composed = PathBuf::from(name.nfc().collect::<String>());
    let composes = repository.and_then(|repository| {
        repository
            .config_snapshot()
            .boolean("core.precomposeUnicode")
    });
    match composes {
        Some(true) => vec![composed],
        Some(false) => vec![on_disk],
        None if composed == on_disk => vec![on_disk],
        None => vec![composed, on_disk],
    }
}

fn as_on_disk(file: &Path) -> PathBuf {
    let real = file.canonicalize().ok();
    real.or_else(|| Some(file.parent()?.canonicalize().ok()?.join(file.file_name()?)))
        .unwrap_or_else(|| file.to_owned())
}

struct IgnoreRules<'a> {
    repository: &'a Repository,
    rules: gix::AttributeStack<'a>,
}

impl<'a> IgnoreRules<'a> {
    fn of(repository: &'a Repository, index: &gix::worktree::Index) -> Result<Self, GitError> {
        let rules = repository
            .excludes(index, None, Source::WorktreeThenIdMappingIfNotSkipped)
            .map_err(unreadable(Part::Index))?;
        Ok(Self { repository, rules })
    }

    fn cover(&mut self, file: &Path) -> Result<bool, GitError> {
        for name in git_spellings(Some(self.repository), file) {
            let at_file = self
                .rules
                .at_path(name, Some(Mode::FILE))
                .map_err(unreadable(Part::Index))?;
            if !at_file.is_excluded() {
                return Ok(false);
            }
        }
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_that_macos_takes_for_one_file_are_spelled_alike() {
        let spelled = |text: &str| spelling(text.as_bytes().as_bstr());
        for (one, other) in [
            ("pirap/Dev.SECRET", "pirap/dev.secret"),
            ("caf\u{e9}", "CAFE\u{301}"),
            ("stra\u{df}e", "STRASSE"),
        ] {
            assert_eq!(spelled(one), spelled(other));
        }
        assert_ne!(spelled("งาน.secret"), spelled("งาม.secret"));
    }
}
