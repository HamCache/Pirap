use std::fmt;

use crate::doc_path::DocPath;
use crate::git::{CommitInfo, Head};
use crate::hash::{ContentHash, ContentHasher};
use crate::name::clash_key;

const ENDINGS_OF_A_COPY: [&str; 12] = [
    "~", "#", " ", "___", ".bak", ".backup", ".copy", ".old", ".orig", ".save", ".sw", ".tmp",
];

fn is_a_copy_of_a_private_file(name: &str) -> bool {
    [".secret", ".local"].iter().any(|private| {
        let after = name.match_indices(private);
        after.into_iter().any(|(at, _)| {
            let rest = &name[at + private.len()..];
            let is_numbered = rest
                .strip_prefix('.')
                .is_some_and(|rest| rest.starts_with(|c: char| c.is_ascii_digit()));
            is_numbered
                || ENDINGS_OF_A_COPY
                    .iter()
                    .any(|ending| rest.starts_with(ending))
        })
    })
}

pub fn belongs_to_the_workspace(path: &[u8]) -> bool {
    path == b".gitignore" || path.starts_with(b"pirap/")
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("this is not a file of the workspace")]
pub struct WorkspacePathError;

#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct WorkspacePath(Vec<u8>);

impl WorkspacePath {
    pub fn from_bytes(path: impl Into<Vec<u8>>) -> Result<Self, WorkspacePathError> {
        let path = path.into();
        let is_part = |part: &[u8]| {
            !matches!(part, b"" | b"." | b"..") && !part.eq_ignore_ascii_case(b".git")
        };
        if belongs_to_the_workspace(&path)
            && !path.contains(&0)
            && path.split(|byte| *byte == b'/').all(is_part)
        {
            Ok(Self(path))
        } else {
            Err(WorkspacePathError)
        }
    }

    pub fn as_bytes(&self) -> &[u8] {
        &self.0
    }

    pub fn parts(&self) -> impl DoubleEndedIterator<Item = &[u8]> {
        self.0.split(|byte| *byte == b'/')
    }

    pub fn document(&self) -> Option<DocPath> {
        let inside = self.0.strip_prefix(b"pirap/")?;
        std::str::from_utf8(inside).ok()?.parse().ok()
    }

    pub fn is_private(&self) -> bool {
        let path = clash_key(&String::from_utf8_lossy(&self.0));
        let is_kept_by_pirap = ["history", "drafts", ".state"].iter().any(|folder| {
            path.strip_prefix("pirap/")
                .and_then(|path| path.strip_prefix(folder))
                .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
        });
        is_kept_by_pirap
            || path
                .split('/')
                .any(|part| part.ends_with(".secret") || part.ends_with(".local"))
            || is_a_copy_of_a_private_file(path.rsplit('/').next().unwrap_or_default())
    }

    pub fn name(&self) -> String {
        let name = self.parts().next_back().unwrap_or_default();
        String::from_utf8_lossy(name).into_owned()
    }

    pub fn folder(&self) -> Option<String> {
        let end = self.0.iter().rposition(|byte| *byte == b'/')?;
        Some(String::from_utf8_lossy(&self.0[..end]).into_owned())
    }
}

impl fmt::Display for WorkspacePath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&String::from_utf8_lossy(&self.0))
    }
}

impl fmt::Debug for WorkspacePath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:?}", String::from_utf8_lossy(&self.0))
    }
}

impl std::str::FromStr for WorkspacePath {
    type Err = WorkspacePathError;

