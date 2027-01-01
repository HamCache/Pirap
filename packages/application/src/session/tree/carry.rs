use std::collections::{BTreeMap, BTreeSet};

use pirap_domain::template::placeholders;
use pirap_domain::{
    DocKind, DocPath, LevelValues, LookupScope, ResolvedValue, ScriptValue, SecretSlot,
    SecretValue, VarName, Variable, VariableValue,
};
use pirap_domain::{Level as LevelName, SecretMap};

use super::super::{Entry, ReadyDocument, State};
use super::{CarriedVariable, MovePreview, TreeError};
use crate::document_fields::{Renames, names_used, with_other_names_in};
use crate::sending::{Level, secret_script_value};
use crate::variables::{Sheet, names_set_secretly_by_scripts};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Reading {
    TheFiles,
    TheScreen,
}

#[derive(Default)]
pub(super) struct Surroundings {
    groups: Vec<Level>,
    globals: Option<Level>,
}

#[derive(Clone)]
struct Found {
    home: DocPath,
    value: ResolvedValue,
    variable: Option<Variable>,
    secret: Option<SecretValue>,
    local: Option<ScriptValue>,
    secret_from_a_script: Option<ScriptValue>,
}

fn values(level: &Level) -> LevelValues<'_> {
    LevelValues {
        variables: &level.variables,
        locals: &level.locals,
        secrets: &level.secrets,
    }
}

impl Surroundings {
    pub fn of_levels(groups: Vec<Level>) -> Self {
        Self {
            groups,
            globals: None,
        }
    }

    fn find(&self, name: &VarName) -> Option<Found> {
        let (collections, folders): (Vec<_>, Vec<_>) =
            (self.groups.iter()).partition(|level| level.path.kind() == DocKind::Collection);
        let scope = LookupScope {
            folders_innermost_first: folders.iter().copied().map(values).collect(),
            collection: collections.first().copied().map(values),
            global: self.globals.as_ref().map(values),
            ..LookupScope::default()
        };
        let resolved = scope.resolve(name)?;
        let level = match resolved.level {
            LevelName::Folder { depth } => *folders.get(depth)?,
            LevelName::Collection => *collections.first()?,
            LevelName::Global => self.globals.as_ref()?,
            LevelName::Run | LevelName::Environment | LevelName::Flow => return None,
        };
        let named = level.variables.iter().filter(|one| one.name == *name);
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
        self.find(name).is_some()
    }
}

impl Found {
    fn names(&self) -> BTreeSet<VarName> {
        let written = self.variable.as_ref().map(|variable| &variable.value);
        let written = match written {
            Some(VariableValue::Plain(text)) => Some(text.as_str()),
            Some(VariableValue::Secret) | None => None,
        };
        let is_secret = !matches!(self.value, ResolvedValue::Plain(_));
        let from_a_script = self.local.as_ref().filter(|_| !is_secret);
        let from_a_script = from_a_script.map(ScriptValue::text);
        let texts = written.into_iter().chain(from_a_script);
        let names = texts.flat_map(placeholders).map(|one| one.name);
        names.collect()
    }

    fn renamed(mut self, renames: &Renames) -> Self {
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

    fn is_secret(&self) -> bool {
        let variable = self.variable.as_ref();
        variable.is_some_and(Variable::is_secret) || self.secret_from_a_script.is_some()
    }

    fn says_the_same_as(&self, other: &Self) -> bool {
        use ResolvedValue::{Plain, Secret};
        match (&self.value, &other.value) {
            (Plain(one), Plain(other)) => one == other,
            (Secret(one), Secret(other)) => one == other,
            (Plain(plain), Secret(secret)) | (Secret(secret), Plain(plain)) => {
                plain == secret.expose() && placeholders(plain).is_empty()
            }
            (ResolvedValue::SecretNotOnThisComputer, _)
            | (_, ResolvedValue::SecretNotOnThisComputer) => false,
        }
    }
}

pub(super) struct Addition {
    pub name: VarName,
    pub variable: Option<Variable>,
    pub secret: Option<SecretValue>,
    pub local: Option<ScriptValue>,
    pub secret_from_a_script: Option<ScriptValue>,
}

pub(super) type Holder = (DocPath, VarName);

pub(super) struct Carrying<'a> {
    from: Surroundings,
    from_on_screen: Surroundings,
    to: Surroundings,
    to_on_screen: Surroundings,
    home: DocPath,
    home_in_the_file: Option<&'a ReadyDocument>,
    active_environment: Option<Surroundings>,
    names_of_environments: BTreeSet<VarName>,
    taken: BTreeSet<VarName>,
    fixed: BTreeSet<VarName>,
    settled: BTreeMap<VarName, VarName>,
    pub additions: Vec<Addition>,
    pub holders: BTreeMap<Holder, Holder>,
}

