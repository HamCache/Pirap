use std::collections::{BTreeMap, BTreeSet, HashMap};

use pirap_domain::template::placeholders;
use pirap_domain::{
    DocKind, DocPath, Level as LevelName, LevelValues, LocalValue, LookupScope, Reach, Resolved,
    ResolvedValue, ScriptValue, SecretSlot, SecretValue, VarName, Variable, VariableValue,
};

use super::TreeError;
use super::comparing::Effort;
use crate::document_fields::{Renames, with_other_names_in};
use crate::sending::{Level, secret_script_value};
use crate::variables::names_set_secretly_by_scripts;

pub(super) type NestedNames = BTreeMap<VarName, BTreeSet<VarName>>;

#[derive(Clone)]
pub(super) struct Indexed {
    level: Level,
    by_name: HashMap<VarName, Vec<Variable>>,
}

impl From<Level> for Indexed {
    fn from(mut level: Level) -> Self {
        let mut by_name: HashMap<VarName, Vec<Variable>> = HashMap::new();
        for variable in std::mem::take(&mut level.variables) {
            let named = by_name.entry(variable.name.clone()).or_default();
            named.push(variable);
        }
        Self { level, by_name }
    }
}

impl Indexed {
    fn named(&self, name: &VarName) -> &[Variable] {
        self.by_name.get(name).map_or(&[], Vec::as_slice)
    }

    fn values_of(&self, name: &VarName) -> LevelValues<'_> {
        LevelValues {
            variables: self.named(name),
            locals: &self.level.locals,
            secrets: &self.level.secrets,
        }
    }
}

#[derive(Default)]
pub(super) struct Surroundings {
    folders: Vec<Indexed>,
    collection: Option<Indexed>,
    pub around_all: Option<Indexed>,
}

#[derive(Clone, PartialEq)]
pub(super) struct Found {
    pub home: DocPath,
    pub value: ResolvedValue,
    pub variable: Option<Variable>,
    pub secret: Option<SecretValue>,
    pub local: Option<LocalValue>,
    pub secret_from_a_script: Option<ScriptValue>,
}

impl Surroundings {
    pub fn of(groups: Vec<Level>, globals: Option<Indexed>) -> Self {
        let (collections, folders): (Vec<_>, Vec<_>) = groups
            .into_iter()
            .partition(|level| level.path.kind() == DocKind::Collection);
        Self {
            folders: folders.into_iter().map(Indexed::from).collect(),
            collection: collections.into_iter().next().map(Indexed::from),
            around_all: globals,
        }
    }

    pub fn of_an_environment(level: Level) -> Self {
        Self::of(Vec::new(), Some(level.into()))
    }

    pub fn resolve(&self, name: &VarName, environment: Option<&Indexed>) -> Option<Resolved> {
        let scope = LookupScope {
            environment: environment.map(|level| level.values_of(name)),
            folders_innermost_first: self
                .folders
                .iter()
                .map(|level| level.values_of(name))
                .collect(),
            collection: self.collection.as_ref().map(|level| level.values_of(name)),
            global: self.around_all.as_ref().map(|level| level.values_of(name)),
            ..LookupScope::default()
        };
        scope.resolve(name)
    }

    pub fn find(&self, name: &VarName) -> Option<Found> {
        let resolved = self.resolve(name, None)?;
        let level = match resolved.level {
            LevelName::Folder { depth } => self.folders.get(depth)?,
            LevelName::Collection => self.collection.as_ref()?,
            LevelName::Global => self.around_all.as_ref()?,
            LevelName::Run | LevelName::Environment | LevelName::Flow => return None,
        };
        let named = level.named(name).iter();
        let level = &level.level;
        Some(Found {
            home: level.path.clone(),
            value: resolved.value,
            variable: named.rev().find(|one| one.enabled).cloned(),
            secret: level.secrets.get(&SecretSlot::variable(name)).cloned(),
            local: level.locals.get(name).cloned(),
            secret_from_a_script: secret_script_value(&level.secrets, name),
        })
    }

    pub fn has(&self, name: &VarName) -> bool {
        self.resolve(name, None).is_some()
    }

