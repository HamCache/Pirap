use std::collections::{HashMap, HashSet};

use crate::document::{Environment, ImportSource};
pub use crate::history::ExportFormat;
use crate::lookup::LevelValues;
use crate::name::{NameError, VarName};
use crate::redact::Redactor;
use crate::secret::{SecretMap, SecretSlot, SecretValue, secret_set_by_a_script};
use crate::secret_guess::{SecretPart, guess};
use crate::variable::{ImportKind, Origin, Variable, VariableValue};

pub const MAX_IMPORT_BYTES: usize = 5 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportedVariable {
    pub name: VarName,
    pub value: SecretValue,
    pub line: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportedGroup {
    pub title: Option<String>,
    pub variables: Vec<ImportedVariable>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[must_use]
pub struct ImportedFile {
    pub kind: ImportKind,
    pub groups: Vec<ImportedGroup>,
    pub warnings: Vec<ImportWarning>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportWarning {
    pub line: usize,
    pub name: Option<VarName>,
    pub reason: WarningReason,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WarningReason {
    ReferenceKeptAsText,
    CommandKeptAsText,
    CommandSkipped,
    AssignmentInsideBlockSkipped,
    RepeatedName { first_line: usize },
    NoValueInFile,
    NullReadAsEmpty,
    NestedValueSkipped,
    NameSkipped(NameError),
    OtherFileNotRead,
    OtherDocumentSkipped,
    FolderUnknown,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ImportError {
    #[error("the file is larger than {limit} bytes")]
    TooLarge { limit: usize },
    #[error("this version cannot import this kind of file")]
    UnsupportedKind(ImportKind),
    #[error("line {line}, column {column}: {reason}")]
    Broken {
        line: usize,
        column: usize,
        reason: BrokenReason,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum BrokenReason {
    #[error("a quote is opened and not closed")]
    UnclosedQuote,
    #[error("a command is opened and not closed")]
    UnclosedCommand,
    #[error("there is text after the closing quote")]
    TextAfterQuote,
    #[error("this is not NAME=value")]
    NotAnAssignment,
    #[error("the file ends too early")]
    UnexpectedEnd,
    #[error("the syntax is wrong")]
    Syntax,
    #[error("names and values are expected here")]
    NotNamesAndValues,
    #[error("a value of another type is expected here")]
    WrongType,
    #[error("the nesting is too deep")]
    TooDeep,
    #[error("the aliases expand to too much")]
    TooManyAliases,
    #[error("there are no services")]
    NoServices,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Change {
    Added,
    Changed,
    Same,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportRow {
    pub variable: ImportedVariable,
    pub change: Change,
    pub is_secret: bool,
    pub secret_parts: Vec<SecretPart>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceChanges {
    pub rows: Vec<ImportRow>,
    pub gone: Vec<VarName>,
}

pub fn import_rows(
    incoming: &[ImportedVariable],
    environment: &Environment,
    secrets: &SecretMap,
    is_not_secret: impl Fn(&VarName, &str) -> bool,
) -> Vec<ImportRow> {
    let current = variables_in_use(&environment.variables);
    incoming
        .iter()
        .map(|variable| {
            let text = variable.value.expose();
            let before = current.get(&variable.name).copied();
            let change = match before.map(|before| &before.value) {
                None => Change::Added,
                Some(VariableValue::Plain(value)) if value == text => Change::Same,
                Some(VariableValue::Secret)
                    if secrets.get(&SecretSlot::variable(&variable.name))
                        == Some(&variable.value) =>
                {
                    Change::Same
                }
                Some(VariableValue::Plain(_) | VariableValue::Secret) => Change::Changed,
            };
            let secret_parts = if is_not_secret(&variable.name, text) {
                Vec::new()
            } else {
                guess(variable.name.as_str(), text)
            };
            ImportRow {
                variable: variable.clone(),
                change,
                is_secret: !secret_parts.is_empty() || before.is_some_and(Variable::is_secret),
                secret_parts,
            }
        })
        .collect()
}

pub fn source_changes(
    source: &ImportSource,
    incoming: &[ImportedVariable],
    environment: &Environment,
    secrets: &SecretMap,
    is_not_secret: impl Fn(&VarName, &str) -> bool,
) -> SourceChanges {
    let mut rows = import_rows(incoming, environment, secrets, is_not_secret);
    rows.retain(|row| row.change != Change::Same);
    let sources_of_this_kind = environment
        .sources
        .iter()
        .filter(|known| known.kind == source.kind)
        .count();
    let still_there: HashSet<&VarName> = incoming.iter().map(|variable| &variable.name).collect();
    let origin = Origin::Imported(source.kind.clone());
    let key = source.key();
    let came_from_it = |variable: &Variable| match &variable.source {
        Some(known) => *known == key,
        None => sources_of_this_kind <= 1,
    };
    let gone = environment
        .variables
        .iter()
        .filter(|variable| variable.origin == origin && came_from_it(variable))
        .map(|variable| variable.name.clone())
        .filter(|name| !still_there.contains(name))
        .collect();
    SourceChanges { rows, gone }
}

impl ExportFormat {
    pub fn file_ending(self) -> &'static str {
        match self {
            Self::Dotenv => ".env",
            Self::Json => ".json",
            Self::Postman => ".postman_environment.json",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SecretsInExport {
    LeaveEmpty,
    Write,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Sensitivity {
    Plain,
    LooksSecret,
    Secret,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExportRow {
    pub name: VarName,
    pub value: Option<SecretValue>,
    pub sensitivity: Sensitivity,
    pub is_local: bool,
    pub enabled: bool,
}

impl ExportRow {
    pub fn text_in_file(&self, secrets: SecretsInExport) -> &str {
        let is_written = match (secrets, self.sensitivity) {
            (SecretsInExport::Write, _) | (SecretsInExport::LeaveEmpty, Sensitivity::Plain) => true,
            (SecretsInExport::LeaveEmpty, Sensitivity::LooksSecret | Sensitivity::Secret) => false,
        };
        self.value
            .as_ref()
            .filter(|_| is_written)
            .map_or("", SecretValue::expose)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[must_use]
pub struct ExportedFile {
    pub text: SecretValue,
    pub left_out: Vec<LeftOut>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LeftOut {
    pub name: VarName,
    pub reason: LeftOutReason,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LeftOutReason {
    SwitchedOff,
    NameNotPossibleInFormat,
}

pub fn export_rows(
    values: LevelValues<'_>,
    other_secrets: &[SecretValue],
    is_not_secret: impl Fn(&VarName, &str) -> bool,
) -> Vec<ExportRow> {
    let declared = variables_in_use(values.variables);
    let mut written = HashSet::new();
    let mut names: Vec<VarName> = values.variables.iter().map(|v| v.name.clone()).collect();
    names.extend(values.locals.keys().cloned());
    let from_scripts = values.secrets.keys();
    names.extend(from_scripts.filter_map(SecretSlot::as_set_by_a_script));
    names.retain(|name| written.insert(name.clone()));

    let mut rows: Vec<ExportRow> = names
        .into_iter()
        .map(|name| {
            let variable = declared.get(&name).copied();
            let enabled = variable.is_none_or(|variable| variable.enabled);
            let is_labelled = variable.is_some_and(Variable::is_secret);
            let secret = values
                .secrets
                .get(&SecretSlot::variable(&name))
                .filter(|_| is_labelled);
            let secret_from_a_script = secret_set_by_a_script(values.secrets, &name)
                .map(|(_, secret)| secret)
                .filter(|_| enabled);
            let local = values.locals.get(&name);
            let local = local.map(|value| SecretValue::new(value.text()));
            let local = secret_from_a_script.cloned().or(local).filter(|_| enabled);
            let value = match (&local, secret, variable.map(|variable| &variable.value)) {
                (Some(local), _, _) => Some(local.clone()),
                (None, Some(secret), _) => Some(secret.clone()),
                (None, None, Some(VariableValue::Plain(text))) => Some(SecretValue::new(text)),
                (None, None, Some(VariableValue::Secret) | None) => None,
            };
            let text = value.as_ref().map_or("", SecretValue::expose);
            let sensitivity = if is_labelled || secret_from_a_script.is_some() {
                Sensitivity::Secret
            } else if !is_not_secret(&name, text) && !guess(name.as_str(), text).is_empty() {
                Sensitivity::LooksSecret
            } else {
                Sensitivity::Plain
            };
            ExportRow {
                is_local: local.is_some(),
                name,
                value,
                sensitivity,
                enabled,
            }
        })
        .collect();
    let known = values.secrets.values().chain(other_secrets);
    mark_copies_of_secrets(&mut rows, known, is_not_secret);
    rows
}

fn mark_copies_of_secrets<'a>(
    rows: &mut [ExportRow],
    secrets: impl Iterator<Item = &'a SecretValue>,
    is_not_secret: impl Fn(&VarName, &str) -> bool,
) {
    const SHORTEST_COPY: usize = 6;

    let mut known: Vec<SecretValue> = secrets.cloned().collect();
    for row in rows.iter() {
        let text = row.value.as_ref().map_or("", SecretValue::expose);
        match row.sensitivity {
            Sensitivity::Secret => {
                known.push(SecretValue::new(text));
            }
            Sensitivity::LooksSecret => known.extend(
                guess(row.name.as_str(), text)
                    .into_iter()
                    .map(|part| SecretValue::new(&text[part.range])),
            ),
            Sensitivity::Plain => {}
        }
    }
    known.retain(|secret| secret.expose().len() >= SHORTEST_COPY);
    let known = Redactor::new(&known);
    for row in rows
        .iter_mut()
        .filter(|row| row.sensitivity == Sensitivity::Plain)
    {
        let text = row.value.as_ref().map_or("", SecretValue::expose);
        if known.finds_a_secret_in(text) && !is_not_secret(&row.name, text) {
            row.sensitivity = Sensitivity::LooksSecret;
        }
    }
}

fn variables_in_use(variables: &[Variable]) -> HashMap<&VarName, &Variable> {
    let mut in_use: HashMap<&VarName, &Variable> = HashMap::with_capacity(variables.len());
    for variable in variables {
        let is_replaced = in_use
            .get(&variable.name)
            .is_none_or(|before| variable.enabled || !before.enabled);
        if is_replaced {
            in_use.insert(&variable.name, variable);
        }
    }
    in_use
}
