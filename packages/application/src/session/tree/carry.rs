use std::collections::{BTreeMap, BTreeSet};

use pirap_domain::template::placeholders;
use pirap_domain::{
    DocKind, DocPath, LocalValue, ResolvedValue, ScriptValue, SecretMap, SecretSlot, SecretValue,
    VarName, Variable,
};

use super::super::{Entry, ReadyDocument, State};
use super::comparing::Effort;
use super::surroundings::{Found, Indexed, NestedNames, Surroundings};
use super::{CarriedVariable, MovePreview, TreeError};
use crate::document_fields::{Renames, names_used};
use crate::sending::Level;
use crate::variables::{Sheet, names_set_secretly_by_scripts};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Reading {
    TheFiles,
    TheScreen,
}

pub(super) struct Addition {
    pub name: VarName,
    pub variable: Option<Variable>,
    pub secret: Option<SecretValue>,
    pub local: Option<LocalValue>,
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
    declared_inside: BTreeSet<VarName>,
    nested: NestedNames,
    decided_inside: Vec<BTreeSet<VarName>>,
    settled: BTreeMap<(Inside, VarName), VarName>,
    given: BTreeMap<VarName, Vec<(Found, VarName)>>,
    added: BTreeSet<VarName>,
    pub additions: Vec<Addition>,
    pub holders: BTreeMap<Holder, Holder>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct Inside(usize);

enum Visit {
    Arrive(VarName),
    Leave(VarName),
}

pub(super) fn tell(list: &mut Vec<VarName>, name: &VarName) {
    if !list.contains(name) {
        list.push(name.clone());
    }
}

impl Carrying<'_> {
    pub fn inside(&mut self, decides: impl Fn(&VarName) -> bool) -> Inside {
        let nested: BTreeSet<&VarName> = self.nested.values().flatten().collect();
        let decided = nested.into_iter().filter(|name| decides(name));
        let decided: BTreeSet<VarName> = decided.cloned().collect();
        let known = self.decided_inside.iter().position(|one| *one == decided);
        Inside(known.unwrap_or_else(|| {
            self.decided_inside.push(decided);
            self.decided_inside.len() - 1
        }))
    }

    pub fn settle(
        &mut self,
        inside: Inside,
        name: &VarName,
        effort: &mut Effort,
        told: &mut MovePreview,
    ) -> Result<VarName, TreeError> {
        let mut ahead = vec![Visit::Arrive(name.clone())];
        while let Some(visit) = ahead.pop() {
            match visit {
                Visit::Arrive(name) => {
                    let key = (inside, name.clone());
                    if self.settled.contains_key(&key) {
                        continue;
                    }
                    self.settled.insert(key, name.clone());
                    let nested = self.nested_outside(inside, &name);
                    ahead.push(Visit::Leave(name));
                    ahead.extend(nested.into_iter().rev().map(Visit::Arrive));
                }
                Visit::Leave(name) => {
                    if let Some(new) = self.new_name_for(inside, &name, effort, told)? {
                        self.settled.insert((inside, name), new);
                    }
                }
            }
        }
        Ok(self.settled_name(inside, name))
    }

    fn settled_name(&self, inside: Inside, name: &VarName) -> VarName {
        let settled = self.settled.get(&(inside, name.clone()));
        settled.unwrap_or(name).clone()
    }

    fn nested_outside(&self, inside: Inside, name: &VarName) -> Vec<VarName> {
        let decided = &self.decided_inside[inside.0];
        let nested = self.nested.get(name).into_iter().flatten();
        let outside = nested.filter(|nested| !decided.contains(*nested));
        outside.cloned().collect()
    }

