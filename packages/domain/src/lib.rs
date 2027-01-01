#![forbid(unsafe_code)]

mod secret_field;
mod text;

pub mod address;
pub mod base64url;
pub mod changes;
pub mod cookie;
pub mod delivery;
pub mod doc_path;
pub mod document;
pub mod draft;
pub mod dynamic;
pub mod env_file;
pub mod format;
pub mod git;
pub mod graph;
pub mod graphql;
pub mod hash;
pub mod history;
mod host_spellings;
pub mod json_text;
pub mod kept_body;
pub mod labels;
pub mod lookup;
pub mod menu_order;
pub mod name;
pub mod package_lock;
pub mod package_registry;
pub mod package_version;
pub mod pkce;
pub mod redact;
pub mod request;
pub mod script_names;
mod script_value;
pub mod secret;
pub mod secret_guess;
pub mod settings;
pub mod snippet;
pub mod state;
pub mod template;
pub mod time;
pub mod tree_order;
pub mod url_text;
pub mod variable;
pub mod variable_text;

pub use address::{Address, AddressError};
pub use changes::{
    CannotConvert, ChangeKind, ChangeList, ChangeSide, ChangedFile, Changes, DiffLine, FileDiff,
    Hunk, IndexId, LineDiff, Operation, WorkspacePath, WorkspacePathError,
};
pub use cookie::{Cookie, CookieRefusal, Cookies, SameSite};
pub use delivery::{Carried, CertificateOfARow, Delivery, Destination, Speaks, Through};
pub use doc_path::{DocKind, DocPath, PathError};
pub use document::{
    AuthData, CertificateId, CertificateIdError, CertificateKind, CertificateRow, Document,
    Environment, Extra, Globals, Group, HeaderEntry, HeaderSet, ImportSource, Presets, RequestKind,
    Scripts, Workspace,
};
pub use draft::Draft;
pub use dynamic::DynamicVariable;
pub use format::FormatVersion;
pub use git::{BranchInfo, BranchKey, BranchName, CommitId, CommitInfo, Head, RefLabel};
pub use hash::{ContentHash, ContentHasher};
pub use history::{
    Actor, ClientName, EntryId, Event, EventStamp, HistoryEntry, HistoryFilter, HistoryMenu,
    LoggedEntry, LoggedEvent, StoredEntry,
};
pub use host_spellings::{spellings_in_another_host, spellings_in_the_host};
pub use kept_body::{KeptBodies, KeptBody, KeptContent, KeptRow, KeptValue, StoredBodies};
pub use labels::{LabelledNames, LabelsOfBranches};
pub use lookup::{Level, LevelValues, LookupScope, Resolved, ResolvedValue, RunValue, ValueSource};
pub use menu_order::{MenuOrder, RailMenu, SavedMenuOrder};
pub use name::{FileStem, NameError, VarName, clash_key};
pub use package_lock::{
    ChecksumError, LockedPackage, MOST_PACKAGE_BYTES, PackageChecksum, PackageDependencies,
    PackageId, PackageLock, PackageName, Registry, WrongPackage,
};
pub use package_registry::{
    MOST_PACKAGES_OF_ONE, PackageOffers, PlannedPackage, RegistryError, plan_packages,
};
pub use package_version::{PackageVersion, VersionError, VersionRange};
pub use redact::{RawText, RedactedText, Redactor};
pub use script_value::ScriptValue;
pub use secret::{
    LocalMap, LocalValue, Reach, SecretMap, SecretSlot, SecretValue, ServerOrigin, TokenSlot,
    secret_set_by_a_script,
};
pub use secret_field::SecretField;
pub use settings::{
    DevToolsHeight, DevToolsTab, FilesLayout, HistoryLimits, LanguageCode, LimitError,
    RecentWorkspace, Settings, SidebarWidth, Theme, WindowPlace,
};
pub use snippet::Snippet;
pub use state::{RunningCommit, SourceHashes, TabMenu, TabSet, WorkspaceRoot, WorkspaceState};
pub use time::Timestamp;
pub use tree_order::NamedPath;
pub use variable::{ImportKind, Origin, Variable, VariableValue};
pub use variable_text::{ReadVariables, TextProblem, WhyUnreadable};
