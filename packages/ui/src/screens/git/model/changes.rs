use std::sync::Arc;

use gpui_kit::SharedString;
use pirap_domain::{BranchKey, BranchName, CommitId, WorkspacePath, WorkspaceRoot};
use pirap_text::Msg;

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct FilePath {
    shown: SharedString,
    not_utf8: Option<WorkspacePath>,
}

impl From<&WorkspacePath> for FilePath {
    fn from(path: &WorkspacePath) -> Self {
        let is_text = std::str::from_utf8(path.as_bytes()).is_ok();
        Self {
            shown: path.to_string().into(),
            not_utf8: (!is_text).then(|| path.clone()),
        }
    }
}

impl FilePath {
    pub fn new(path: impl Into<SharedString>) -> Self {
        Self {
            shown: path.into(),
            not_utf8: None,
        }
    }

    pub fn in_the_workspace(&self) -> Option<WorkspacePath> {
        let known = self.not_utf8.clone();
        known.or_else(|| self.shown.parse().ok())
    }

    pub fn as_str(&self) -> &str {
        &self.shown
    }

    pub fn name(&self) -> &str {
        let name = self.shown.rsplit_once('/');
        name.map_or(&self.shown, |(_, name)| name)
    }

    pub fn folder(&self) -> &str {
        let folder = self.shown.rsplit_once('/');
        folder.map_or("", |(folder, _)| folder)
    }

    pub fn is_in(&self, folder: &str) -> bool {
        self.shown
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
    MaybeModified,
    Deleted,
    Renamed,
    TypeChanged,
    Conflicted,
}

impl ChangeKind {
    pub fn letter(self) -> &'static str {
        match self {
            Self::Modified | Self::MaybeModified => "M",
            Self::Added => "A",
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
            Self::MaybeModified => Msg::GitMaybeModified,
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
    not_listed: [usize; 2],
}

impl ChangedFiles {
    pub fn new(mut staged: Vec<ChangedFile>, mut unstaged: Vec<ChangedFile>) -> Self {
        for files in [&mut staged, &mut unstaged] {
            files.sort_by(|a, b| a.path.cmp(&b.path));
        }
        Self {
            staged: staged.into(),
            unstaged: unstaged.into(),
            not_listed: [0, 0],
        }
    }

    pub fn with_more(mut self, staged: usize, unstaged: usize) -> Self {
        self.not_listed = [staged, unstaged];
        self
    }

    pub fn not_listed(&self, side: Side) -> usize {
        let [staged, unstaged] = self.not_listed;
        match side {
            Side::Staged => staged,
            Side::Unstaged => unstaged,
        }
    }

    pub fn total(&self, side: Side) -> usize {
        self.of(side).len() + self.not_listed(side)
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
        let only_unstaged = self.unstaged.iter().filter(is_only_unstaged).count();
        self.total(Side::Staged) + only_unstaged + self.not_listed(Side::Unstaged)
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
    NoLineEnd,
}

impl DiffRow {
    pub fn text(&self) -> &str {
        match self {
            Self::Same { text, .. } | Self::Added { text, .. } | Self::Removed { text, .. } => text,
            Self::Skipped { .. } | Self::NoLineEnd => "",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Lines {
    pub rows: Arc<[DiffRow]>,
    pub added: usize,
    pub removed: usize,
    pub executable: Option<bool>,
}

impl Lines {
    pub fn new(rows: Vec<DiffRow>) -> Self {
        let count = |is_wanted: fn(&DiffRow) -> bool| rows.iter().filter(move |row| is_wanted(row));
        Self {
            added: count(|row| matches!(row, DiffRow::Added { .. })).count(),
            removed: count(|row| matches!(row, DiffRow::Removed { .. })).count(),
            rows: rows.into(),
            executable: None,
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
    NeedsFilter(SharedString),
    CannotConvertLineEnds,
    CannotConvertEncoding(SharedString),
    Repository,
    Private,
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
pub enum SecretPlace {
    Name(SharedString),
    Line(usize),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LooksSecret {
    pub place: SecretPlace,
    pub file: FilePath,
    pub can_be_opened: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitProblem {
    pub title: Msg,
    pub about: Msg,
    pub output: SharedString,
    pub words_of_git: SharedString,
}

impl GitProblem {
    pub fn new(title: Msg, about: Msg) -> Self {
        Self {
            title,
            about,
            output: SharedString::default(),
            words_of_git: SharedString::default(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SwitchTrouble {
    pub branch: BranchName,
    pub problem: GitProblem,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CommitTrouble {
    LooksSecret {
        values: Vec<LooksSecret>,
        lines_of_the_message: Vec<usize>,
        too_large: Vec<FilePath>,
    },
    HeadMoved {
        commit: SharedString,
        index: Option<Box<GitProblem>>,
    },
    Problems(Vec<GitProblem>),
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
    Starting { is_slow: bool },
    Switching { is_slow: bool },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unfinished {
    Merge,
    Rebase,
    CherryPick,
    Revert,
    Bisect,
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
    pub is_late: bool,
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

    #[test]
    fn a_name_that_is_not_text_still_leads_to_its_file() {
        let real = WorkspacePath::from_bytes(b"pirap/caf\xe9.yaml".to_vec()).unwrap();
        let path = FilePath::from(&real);
        assert_eq!(path.name(), "caf\u{fffd}.yaml");
        assert_eq!(path.in_the_workspace(), Some(real));
        let plain: WorkspacePath = "pirap/a.yaml".parse().unwrap();
        assert_eq!(FilePath::from(&plain), FilePath::new("pirap/a.yaml"));
        assert_eq!(FilePath::new("src/a").in_the_workspace(), None);
    }

    #[test]
    fn files_that_are_not_listed_still_count() {
        let files = ChangedFiles::new(vec![file("a")], vec![file("a"), file("b")]).with_more(2, 3);
        assert_eq!(files.total(Side::Staged), 3);
        assert_eq!(files.total(Side::Unstaged), 5);
        assert_eq!(files.count(), 7);
    }
}
