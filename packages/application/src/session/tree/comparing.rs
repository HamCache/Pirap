use std::collections::{BTreeMap, BTreeSet};

use pirap_domain::template::placeholders;
use pirap_domain::{ContentHash, DocKind, DocPath, ResolvedValue, VarName};

use super::super::State;
use super::carry::{Reading, tell};
use super::plan::Relocation;
use super::surroundings::{Indexed, Surroundings, bytes_in};
use super::{MovePreview, TreeError};
use crate::document_fields::Renames;
use crate::ports::{LoadedDocument, ManyChanges, NewContent, NewText};
use crate::sending::Level;
use crate::variables::Sheet;

const MOST_STEPS: usize = 2_000_000;
const BYTES_OF_ONE_STEP: usize = 256;

type Pair = (VarName, VarName);

pub(super) struct Effort(usize);

impl Default for Effort {
    fn default() -> Self {
        Self(MOST_STEPS)
    }
}

impl Effort {
    pub fn spend(&mut self, bytes: usize) -> Result<(), TreeError> {
        let left = self.0.checked_sub(bytes / BYTES_OF_ONE_STEP + 1);
        self.0 = left.ok_or(TreeError::TooManyVariables)?;
        Ok(())
    }
}

enum Outcome {
    Same(BTreeSet<Pair>),
    Differs,
    OnlyThere,
}

fn compare(old: Option<ResolvedValue>, new: Option<ResolvedValue>) -> Outcome {
    use ResolvedValue::{Plain, Secret};
    let is_same = |is_same: bool| {
        if is_same {
            Outcome::Same(BTreeSet::new())
        } else {
            Outcome::Differs
        }
    };
    match (old, new) {
        (None, None) => is_same(true),
        (None, Some(_)) => Outcome::OnlyThere,
        (Some(_), None) => Outcome::Differs,
        (Some(Plain(old)), Some(Plain(new))) => {
            names_in_the_same_text(&old, &new).map_or(Outcome::Differs, Outcome::Same)
        }
        (Some(Plain(plain)), Some(Secret(secret))) | (Some(Secret(secret)), Some(Plain(plain))) => {
            is_same(plain == secret.expose() && placeholders(&plain).is_empty())
        }
        (Some(old), Some(new)) => is_same(old == new),
    }
}

fn names_in_the_same_text(old: &str, new: &str) -> Option<BTreeSet<Pair>> {
    let (in_old, in_new) = (placeholders(old), placeholders(new));
    if in_old.len() != in_new.len() {
        return None;
    }
    let (mut after_old, mut after_new) = (0, 0);
    let mut pairs = BTreeSet::new();
    for (one, other) in in_old.into_iter().zip(in_new) {
        if old[after_old..one.range.start] != new[after_new..other.range.start] {
            return None;
        }
        (after_old, after_new) = (one.range.end, other.range.end);
        pairs.insert((one.name, other.name));
    }
    (old[after_old..] == new[after_new..]).then_some(pairs)
}

struct Comparison<'a> {
    old: &'a Surroundings,
    new: &'a Surroundings,
    environment: Option<&'a Indexed>,
}

impl Comparison<'_> {
    fn look(
        &self,
        pairs: impl IntoIterator<Item = Pair>,
        effort: &mut Effort,
        told: &mut MovePreview,
    ) -> Result<BTreeSet<Pair>, TreeError> {
        let mut waiting: Vec<Pair> = pairs.into_iter().collect();
        let mut seen: BTreeSet<Pair> = waiting.iter().cloned().collect();
        while let Some(pair) = waiting.pop() {
            let value = |around: &Surroundings, name| {
                let resolved = around.resolve(name, self.environment);
                resolved.map(|one| one.value)
            };
            let (old, new) = (value(self.old, &pair.0), value(self.new, &pair.1));
            effort.spend(old.iter().chain(&new).map(bytes_in).sum())?;
            match compare(old, new) {
                Outcome::Same(nested) => {
                    let new = nested.into_iter().filter(|pair| seen.insert(pair.clone()));
                    waiting.extend(new);
                }
                Outcome::Differs => tell_of_another_value(&pair.0, told),
                Outcome::OnlyThere => tell(&mut told.with_a_value_only_there, &pair.0),
            }
        }
        Ok(seen)
    }
}