impl Carrying<'_> {
    pub fn settle(&mut self, name: &VarName, told: &mut MovePreview) -> VarName {
        if let Some(settled) = self.settled.get(name) {
            return settled.clone();
        }
        self.settled.insert(name.clone(), name.clone());
        let new = self.new_name_for(name, told);
        let new = new.unwrap_or_else(|| name.clone());
        self.settled.insert(name.clone(), new.clone());
        new
    }

    fn new_name_for(&mut self, name: &VarName, told: &mut MovePreview) -> Option<VarName> {
        let saved = self.from.find(name);
        let on_screen = self.from_on_screen.find(name);
        let is_unsaved = match (&saved, &on_screen) {
            (Some(saved), Some(on_screen)) => saved.value != on_screen.value,
            (None, None) => false,
            (Some(_), None) | (None, Some(_)) => true,
        };
        if is_unsaved {
            told.with_an_unsaved_value.push(name.clone());
        }
        let found = saved?;
        let nested = found.names().into_iter();
        let renames: Renames = nested
            .map(|nested| (nested.clone(), self.settle(&nested, told)))
            .filter(|(old, new)| old != new)
            .collect();
        let found = found.renamed(&renames);
        if renames.is_empty() && self.is_in_the_same_document(name, &found) {
            return None;
        }
        if self.is_there(name, &found) {
            self.hold(name, &found, name);
            return None;
        }
        if self.is_free(name, &found) {
            self.add(name, name.clone(), found, told);
            return None;
        }
        if self.fixed.contains(name) {
            told.with_another_value_there.push(name.clone());
            return None;
        }
        let environment = self.active_environment.as_ref();
        if environment.is_some_and(|environment| environment.has(name)) {
            told.decided_by_the_environment.push(name.clone());
            return None;
        }
        let new = name.numbered().find(|new| {
            self.is_there(new, &found) && !self.names_of_environments.contains(new)
                || !self.taken.contains(new)
        })?;
        if self.names_of_environments.contains(name) {
            told.decided_by_another_environment.push(name.clone());
        }
        if self.is_there(&new, &found) {
            self.hold(name, &found, &new);
            told.carried.push(CarriedVariable {
                from: name.clone(),
                to: new.clone(),
                is_new_there: false,
                is_secret: found.is_secret(),
                is_on_this_computer: true,
            });
        } else {
            self.add(name, new.clone(), found, told);
        }
        Some(new)
    }

    fn is_in_the_same_document(&self, name: &VarName, found: &Found) -> bool {
        [&self.to, &self.to_on_screen].iter().all(|there| {
            let there = there.find(name);
            there.is_some_and(|there| there.home == found.home)
        })
    }

    fn is_there(&self, name: &VarName, found: &Found) -> bool {
        [&self.to, &self.to_on_screen].iter().all(|there| {
            let there = there.find(name);
            there.is_some_and(|there| there.says_the_same_as(found))
        })
    }

    fn is_free(&self, name: &VarName, found: &Found) -> bool {
        if self.to.has(name) || self.to_on_screen.has(name) {
            return false;
        }
        let levels = self.to.groups.iter().chain(&self.to_on_screen.groups);
        let mut at_home = levels.filter(|level| level.path == self.home);
        if at_home.any(|level| level.variables.iter().any(|one| one.name == *name)) {
            return false;
        }
        let Some(home) = self.home_in_the_file else {
            return true;
        };
        let secret = home.loaded.secrets.get(&SecretSlot::variable(name));
        let local = home.loaded.locals.get(name);
        secret.is_none_or(|secret| Some(secret) == found.secret.as_ref())
            && local.is_none_or(|local| Some(local) == found.local.as_ref())
    }

    fn hold(&mut self, name: &VarName, found: &Found, new: &VarName) {
        if let Some(there) = self.to.find(new) {
            let old = (found.home.clone(), name.clone());
            self.holders.insert(old, (there.home, new.clone()));
        }
    }

    fn add(&mut self, name: &VarName, new: VarName, found: Found, told: &mut MovePreview) {
        told.carried.push(CarriedVariable {
            from: name.clone(),
            to: new.clone(),
            is_new_there: true,
            is_secret: found.is_secret(),
            is_on_this_computer: found.value != ResolvedValue::SecretNotOnThisComputer,
        });
        let old = (found.home, name.clone());
        self.holders.insert(old, (self.home.clone(), new.clone()));
        self.taken.insert(new.clone());
        self.additions.push(Addition {
            variable: found.variable.map(|variable| Variable {
                name: new.clone(),
                ..variable
            }),
            name: new,
            secret: found.secret,
            local: found.local,
            secret_from_a_script: found.secret_from_a_script,
        });
    }
}