    fn from_str(raw: &str) -> Result<Self, Self::Err> {
        Self::from_bytes(raw)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ChangeSide {
    Staged,
    Unstaged,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChangeKind {
    Modified,
    Added,
    Deleted,
    Renamed { from: WorkspacePath },
    TypeChanged,
    Conflicted,
    MaybeModified { filter: String },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChangedFile {
    pub path: WorkspacePath,
    pub kind: ChangeKind,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ChangeList {
    pub files: Vec<ChangedFile>,
    pub total: usize,
}

impl ChangeList {
    pub const MOST_FILES: usize = 10_000;

    pub fn of(mut files: Vec<ChangedFile>) -> Self {
        let total = files.len();
        files.sort_by(|a, b| a.path.cmp(&b.path));
        files.truncate(Self::MOST_FILES);
        Self { files, total }
    }

    pub fn is_empty(&self) -> bool {
        self.total == 0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Operation {
    Merge,
    Rebase,
    CherryPick,
    Revert,
    Bisect,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Changes {
    pub head: Head,
    pub last_commit: Option<CommitInfo>,
    pub ahead: Option<usize>,
    pub operation: Option<Operation>,
    pub staged: ChangeList,
    pub staged_outside: usize,
    pub unstaged: ChangeList,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct IndexId(ContentHash);

impl IndexId {
    pub fn new(hash: ContentHash) -> Self {
        Self(hash)
    }

    pub fn with(&self, message: &str) -> Self {
        let mut hasher = ContentHasher::default();
        hasher.add(self.0.to_string().as_bytes());
        hasher.add(message.as_bytes());
        Self(hasher.finish())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CannotConvert {
    LineEnds,
    Encoding(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FileDiff {
    Lines(LineDiff),
    Binary,
    TooLarge { bytes: u64 },
    NeedsFilter { filter: String },
    CannotConvert { reason: CannotConvert },
    Repository,
    Private,
    Same,
}

impl FileDiff {
    pub const MOST_BYTES: u64 = 1_000_000;
    pub const MOST_LINES: usize = 20_000;
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct LineDiff {
    pub hunks: Vec<Hunk>,
    pub added: usize,
    pub removed: usize,
    pub executable: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hunk {
    pub lines: Vec<DiffLine>,
}

#[derive(Clone, PartialEq, Eq)]
pub enum DiffLine {
    Context { old: u32, new: u32, text: String },
    Removed { old: u32, text: String },
    Added { new: u32, text: String },
    NoNewlineAtEnd,
}

impl fmt::Debug for DiffLine {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Context { old, new, .. } => write!(f, "Context({old}, {new})"),
            Self::Removed { old, .. } => write!(f, "Removed({old})"),
            Self::Added { new, .. } => write!(f, "Added({new})"),
            Self::NoNewlineAtEnd => f.write_str("NoNewlineAtEnd"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_keeps_its_parts_and_its_bytes() {
        let path = WorkspacePath::from_bytes(b"pirap/-x*[a]/caf\xe9.yaml".to_vec()).unwrap();
        assert_eq!(path.as_bytes(), b"pirap/-x*[a]/caf\xe9.yaml");
        assert_eq!(
            path.parts().collect::<Vec<_>>(),
            [b"pirap".as_slice(), b"-x*[a]", b"caf\xe9.yaml"]
        );
        assert_eq!(path.folder().as_deref(), Some("pirap/-x*[a]"));
        assert_eq!(path.name(), "caf\u{fffd}.yaml");
        assert_eq!(
            ".gitignore".parse::<WorkspacePath>().unwrap().folder(),
            None
        );
    }

    #[test]
    fn only_the_pirap_folder_and_the_ignore_file_belong_to_the_workspace() {
        for (path, belongs) in [
            ("pirap/workspace.yaml", true),
            ("pirap/environments/dev.yaml", true),
            ("pirap/.gitignore", true),
            (".gitignore", true),
            ("src/main.rs", false),
            ("src/.gitignore", false),
            ("README.md", false),
            ("pirap", false),
            ("pirap.yaml", false),
            ("other/pirap/workspace.yaml", false),
            ("PIRAP/workspace.yaml", false),
        ] {
            assert_eq!(belongs_to_the_workspace(path.as_bytes()), belongs, "{path}");
            assert_eq!(path.parse::<WorkspacePath>().is_ok(), belongs, "{path}");
        }
    }

    #[test]
    fn a_private_file_is_known_in_every_spelling() {
        for (path, is_private) in [
            ("pirap/environments/dev.secret", true),
            ("pirap/environments/DEV.Secret", true),
            ("pirap/environments/dev.local", true),
            ("pirap/new.local/x.yaml", true),
            ("pirap/Drafts/main/x.yaml", true),
            ("pirap/history/2026.jsonl", true),
            ("pirap/.STATE/state.yaml", true),
            ("pirap/.\u{17f}tate/state.yaml", true),
            ("pirap/environments/dev.secret.bak", true),
            ("pirap/environments/dev.secret~", true),
            ("pirap/environments/.dev.secret.swp", true),
            ("pirap/environments/.dev.local.swo", true),
            ("pirap/environments/#dev.secret#", true),
            ("pirap/environments/.#dev.secret", true),
            ("pirap/environments/dev.secret.orig", true),
            ("pirap/environments/dev.secret copy", true),
            ("pirap/environments/dev.secret.1", true),
            ("pirap/environments/dev.secret___jb_tmp___", true),
            ("pirap/environments/dev.local.yaml", false),
            ("pirap/environments/dev.secret.yaml", false),
            ("pirap/environments/dev.secretary", false),
            ("pirap/environments/the.localhost.yaml", false),
            ("pirap/environments/dev.yaml", false),
            ("pirap/collections/drafts/x.yaml", false),
            ("pirap/draftsman.yaml", false),
            (".gitignore", false),
        ] {
            let path: WorkspacePath = path.parse().unwrap();
            assert_eq!(path.is_private(), is_private, "{path:?}");
        }
    }

    #[test]
    fn a_document_is_known_by_its_path() {
        let document = |path: &str| path.parse::<WorkspacePath>().unwrap().document();
        assert_eq!(
            document("pirap/environments/dev.yaml"),
            "environments/dev.yaml".parse().ok()
        );
        assert_eq!(document(".gitignore"), None);
        assert_eq!(document("pirap/notes.txt"), None);
    }

    #[test]
    fn a_path_cannot_leave_the_workspace() {
        for path in [
            "",
            "/pirap/a",
            "pirap/",
            "pirap//b",
            "pirap/../b",
            "pirap/./a",
            "pirap/.GIT/x",
            "pirap/a\0b",
        ] {
            assert_eq!(
                path.parse::<WorkspacePath>(),
                Err(WorkspacePathError),
                "{path:?}"
            );
        }
    }

    #[test]
    fn a_long_list_is_cut_and_still_counts_every_file() {
        let files = (0..ChangeList::MOST_FILES + 5).rev().map(|n| ChangedFile {
            path: format!("pirap/{n:06}").parse().unwrap(),
            kind: ChangeKind::Added,
        });
        let list = ChangeList::of(files.collect());
        assert_eq!(list.total, ChangeList::MOST_FILES + 5);
        assert_eq!(list.files.len(), ChangeList::MOST_FILES);
        assert_eq!(list.files[0].path.to_string(), "pirap/000000");
    }

    #[test]
    fn a_line_does_not_reach_a_log() {
        let line = DiffLine::Added {
            new: 3,
            text: "password: hunter2".to_owned(),
        };
        assert_eq!(format!("{line:?}"), "Added(3)");
    }
}
