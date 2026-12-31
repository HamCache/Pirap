use std::collections::BTreeMap;

use gix::bstr::{BStr, BString, ByteSlice};
use gix::index::entry::{Flags, Mode, Stage};
use gix::index::extension::Tree as CachedTree;
use gix::index::{Entry, State};
use gix::objs::tree::EntryKind;
use gix::{ObjectId, Repository};
use pirap_application::ports::GitError;

use super::{Part, unreadable};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Version {
    pub mode: Mode,
    pub id: ObjectId,
}

impl Version {
    pub(super) fn of(entry: &Entry) -> Option<Self> {
        (!entry.flags.contains(Flags::INTENT_TO_ADD)).then_some(Self {
            mode: entry.mode,
            id: entry.id,
        })
    }

    pub(super) fn is_a_file(self) -> bool {
        self.mode == Mode::FILE || self.mode == Mode::FILE_EXECUTABLE
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Difference {
    pub path: BString,
    pub before: Option<Version>,
    pub now: Option<Version>,
    pub is_conflicted: bool,
}

pub(super) fn differences(
    repository: &Repository,
    tree: Option<ObjectId>,
    index: &State,
) -> Result<Vec<Difference>, GitError> {
    let mut comparison = Comparison {
        repository,
        index,
        found: Vec::new(),
    };
    comparison.compare(b"".as_bstr(), index.entries(), tree, index.tree())?;
    comparison.found.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(comparison.found)
}

struct Comparison<'a> {
    repository: &'a Repository,
    index: &'a State,
    found: Vec<Difference>,
}

impl Comparison<'_> {
    fn compare(
        &mut self,
        folder: &BStr,
        entries: &[Entry],
        tree: Option<ObjectId>,
        cached: Option<&CachedTree>,
    ) -> Result<(), GitError> {
        let is_known_same = cached.is_some_and(|cached| {
            let count = cached.num_entries.and_then(|n| usize::try_from(n).ok());
            count == Some(entries.len()) && Some(cached.id) == tree
        });
        if is_known_same {
            return Ok(());
        }
        let mut left = self.children(tree)?;
        let mut rest = entries;
        while let Some(first) = rest.first() {
            let path = first.path(self.index);
            let inside = &path[folder.len()..];
            let Some(end) = inside.find_byte(b'/') else {
                let same = rest.partition_point(|entry| entry.path(self.index) == path);
                let (group, after) = rest.split_at(same);
                rest = after;
                let before = left.remove(&(inside.into(), false));
                self.compare_file(path, group, before);
                continue;
            };
            let name = &inside[..end];
            let start = &path[..=folder.len() + end];
            let inside_it = rest.partition_point(|entry| entry.path(self.index).starts_with(start));
            let (group, after) = rest.split_at(inside_it);
            rest = after;
            let before = left.remove(&(name.into(), true)).map(|tree| tree.id);
            let is_unexpanded = first.mode.is_sparse() && start == path;
            if is_unexpanded {
                if before != Some(first.id) {
                    self.add(path, None, Version::of(first), false);
                }
                continue;
            }
            let cached = cached.and_then(|cached| {
                let mut children = cached.children.iter();
                children.find(|child| child.name.as_slice() == name.as_bytes())
            });
            self.compare(start.as_bstr(), group, before, cached)?;
        }
        for ((name, is_folder), version) in left {
            let path: BString = [folder.as_bytes(), &name].concat().into();
            if is_folder {
                let start: BString = [path.as_slice(), b"/"].concat().into();
                self.compare(start.as_bstr(), &[], Some(version.id), None)?;
            } else {
                self.add(path.as_bstr(), Some(version), None, false);
            }
        }
        Ok(())
    }

    fn compare_file(&mut self, path: &BStr, group: &[Entry], before: Option<Version>) {
        let is_conflicted = group.iter().any(|e| e.stage() != Stage::Unconflicted);
        let ours = group
            .iter()
            .find(|entry| matches!(entry.stage(), Stage::Unconflicted | Stage::Ours));
        let now = ours.and_then(Version::of);
        if is_conflicted || before != now {
            self.add(path, before, now, is_conflicted);
        }
    }

    fn add(
        &mut self,
        path: &BStr,
        before: Option<Version>,
        now: Option<Version>,
        is_conflicted: bool,
    ) {
        self.found.push(Difference {
            path: path.to_owned(),
            before,
            now,
            is_conflicted,
        });
    }

    fn children(
        &self,
        tree: Option<ObjectId>,
    ) -> Result<BTreeMap<(BString, bool), Version>, GitError> {
        let Some(tree) = tree else {
            return Ok(BTreeMap::new());
        };
        let tree = self
            .repository
            .find_tree(tree)
            .map_err(unreadable(Part::Commits))?;
        tree.iter()
            .map(|entry| {
                let entry = entry.map_err(unreadable(Part::Commits))?;
                let kind = entry.mode().kind();
                let version = Version {
                    mode: mode_of(kind),
                    id: entry.object_id(),
                };
                let name = entry.filename().to_owned();
                Ok(((name, kind == EntryKind::Tree), version))
            })
            .collect()
    }
}

fn mode_of(kind: EntryKind) -> Mode {
    match kind {
        EntryKind::Tree => Mode::DIR,
        EntryKind::Blob => Mode::FILE,
        EntryKind::BlobExecutable => Mode::FILE_EXECUTABLE,
        EntryKind::Link => Mode::SYMLINK,
        EntryKind::Commit => Mode::COMMIT,
    }
}