    fn levels(&self) -> impl Iterator<Item = &Indexed> {
        let groups = self.folders.iter().chain(&self.collection);
        groups.chain(&self.around_all)
    }

    pub fn declares_in(&self, home: &DocPath, name: &VarName) -> bool {
        let mut at_home = self.levels().filter(|one| one.level.path == *home);
        at_home.any(|level| !level.named(name).is_empty())
    }

    pub fn names_behind(
        &self,
        used: &BTreeSet<VarName>,
        effort: &mut Effort,
    ) -> Result<NestedNames, TreeError> {
        let mut nested = NestedNames::new();
        let mut waiting: Vec<VarName> = used.iter().cloned().collect();
        while let Some(name) = waiting.pop() {
            if nested.contains_key(&name) {
                continue;
            }
            let found = self.find(&name);
            effort.spend(found.as_ref().map_or(0, Found::bytes))?;
            let names = found.map(|found| found.names()).unwrap_or_default();
            waiting.extend(names.iter().cloned());
            nested.insert(name, names);
        }
        Ok(nested)
    }

    pub fn declared(&self) -> BTreeSet<VarName> {
        let declared = self.levels().flat_map(|one| {
            let from_scripts = names_set_secretly_by_scripts(&one.level.secrets);
            let known = one.by_name.keys().chain(one.level.locals.keys()).cloned();
            known.chain(from_scripts)
        });
        declared.collect()
    }
}

pub(super) fn bytes_in(value: &ResolvedValue) -> usize {
    match value {
        ResolvedValue::Plain(text) => text.len(),
        ResolvedValue::Secret(secret) => secret.expose().len(),
        ResolvedValue::SecretNotOnThisComputer => 0,
    }
}

impl Found {
    pub fn bytes(&self) -> usize {
        bytes_in(&self.value)
    }

    pub fn names(&self) -> BTreeSet<VarName> {
        let written = self.variable.as_ref().map(|variable| &variable.value);
        let written = match written {
            Some(VariableValue::Plain(text)) => Some(text.as_str()),
            Some(VariableValue::Secret) | None => None,
        };
        let is_secret = !matches!(self.value, ResolvedValue::Plain(_));
        let from_a_script = self.local.as_ref().filter(|_| !is_secret);
        let from_a_script = from_a_script.map(LocalValue::text);
        let texts = written.into_iter().chain(from_a_script);
        let names = texts.flat_map(placeholders).map(|one| one.name);
        names.collect()
    }

    pub fn renamed(mut self, renames: &Renames) -> Self {
        let change = |text: &mut String| {
            if let Some(changed) = with_other_names_in(text, renames) {
                *text = changed;
            }
        };
        if let ResolvedValue::Plain(text) = &mut self.value {
            change(text);
            self.local = self.local.map(|local| {
                let changed = with_other_names_in(local.text(), renames);
                changed.map_or_else(|| local.clone(), |text| local.with_text(text))
            });
        }
        let variable = self.variable.as_mut().map(|variable| &mut variable.value);
        if let Some(VariableValue::Plain(text)) = variable {
            change(text);
        }
        self
    }

    pub fn is_secret(&self) -> bool {
        let variable = self.variable.as_ref();
        variable.is_some_and(Variable::is_secret) || self.secret_from_a_script.is_some()
    }

    fn is_marked_as_strictly_as(&self, other: &Self) -> bool {
        let reach_of = |found: &Self| {
            let local = found.local.as_ref();
            local.map_or(Reach::NothingPrivate, |local| local.reach.clone())
        };
        reach_of(self).is_as_strict_as(&reach_of(other))
    }

    pub fn says_the_same_as(&self, other: &Self) -> bool {
        use ResolvedValue::{Plain, Secret};
        match (&self.value, &other.value) {
            (Plain(one), Plain(two)) => one == two && self.is_marked_as_strictly_as(other),
            (Secret(one), Secret(other)) => one == other,
            (Plain(plain), Secret(secret)) | (Secret(secret), Plain(plain)) => {
                plain == secret.expose() && placeholders(plain).is_empty()
            }
            (ResolvedValue::SecretNotOnThisComputer, _)
            | (_, ResolvedValue::SecretNotOnThisComputer) => false,
        }
    }
}