fn tell_of_another_value(name: &VarName, told: &mut MovePreview) {
    let is_told = told.decided_by_the_environment.contains(name)
        || told.decided_by_another_environment.contains(name);
    if !is_told {
        tell(&mut told.with_another_value_there, name);
    }
}

fn level_after(state: &State, path: &DocPath, new: Option<&&NewContent>) -> Option<Level> {
    let ready = state.ready(path).map(|ready| &ready.loaded);
    let Some(new) = new else {
        return ready.map(|loaded| Level::of(path, Sheet::of_the_file(loaded)));
    };
    let document = match &new.text {
        NewText::Written(document) => document.get().clone(),
        NewText::CopyOf(source) => state.ready(source)?.loaded.document.clone(),
    };
    let mut secrets =
        ready.map_or_else(|| new.beside.secrets.clone(), |ready| ready.secrets.clone());
    secrets.extend(new.secrets.clone());
    let mut locals = ready.map_or_else(|| new.beside.locals.clone(), |ready| ready.locals.clone());
    locals.extend(new.locals.clone());
    let loaded = LoadedDocument {
        document,
        secrets,
        locals,
        hash: ContentHash::of(b""),
    };
    Some(Level::of(path, Sheet::of_the_file(&loaded)))
}

impl State {
    pub(super) fn tell_what_differs_after(
        &self,
        relocation: &Relocation,
        documents: &[DocPath],
        (changes, readings): (&ManyChanges, &[Reading]),
        effort: &mut Effort,
        told: &mut MovePreview,
    ) -> Result<(), TreeError> {
        let writes: BTreeMap<&DocPath, &NewContent> =
            changes.writes.iter().map(|new| (&new.path, new)).collect();
        let nothing = Renames::new();
        let mut used: BTreeMap<DocPath, BTreeSet<Pair>> = BTreeMap::new();
        let requests = documents.iter();
        for request in requests.filter(|path| path.kind() == DocKind::Request) {
            let Some(group) = request.enclosing_group() else {
                continue;
            };
            let renames = relocation.renames.get(request).unwrap_or(&nothing);
            let names = self.readings_that_differ(request, readings).iter();
            let names = names.flat_map(|reading| self.names_used_in(request, *reading).0);
            let pairs = names.map(|name| {
                let new = renames.get(&name).unwrap_or(&name).clone();
                (name, new)
            });
            used.entry(group).or_default().extend(pairs);
        }
        let environments = self.environments().into_iter();
        let environments = environments.map(|(_, level)| Surroundings::of_an_environment(level));
        let environments: Vec<Surroundings> = environments.collect();
        let known: Vec<BTreeSet<VarName>> =
            environments.iter().map(Surroundings::declared).collect();
        for (group, pairs) in used {
            let new_group = relocation.target_of(&group);
            let new_group = new_group.or_else(|| relocation.to.enclosing_group());
            let Some(new_group) = new_group else {
                continue;
            };
            let old = self.surroundings(&group, Reading::TheFiles)?;
            let new = std::iter::once(new_group.clone()).chain(new_group.groups_around());
            let new = new.filter_map(|path| level_after(self, &path, writes.get(&path)));
            let new = Surroundings::of(new.collect(), old.around_all.clone());
            let mut comparison = Comparison {
                old: &old,
                new: &new,
                environment: None,
            };
            let seen = comparison.look(pairs, effort, told)?;
            for (environment, known) in environments.iter().zip(&known) {
                let changed = |(old, new): &&Pair| known.contains(old) || known.contains(new);
                let changed: Vec<Pair> = seen.iter().filter(changed).cloned().collect();
                comparison.environment = environment.around_all.as_ref();
                comparison.look(changed, effort, told)?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps_and_long_values_use_up_the_effort() {
        let mut effort = Effort(3);
        assert_eq!(effort.spend(0), Ok(()));
        assert_eq!(effort.spend(BYTES_OF_ONE_STEP), Ok(()));
        assert_eq!(effort.spend(0), Err(TreeError::TooManyVariables));
    }
}
