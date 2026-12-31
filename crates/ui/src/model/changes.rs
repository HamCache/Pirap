use std::sync::Arc;

use gpui_kit::SharedString;
use pirap_domain::{BranchKey, CommitId, WorkspaceRoot};

use crate::text::Msg;

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct FilePath(SharedString);

impl FilePath {
    pub fn new(path: impl Into<SharedString>) -> Self {
        Self(path.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub fn name(&self) -> &str {
        self.0.rsplit_once('/').map_or(&self.0, |(_, name)| name)
    }

    pub fn folder(&self) -> &str {
        self.0.rsplit_once('/').map_or("", |(folder, _)| folder)
    }

    pub fn is_in(&self, folder: &str) -> bool {
        self.0
            .strip_prefix(folder)
            .is_some_and(|rest| rest.starts_with('/'))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Side {
    Staged,
    Unstaged,
}

impl Side {
    pub fn other(self) -> Self {
        match self {
            Self::Staged => Self::Unstaged,
            Self::Unstaged => Self::Staged,
        }
    }

    pub fn name(self) -> Msg {
        match self {
            Self::Staged => Msg::GitStaged,
            Self::Unstaged => Msg::GitUnstaged,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ChangeKind {
    Modified,
    Added,
    Untracked,
    Deleted,
    Renamed,
    TypeChanged,
    Conflicted,
}

impl ChangeKind {
    pub fn letter(self) -> &'static str {
        match self {
            Self::Modified => "M",
            Self::Added => "A",
            Self::Untracked => "U",
            Self::Deleted => "D",
            Self::Renamed => "R",
            Self::TypeChanged => "T",
            Self::Conflicted => "!",
        }
    }

    pub fn name(self) -> Msg {
        match self {
            Self::Modified => Msg::GitModified,
            Self::Added => Msg::GitAdded,
            Self::Untracked => Msg::GitUntracked,
            Self::Deleted => Msg::GitDeleted,
            Self::Renamed => Msg::GitRenamed,
            Self::TypeChanged => Msg::GitTypeChanged,
            Self::Conflicted => Msg::GitConflicted,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChangedFile {
    pub path: FilePath,
    pub kind: ChangeKind,
    pub renamed_from: Option<FilePath>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ChangedFiles {
    staged: Arc<[ChangedFile]>,
    unstaged: Arc<[ChangedFile]>,
}

impl ChangedFiles {
    pub fn new(mut staged: Vec<ChangedFile>, mut unstaged: Vec<ChangedFile>) -> Self {
        for files in [&mut staged, &mut unstaged] {
            files.sort_by(|a, b| a.path.cmp(&b.path));
        }
        Self {
            staged: staged.into(),
            unstaged: unstaged.into(),
        }
    }

    pub fn of(&self, side: Side) -> &[ChangedFile] {
        match side {
            Side::Staged => &self.staged,
            Side::Unstaged => &self.unstaged,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.staged.is_empty() && self.unstaged.is_empty()
    }

    pub fn count(&self) -> usize {
        let is_only_unstaged = |file: &&ChangedFile| self.find(Side::Staged, &file.path).is_none();
        self.staged.len() + self.unstaged.iter().filter(is_only_unstaged).count()
    }

    pub fn find(&self, side: Side, path: &FilePath) -> Option<&ChangedFile> {
        let files = self.of(side);
        let found = files.binary_search_by(|file| file.path.cmp(path));
        found.ok().map(|index| &files[index])
    }

    pub fn paths_in(&self, side: Side, folder: &str) -> Vec<FilePath> {
        let files = self.of(side).iter();
        files
            .filter(|file| file.path.is_in(folder))
            .map(|file| file.path.clone())
            .collect()
    }

    pub fn paths(&self, side: Side) -> Vec<FilePath> {
        let files = self.of(side).iter();
        files.map(|file| file.path.clone()).collect()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct FileChoice {
    pub side: Side,
    pub path: FilePath,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DiffRow {
    Same {
        old: u32,
        new: u32,
        text: SharedString,
    },
    Added {
        new: u32,
        text: SharedString,
    },
    Removed {
        old: u32,
        text: SharedString,
    },
    Skipped {
        lines: u32,
    },
}

impl DiffRow {
    pub fn text(&self) -> &str {
        match self {
            Self::Same { text, .. } | Self::Added { text, .. } | Self::Removed { text, .. } => text,
            Self::Skipped { .. } => "",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Lines {
    pub rows: Arc<[DiffRow]>,
    pub added: usize,
    pub removed: usize,
}

impl Lines {
    pub fn new(rows: Vec<DiffRow>) -> Self {
        let count = |is_wanted: fn(&DiffRow) -> bool| rows.iter().filter(move |row| is_wanted(row));
        Self {
            added: count(|row| matches!(row, DiffRow::Added { .. })).count(),
            removed: count(|row| matches!(row, DiffRow::Removed { .. })).count(),
            rows: rows.into(),
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Diff {
    #[default]
    Loading,
    Lines(Lines),
    Binary,
    TooLarge,
    Unreadable,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenedFile {
    pub choice: FileChoice,
    pub diff: Diff,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct GitPlace {
    pub root: WorkspaceRoot,
    pub branch: BranchKey,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LooksSecret {
    pub place: SharedString,
    pub file: FilePath,
    pub can_be_opened: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CommitTrouble {
    LooksSecret {
        values: Vec<LooksSecret>,
    },
    Hook {
        name: SharedString,
        output: SharedString,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LastCommit {
    pub id: CommitId,
    pub summary: SharedString,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GitWork {
    Moving,
    Committing { is_slow: bool },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unfinished {
    Merge,
    Rebase,
    CherryPick,
    Revert,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum ChangesView {
    #[default]
    Loading,
    NoRepository,
    Unreadable,
    Ready,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GitModel {
    pub place: Option<GitPlace>,
    pub view: ChangesView,
    pub files: ChangedFiles,
    pub drafts: usize,
    pub left_out: usize,
    pub opened: Option<OpenedFile>,
    pub unfinished: Option<Unfinished>,
    pub trouble: Option<CommitTrouble>,
    pub last_commit: Option<LastCommit>,
    pub not_pushed: usize,
    pub work: Option<GitWork>,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(path: &'static str) -> ChangedFile {
        ChangedFile {
            path: FilePath::new(path),
            kind: ChangeKind::Modified,
            renamed_from: None,
        }
    }

    fn found(paths: &[FilePath]) -> Vec<&str> {
        paths.iter().map(FilePath::as_str).collect()
    }

    #[test]
    fn a_path_gives_its_name_and_its_folder() {
        for (path, folder, name) in [
            (
                "pirap/environments/dev.yaml",
                "pirap/environments",
                "dev.yaml",
            ),
            (".gitignore", "", ".gitignore"),
            ("งาน/ร่าง.yaml", "งาน", "ร่าง.yaml"),
        ] {
            let path = FilePath::new(path);
            assert_eq!((path.folder(), path.name()), (folder, name));
        }
    }

    #[test]
    fn a_folder_does_not_hold_the_files_of_a_longer_name() {
        let files = ChangedFiles::new(
            Vec::new(),
            vec![file("src2/a"), file("src/b"), file("src"), file("src/c/d")],
        );
        let paths = files.paths_in(Side::Unstaged, "src");
        assert_eq!(found(&paths), ["src/b", "src/c/d"]);
        assert_eq!(found(&files.paths_in(Side::Unstaged, "src/c")), ["src/c/d"]);
        assert!(files.paths_in(Side::Staged, "src").is_empty());
    }

    #[test]
    fn a_file_on_both_sides_counts_once() {
        let files = ChangedFiles::new(vec![file("b"), file("a")], vec![file("c"), file("b")]);
        assert_eq!(files.count(), 3);
        assert_eq!(found(&files.paths(Side::Staged)), ["a", "b"]);
        let wanted = FilePath::new("b");
        assert!(files.find(Side::Unstaged, &wanted).is_some());
        assert!(files.find(Side::Unstaged, &FilePath::new("a")).is_none());
    }

    #[test]
    fn the_lines_that_changed_are_counted() {
        let text = SharedString::from("x");
        let added = |new| DiffRow::Added {
            new,
            text: text.clone(),
        };
        let removed = DiffRow::Removed {
            old: 2,
            text: text.clone(),
        };
        let same = DiffRow::Same {
            old: 1,
            new: 1,
            text: text.clone(),
        };
        let skipped = DiffRow::Skipped { lines: 9 };
        let lines = Lines::new(vec![same, skipped, removed, added(2), added(3)]);
        assert_eq!((lines.added, lines.removed), (2, 1));
    }
}