    fn new_name_for(
        &mut self,
        inside: Inside,
        name: &VarName,
        effort: &mut Effort,
        told: &mut MovePreview,
    ) -> Result<Option<VarName>, TreeError> {
        let saved = self.from.find(name);
        effort.spend(saved.as_ref().map_or(0, Found::bytes))?;
        let on_screen = self.from_on_screen.find(name);
        let is_unsaved = match (&saved, &on_screen) {
            (Some(saved), Some(on_screen)) => saved.value != on_screen.value,
            (None, None) => false,
            (Some(_), None) | (None, Some(_)) => true,
        };
        if is_unsaved {
            tell(&mut told.with_an_unsaved_value, name);
        }
        let Some(found) = saved else {
            return Ok(None);
        };
        let nested = self.nested_outside(inside, name).into_iter();
        let renames: Renames = nested
            .map(|nested| (nested.clone(), self.settled_name(inside, &nested)))
            .filter(|(old, new)| old != new)
            .collect();
        let found = found.renamed(&renames);
        if renames.is_empty() && self.is_in_the_same_document(name, &found) {
            return Ok(None);
        }
        if self.is_there(name, &found) {
            self.hold(name, &found, name);
            return Ok(None);
        }
        let mut given = self.given.get(name).into_iter().flatten();
        if let Some((_, new)) = given.find(|(one, _)| *one == found) {
            return Ok(Some(new.clone()));
        }
        if self.is_free(name, &found) {
            self.add(name, name.clone(), found, told);
            return Ok(None);
        }
        if self.fixed.contains(name) {
            tell(&mut told.with_another_value_there, name);
            return Ok(None);
        }
        let environment = self.active_environment.as_ref();
        if environment.is_some_and(|environment| environment.has(name)) {
            tell(&mut told.decided_by_the_environment, name);
            return Ok(None);
        }
        let mut numbered = name.numbered();
        let new = loop {
            let Some(new) = numbered.next() else {
                return Ok(None);
            };
            if !self.taken.contains(&new) {
                break new;
            }
            effort.spend(found.bytes())?;
            let is_shadowed =
                self.names_of_environments.contains(&new) || self.declared_inside.contains(&new);
            if !is_shadowed && self.is_there(&new, &found) {
                break new;
            }
        };
        if self.names_of_environments.contains(name) {
            tell(&mut told.decided_by_another_environment, name);
        }
        if self.is_there(&new, &found) {
            self.hold(name, &found, &new);
            let carried = CarriedVariable {
                from: name.clone(),
                to: new.clone(),
                is_new_there: false,
                is_secret: found.is_secret(),
                is_on_this_computer: true,
            };
            if !told.carried.contains(&carried) {
                told.carried.push(carried);
            }
        } else {
            self.add(name, new.clone(), found, told);
        }
        Ok(Some(new))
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
        if self.added.contains(name) || self.to.has(name) || self.to_on_screen.has(name) {
            return false;
        }
        let mut there = [&self.to, &self.to_on_screen].into_iter();
        if there.any(|there| there.declares_in(&self.home, name)) {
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
        let given = self.given.entry(name.clone()).or_default();
        given.push((found.clone(), new.clone()));
        let old = (found.home, name.clone());
        self.holders.insert(old, (self.home.clone(), new.clone()));
        self.taken.insert(new.clone());
        self.added.insert(new.clone());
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

pub(super) fn names_reached(used: &BTreeSet<VarName>, nested: &NestedNames) -> BTreeSet<VarName> {
    let mut reached = BTreeSet::new();
    let mut waiting: Vec<&VarName> = used.iter().collect();
    while let Some(name) = waiting.pop() {
        let names = nested.get(name).into_iter().flatten();
        waiting.extend(names.filter(|name| reached.insert((*name).clone())));
    }
    reached
}

pub(super) fn names_in_values(sheet: Sheet<'_>) -> BTreeSet<VarName> {
    let secrets: SecretMap = sheet.field_secrets_in_use();
    let secrets = secrets.values().map(SecretValue::expose);
    let locals = sheet.locals_in_use();
    let texts = secrets.chain(locals.values().map(LocalValue::text));
    texts.flat_map(placeholders).map(|one| one.name).collect()
}

impl State {
    pub(super) fn sheet_of(&self, path: &DocPath, reading: Reading) -> Option<Sheet<'_>> {
        match reading {
            Reading::TheFiles => self.ready(path).map(|ready| ready.sheet()),
            Reading::TheScreen => self.sheet(path),
        }
    }

    pub(super) fn readings_that_differ<'a>(
        &self,
        path: &DocPath,
        readings: &'a [Reading],
    ) -> &'a [Reading] {
        if self.drafts.contains_key(path) {
            readings
        } else {
            &readings[..readings.len().min(1)]
        }
    }

    pub(super) fn level_of(
        &self,
        path: &DocPath,
        reading: Reading,
    ) -> Result<Option<Level>, TreeError> {
        if let Some(Entry::Broken(error)) = self.documents.get(path) {
            return Err(error.clone().into());
        }
        let sheet = self.sheet_of(path, reading);
        Ok(sheet.map(|sheet| Level::of(path, sheet)))
    }

    pub(super) fn surroundings(
        &self,
        group: &DocPath,
        reading: Reading,
    ) -> Result<Surroundings, TreeError> {
        let around = std::iter::once(group.clone()).chain(group.groups_around());
        let mut groups = Vec::new();
        for group in around {
            groups.extend(self.level_of(&group, reading)?);
        }
        let globals = self.level_of(&DocPath::globals(), reading)?;
        Ok(Surroundings::of(groups, globals.map(Indexed::from)))
    }

    pub(super) fn carrying(
        &self,
        (from, to): (&DocPath, &DocPath),
        used: &BTreeSet<VarName>,
        through_environments: &NestedNames,
        declared_inside: BTreeSet<VarName>,
        effort: &mut Effort,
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
        let from_the_files = self.surroundings(from, Reading::TheFiles)?;
        Ok(Carrying {
            nested: from_the_files.names_behind(used, effort)?,
            from: from_the_files,
            from_on_screen: self.surroundings(from, Reading::TheScreen)?,
            to: self.surroundings(to, Reading::TheFiles)?,
            to_on_screen: self.surroundings(to, Reading::TheScreen)?,
            home_in_the_file: self.ready(&home).map(AsRef::as_ref),
            home,
            active_environment: active.map(Surroundings::of_an_environment),
            names_of_environments: names_of_environments.collect(),
            taken,
            fixed: names_reached(used, through_environments),
            declared_inside,
            decided_inside: Vec::new(),
            settled: BTreeMap::new(),
            given: BTreeMap::new(),
            added: BTreeSet::new(),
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

    pub(super) fn names_nested_in_environments(
        &self,
        effort: &mut Effort,
    ) -> Result<NestedNames, TreeError> {
        let mut nested = NestedNames::new();
        for (_, level) in self.environments() {
            let environment = Surroundings::of_an_environment(level);
            for name in environment.declared() {
                let found = environment.find(&name);
                effort.spend(found.as_ref().map_or(0, Found::bytes))?;
                let names = found.map(|found| found.names()).unwrap_or_default();
                nested.entry(name).or_default().extend(names);
            }
        }
        Ok(nested)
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
