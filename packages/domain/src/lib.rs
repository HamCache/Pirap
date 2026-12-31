#![forbid(unsafe_code)]

mod text;

pub mod changes;
pub mod doc_path;
pub mod document;
pub mod draft;
pub mod env_file;
pub mod format;
pub mod git;
pub mod graph;
pub mod hash;
pub mod history;
pub mod labels;
pub mod lookup;
pub mod name;
pub mod redact;
pub mod request;
pub mod secret;
pub mod secret_guess;
pub mod settings;
pub mod state;
pub mod time;
pub mod variable;

pub use changes::{
    CannotConvert, ChangeKind, ChangeList, ChangeSide, ChangedFile, Changes, DiffLine, FileDiff,
    Hunk, IndexId, LineDiff, Operation, WorkspacePath, WorkspacePathError,
};
pub use doc_path::{DocKind, DocPath, PathError};
pub use document::{
    AuthData, Document, Environment, Extra, Globals, Group, HeaderEntry, HeaderSet, ImportSource,
    Scripts, Workspace,
};
pub use draft::Draft;
pub use format::FormatVersion;
pub use git::{BranchInfo, BranchKey, BranchName, CommitId, CommitInfo, Head, RefLabel};
pub use hash::{ContentHash, ContentHasher};
pub use history::{
    Actor, ClientName, EntryId, Event, EventStamp, HistoryEntry, HistoryFilter, HistoryMenu,
    LoggedEntry, LoggedEvent, StoredEntry,
};
pub use labels::{LabelledNames, LabelsOfBranches};
pub use lookup::{Level, LevelValues, LookupScope, Resolved, ResolvedValue, RunValue, ValueSource};
pub use name::{FileStem, NameError, VarName, clash_key};
pub use redact::{RawText, RedactedText, Redactor};
pub use secret::{LocalMap, SecretMap, SecretSlot, SecretValue};
pub use settings::{
    FilesLayout, HistoryLimits, LanguageCode, LimitError, RecentWorkspace, Settings, SidebarWidth,
    Theme, WindowPlace,
};
pub use state::{RunningCommit, SourceHashes, TabMenu, TabSet, WorkspaceRoot, WorkspaceState};
pub use time::Timestamp;
pub use variable::{ImportKind, Origin, Variable, VariableValue};
