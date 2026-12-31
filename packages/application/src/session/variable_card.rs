use std::collections::BTreeMap;
use std::fmt;

use pirap_domain::{
    DocKind, DocPath, Level, LevelValues, LocalMap, LookupScope, ResolvedValue, RunValue,
    SecretMap, SecretSlot, ValueSource, VarName, Variable,
};

use super::place::EditPlace;
use super::{Entry, State, WorkspaceSession};
use crate::ports::StoreError;
use crate::variables::{SeenValue, Sheet};

#[derive(Clone, PartialEq, Eq)]
pub enum ShownValue {
    Plain(String),
    Secret { is_on_this_computer: bool },
}

impl fmt::Debug for ShownValue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Plain(_) => "Plain",
            Self::Secret { .. } => "Secret",
        })
    }
}

impl From<ResolvedValue> for ShownValue {
    fn from(value: ResolvedValue) -> Self {
        match value {
            ResolvedValue::Plain(text) => Self::Plain(text),
            ResolvedValue::Secret(_) => Self::Secret {
                is_on_this_computer: true,
            },
            ResolvedValue::SecretNotOnThisComputer => Self::Secret {
                is_on_this_computer: false,
            },
        }
    }
}

impl From<SeenValue<'_>> for ShownValue {
    fn from(value: SeenValue<'_>) -> Self {
        match value {
            SeenValue::Plain(text) => Self::Plain(text.to_owned()),
            SeenValue::Secret(secret) => Self::Secret {
                is_on_this_computer: secret.is_some(),
            },
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValueInUse {
    pub value: ShownValue,
    pub level: Level,
    pub source: ValueSource,
    pub holder: Option<ValueHolder>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValueHolder {
    pub document: DocPath,
    pub title: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Standing {
    Empty,
    InUse,
    Overridden,
    SwitchedOff,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DraftBeside {
    None,
    OfOtherVariables,
    OfThisVariable,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CardSlot {
    pub place: EditPlace,
    pub title: String,
    pub value: Option<ShownValue>,
    pub standing: Standing,
    pub draft: DraftBeside,
    pub problem: Option<StoreError>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VariableCard {
    pub name: VarName,
    pub in_use: Option<ValueInUse>,
    pub is_secret_somewhere: bool,
    pub collection: Option<CardSlot>,
    pub environment: CardSlot,
}

struct OneLevel {
    path: DocPath,
    title: String,
    variables: Vec<Variable>,
    locals: LocalMap,
    secrets: SecretMap,
}

impl OneLevel {
    fn of(path: &DocPath, sheet: Sheet<'_>, name: &VarName) -> Self {
        let variables = sheet.document.variables().iter();
        let written = sheet.secret(name).cloned();
        let written = written.map(|value| (SecretSlot::variable(name), value));
        let mut locals = sheet.locals_in_use();
        let mut from_scripts = sheet.secrets_from_scripts_in_use();
        locals.retain(|other, _| other == name);
        from_scripts.retain(|slot, _| slot.as_set_by_a_script().as_ref() == Some(name));
        Self {
            path: path.clone(),
            title: sheet.document.title(path).to_owned(),
            variables: variables.filter(|v| v.name == *name).cloned().collect(),
            locals: local.map(|text| (name.clone(), text)).into_iter().collect(),
            secrets: secret
                .map(|value| (SecretSlot::variable(name), value))
                .into_iter()
                .collect(),
        }
    }

    fn values(&self) -> LevelValues<'_> {
        LevelValues {
            variables: &self.variables,
            locals: &self.locals,
            secrets: &self.secrets,
        }
    }
}

struct LevelsAround {
    environment: Option<OneLevel>,
    folders_innermost_first: Vec<OneLevel>,
    collection: Option<OneLevel>,
    global: Option<OneLevel>,
}

impl LevelsAround {
    fn value_in_use(
        &self,
        name: &VarName,
        run: &BTreeMap<VarName, RunValue>,
    ) -> Option<ValueInUse> {
        let folders = self.folders_innermost_first.iter();
        let scope = LookupScope {
            run: run.clone(),
            environment: self.environment.as_ref().map(OneLevel::values),
            flow: None,
            folders_innermost_first: folders.map(OneLevel::values).collect(),
            collection: self.collection.as_ref().map(OneLevel::values),
            global: self.global.as_ref().map(OneLevel::values),
        };
        let resolved = scope.resolve(name)?;
        let holder = self.holder(resolved.level).map(|level| ValueHolder {
            document: level.path.clone(),
            title: level.title.clone(),
        });
        Some(ValueInUse {
            value: resolved.value.into(),
            level: resolved.level,
            source: resolved.source,
            holder,
        })
    }

    fn holder(&self, level: Level) -> Option<&OneLevel> {
        match level {
            Level::Run | Level::Flow => None,
            Level::Environment => self.environment.as_ref(),
            Level::Folder { depth } => self.folders_innermost_first.get(depth),
            Level::Collection => self.collection.as_ref(),
            Level::Global => self.global.as_ref(),
        }
    }
}

fn groups_around(used_in: &DocPath) -> impl Iterator<Item = DocPath> {
    let is_a_group = matches!(used_in.kind(), DocKind::Collection | DocKind::Folder);
    let first = if is_a_group {
        Some(used_in.clone())
    } else {
        used_in.enclosing_group()
    };
    std::iter::successors(first, DocPath::enclosing_group)
}

impl State {
    fn levels_around(&self, used_in: &DocPath, name: &VarName) -> LevelsAround {
        let level = |path: &DocPath| Some(OneLevel::of(path, self.sheet(path)?, name));
        let groups = groups_around(used_in);
        let (collections, folders): (Vec<_>, Vec<_>) =
            groups.partition(|path| path.kind() == DocKind::Collection);
        LevelsAround {
            environment: self.active_environment().and_then(level),
            folders_innermost_first: folders.iter().filter_map(level).collect(),
            collection: collections.first().and_then(level),
            global: level(&DocPath::globals()),
        }
    }

    fn card_slot(&self, path: &DocPath, name: &VarName, in_use: Option<&ValueInUse>) -> CardSlot {
        let sheet = self.sheet(path);
        let written = sheet.and_then(|sheet| sheet.written(name));
        let is_in_use = in_use.is_some_and(|in_use| {
            let holder = in_use.holder.as_ref();
            in_use.source != ValueSource::LocalFile
                && holder.is_some_and(|holder| holder.document == *path)
        });
        let standing = match written {
            None => Standing::Empty,
            Some((variable, _)) if !variable.enabled => Standing::SwitchedOff,
            Some(_) if is_in_use => Standing::InUse,
            Some(_) => Standing::Overridden,
        };
        let draft = match (self.drafts.contains_key(path), sheet) {
            (true, Some(sheet)) if sheet.changes_the_variable(name) => DraftBeside::OfThisVariable,
            (true, _) => DraftBeside::OfOtherVariables,
            (false, _) => DraftBeside::None,
        };
        CardSlot {
            place: EditPlace::new(
                self.head.branch.clone(),
                path.clone(),
                self.ready(path).cloned(),
            ),
            title: sheet
                .map_or(path.file_stem(), |sheet| sheet.document.title(path))
                .to_owned(),
            value: written.map(|(_, value)| value.into()),
            standing,
            draft,
            problem: match self.documents.get(path) {
                Some(Entry::Broken(error)) => Some(error.clone()),
                Some(Entry::Ready(_)) | None => None,
            },
        }
    }
}

impl WorkspaceSession {
    pub fn variable_card(
        &self,
        used_in: &DocPath,
        name: &VarName,
        run: &BTreeMap<VarName, RunValue>,
    ) -> VariableCard {
        let (card, sources) = {
            let state = self.state();
            let in_use = state.levels_around(used_in, name).value_in_use(name, run);
            let slot = |path: &DocPath| state.card_slot(path, name, in_use.as_ref());
            let collection = groups_around(used_in)
                .find(|path| path.kind() == DocKind::Collection && state.knows(path));
            let globals = DocPath::globals();
            let card = VariableCard {
                name: name.clone(),
                is_secret_somewhere: false,
                collection: collection.as_ref().map(slot),
                environment: slot(state.active_environment().unwrap_or(&globals)),
                in_use,
            };
            (card, state.secret_sources())
        };
        VariableCard {
            is_secret_somewhere: !sources.documents_where_it_is_secret(name).is_empty(),
            ..card
        }
    }
}
