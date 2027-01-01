use std::path::PathBuf;

use gpui_kit::SharedString;
use pirap_application::session::ImportGroup;
use pirap_application::session::{Deletion, EditPlace};
use pirap_domain::env_file::{ImportWarning, LeftOut};
use pirap_domain::history::ExportFormat;
use pirap_domain::{DocPath, FormatVersion, ImportKind, SecretValue, VarName};

use crate::shared::variables::Variables;
use crate::shared::{Exposed, Leak, document_name};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Access {
    Free,
    NewerDraft,
    Unreadable,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Deleting {
    pub document: DocPath,
    pub title: SharedString,
    pub edits: usize,
    pub files: Deletion,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EnvironmentItem {
    pub path: DocPath,
    pub title: SharedString,
    pub variables: usize,
    pub needs_a_look: bool,
    pub access: Access,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Shown {
    Plain(SharedString),
    Hidden,
    Missing,
    Revealed(SecretValue),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VariableKind {
    Normal,
    ThisMacOnly,
    Secret,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Source {
    Typed,
    Script,
    ScriptLabelled,
    ScriptSaved,
    File(ImportKind, SharedString),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VariableRow {
    pub name: VarName,
    pub value: Shown,
    pub kind: VariableKind,
    pub source: Source,
    pub is_from_script: bool,
    pub is_in_the_file: bool,
    pub is_edited: bool,
    pub is_off: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VariableEdit {
    Rename(VarName),
    Value(SecretValue),
    Enabled(bool),
    Secret(bool),
    Remove,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Edit {
    pub document: DocPath,
    pub place: Option<EditPlace>,
    pub change: Change,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Change {
    Variable {
        name: VarName,
        edit: VariableEdit,
    },
    Add(NewVariable),
    Restore {
        removed: VarName,
        variable: NewVariable,
        is_secret: bool,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewVariable {
    pub name: VarName,
    pub value: SecretValue,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Saved {
    Plainly,
    Labelled(Vec<VarName>),
    AsTyped,
    NotSecret,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EnvironmentNotice {
    DraftIsNewer,
    DraftNotKept,
    SourceAsks {
        key: String,
        path: SharedString,
    },
    SourceChanged {
        file: SharedString,
        variables: usize,
    },
    SourceUnread(SharedString),
    ChangedOutside,
    DeletedOutside,
    BrokenOutside,
    Saved(Saved),
    Exported {
        file: PathBuf,
        secrets: usize,
        with_secrets: bool,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Compared {
    New,
    Changed,
    Same,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportRow {
    pub name: VarName,
    pub value: SecretValue,
    pub compared: Compared,
    pub is_chosen: bool,
    pub is_secret: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImportReason {
    UnclosedQuote,
    UnclosedCommand,
    TextAfterQuote,
    EndsEarly,
    Syntax,
    WrongType,
    TooManyAliases,
    NoServices,
    NotThisFormat,
    NotAPair,
    TooLarge,
    TooDeep,
    NotText,
    Missing,
    OutsideWorkspace,
    NoPermission,
    Unreadable,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportProblem {
    pub line: Option<usize>,
    pub reason: ImportReason,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Imported {
    NoFile,
    Reading,
    Rows {
        rows: Vec<ImportRow>,
        warnings: Vec<ImportWarning>,
        gone: Vec<VarName>,
    },
    Problem(ImportProblem),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportModel {
    pub kind: ImportKind,
    pub file: PathBuf,
    pub shown_as: SharedString,
    pub services: Vec<ImportGroup>,
    pub service: Option<String>,
    pub result: Imported,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Original {
    pub variable: SharedString,
    pub environment: SharedString,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GuardedValue {
    pub place: SharedString,
    pub value: SecretValue,
    pub can_be_labelled: bool,
    pub copy_of: Option<Original>,
    pub secret_in: Option<SharedString>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GuardModel {
    pub values: Vec<GuardedValue>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Kept {
    AsTyped,
    Decided { not_secret: Vec<usize> },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExportedAs {
    Normal(SharedString),
    ThisMacOnly(SharedString),
    Secret { has_value: bool },
    LikelyCredential,
}

impl ExportedAs {
    pub fn is_sensitive(&self) -> bool {
        match self {
            Self::Normal(_) | Self::ThisMacOnly(_) => false,
            Self::Secret { .. } | Self::LikelyCredential => true,
        }
    }

    pub fn holds_a_secret(&self) -> bool {
        match self {
            Self::Normal(_) | Self::ThisMacOnly(_) | Self::Secret { has_value: false } => false,
            Self::Secret { has_value: true } | Self::LikelyCredential => true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExportRow {
    pub name: VarName,
    pub value: ExportedAs,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WriteFailure {
    ReadOnly,
    DiskFull,
    Other,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExportProblem {
    pub folder: PathBuf,
    pub failure: WriteFailure,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExportModel {
    pub format: ExportFormat,
    pub with_secrets: bool,
    pub rows: Vec<ExportRow>,
    pub left_out: Vec<LeftOut>,
    pub problem: Option<ExportProblem>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BrokenFile {
    Invalid { line: Option<usize> },
    NewerFormat(FormatVersion),
    NoPermission,
    Link,
    Unreadable,
}

#[derive(Debug, Clone, Default)]
pub struct EnvironmentModel {
    pub is_loading: bool,
    pub items: Vec<EnvironmentItem>,
    pub active: Option<DocPath>,
    pub shown: Option<DocPath>,
    pub place: Option<EditPlace>,
    pub rows: Vec<VariableRow>,
    pub edits: usize,
    pub broken: Option<BrokenFile>,
    pub notice: Option<EnvironmentNotice>,
    pub leak: Option<Leak>,
    pub exposed: Option<Exposed>,
    pub deleting: Option<Deleting>,
    pub strays: Vec<SecretValue>,
    pub import: Option<ImportModel>,
    pub guard: Option<GuardModel>,
    pub export: Option<ExportModel>,
    pub found: Vec<(ImportKind, PathBuf, SharedString)>,
}

impl EnvironmentModel {
    pub fn asks_something(&self) -> bool {
        self.guard.is_some() || self.export.is_some() || self.deleting.is_some()
    }

    pub fn variables(&self) -> Variables<'_> {
        Variables {
            document: self.shown.as_ref(),
            place: self.place.as_ref(),
            rows: &self.rows,
            is_loading: self.is_loading,
            is_read_only: self.is_read_only(),
        }
    }

    pub fn is_read_only(&self) -> bool {
        self.notice == Some(EnvironmentNotice::DraftIsNewer)
    }

    pub fn title(&self, document: &DocPath) -> SharedString {
        self.items
            .iter()
            .find(|item| item.path == *document)
            .map_or_else(|| document_name(document), |item| item.title.clone())
    }
}