pub(super) fn names_in_values(sheet: Sheet<'_>) -> BTreeSet<VarName> {
    let secrets: SecretMap = sheet.field_secrets_in_use();
    let secrets = secrets.values().map(SecretValue::expose);
    let locals = sheet.locals_in_use();
    let texts = secrets.chain(locals.values().map(ScriptValue::text));
    texts.flat_map(placeholders).map(|one| one.name).collect()
}

impl State {
    pub(super) fn sheet_of(&self, path: &DocPath, reading: Reading) -> Option<Sheet<'_>> {
        match reading {
            Reading::TheFiles => self.ready(path).map(|ready| ready.sheet()),
            Reading::TheScreen => self.sheet(path),
        }
    }

    fn level_of(&self, path: &DocPath, reading: Reading) -> Result<Option<Level>, TreeError> {
        if let Some(Entry::Broken(error)) = self.documents.get(path) {
            return Err(error.clone().into());
        }
        let sheet = self.sheet_of(path, reading);
        Ok(sheet.map(|sheet| Level::of(path, sheet)))
    }

    fn surroundings(&self, group: &DocPath, reading: Reading) -> Result<Surroundings, TreeError> {
        let around = std::iter::once(group.clone()).chain(group.groups_around());
        let mut groups = Vec::new();
        for group in around {
            groups.extend(self.level_of(&group, reading)?);
        }
        Ok(Surroundings {
            groups,
            globals: self.level_of(&DocPath::globals(), reading)?,
        })
    }

    pub(super) fn carrying(
        &self,
        from: &DocPath,
        to: &DocPath,
        used: &BTreeSet<VarName>,
    ) -> Result<Carrying<'_>, TreeError> {
        let home = std::iter::once(to.clone())
            .chain(to.groups_around())
            .last()
            .unwrap_or_else(|| to.clone());
        let active = self.active_environment();
        let active = active.and_then(|path| Some(Level::of(path, self.sheet(path)?)));
        let environments = self.environments();
        let names_of_environments = environments.iter().flat_map(|(_, level)| {
            let declared = level.variables.iter().map(|variable| &variable.name);
            let from_scripts = names_set_secretly_by_scripts(&level.secrets);
            let known = declared.chain(level.locals.keys()).cloned();
            known.chain(from_scripts)
        });
        let mut taken = self.variable_names_in_use();
        taken.extend(used.iter().cloned());
        Ok(Carrying {
            from: self.surroundings(from, Reading::TheFiles)?,
            from_on_screen: self.surroundings(from, Reading::TheScreen)?,
            to: self.surroundings(to, Reading::TheFiles)?,
            to_on_screen: self.surroundings(to, Reading::TheScreen)?,
            home_in_the_file: self.ready(&home).map(AsRef::as_ref),
            home,
            active_environment: active.map(|level| Surroundings {
                groups: Vec::new(),
                globals: Some(level),
            }),
            names_of_environments: names_of_environments.collect(),
            taken,
            fixed: self.names_used_through_environments(used),
            settled: BTreeMap::new(),
            additions: Vec::new(),
            holders: BTreeMap::new(),
        })
    }

    pub(super) fn environments(&self) -> Vec<(DocPath, Level)> {
        let known = self.documents.keys().chain(self.drafts.keys());
        let known: BTreeSet<&DocPath> = known
            .filter(|path| path.kind() == DocKind::Environment)
            .collect();
        known
            .into_iter()
            .filter_map(|path| Some((path.clone(), Level::of(path, self.sheet(path)?))))
            .collect()
    }

    pub(super) fn names_used_through_environments(
        &self,
        used: &BTreeSet<VarName>,
    ) -> BTreeSet<VarName> {
        let environments = self.environments().into_iter();
        let environments: Vec<Surroundings> = environments
            .map(|(_, level)| Surroundings {
                groups: Vec::new(),
                globals: Some(level),
            })
            .collect();
        let mut through = BTreeSet::new();
        let mut waiting: Vec<VarName> = used.iter().cloned().collect();
        while let Some(name) = waiting.pop() {
            let found = environments.iter().filter_map(|one| one.find(&name));
            let nested: BTreeSet<VarName> = found.flat_map(|found| found.names()).collect();
            for name in nested {
                if through.insert(name.clone()) {
                    waiting.push(name);
                }
            }
        }
        through
    }

    pub(super) fn names_used_in(
        &self,
        path: &DocPath,
        reading: Reading,
    ) -> (BTreeSet<VarName>, bool) {
        let Some(sheet) = self.sheet_of(path, reading) else {
            return (BTreeSet::new(), false);
        };
        let used = names_used(sheet.document);
        let mut names = used.names;
        names.extend(names_in_values(sheet));
        (names, used.has_computed_names)
    }
}
