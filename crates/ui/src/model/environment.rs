use std::path::PathBuf;

use gpui_kit::SharedString;
use pirap_domain::history::ExportFormat;
use pirap_domain::{DocPath, ImportKind, SecretValue, VarName};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EnvironmentItem {
    pub path: DocPath,
    pub variables: usize,
    pub needs_a_look: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Shown {
    Plain(SharedString),
    Hidden,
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
    pub is_edited: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VariableEdit {
    Rename(VarName),
    Value(SecretValue),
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
    SourceChanged {
        file: SharedString,
        variables: usize,
    },
    ChangedOutside,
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
    pub value: Shown,
    pub compared: Compared,
    pub is_chosen: bool,
    pub is_secret: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImportReason {
    UnclosedQuote,
    NotThisFormat,
    NotAPair,
    TooLarge,
    TooDeep,
    NotText,
    Missing,
    NoPermission,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportProblem {
    pub line: Option<usize>,
    pub reason: ImportReason,
    pub excerpt: Option<SharedString>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Imported {
    Reading,
    Rows {
        rows: Vec<ImportRow>,
        skipped: usize,
    },
    Problem(ImportProblem),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportModel {
    pub kind: ImportKind,
    pub file: PathBuf,
    pub shown_as: SharedString,
    pub result: Imported,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GuardedValue {
    pub name: VarName,
    pub value: SecretValue,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GuardModel {
    pub values: Vec<GuardedValue>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Kept {
    AsTyped,
    Decided { not_secret: Vec<VarName> },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExportedAs {
    Normal(SharedString),
    ThisMacOnly(SharedString),
    Secret,
    LikelyCredential,
}

impl ExportedAs {
    pub fn is_sensitive(&self) -> bool {
        match self {
            Self::Normal(_) | Self::ThisMacOnly(_) => false,
            Self::Secret | Self::LikelyCredential => true,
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
    pub problem: Option<ExportProblem>,
}

#[derive(Debug, Clone, Default)]
pub struct EnvironmentModel {
    pub is_loading: bool,
    pub items: Vec<EnvironmentItem>,
    pub active: Option<DocPath>,
    pub shown: Option<DocPath>,
    pub rows: Vec<VariableRow>,
    pub edits: usize,
    pub notice: Option<EnvironmentNotice>,
    pub import: Option<ImportModel>,
    pub guard: Option<GuardModel>,
    pub export: Option<ExportModel>,
    pub found: Vec<(ImportKind, PathBuf, SharedString)>,
}
