use std::collections::{BTreeMap, BTreeSet};

use pirap_domain::template::placeholders;
use pirap_domain::{
    Carried, DocKind, DocPath, DynamicVariable, LevelValues, LookupScope, Reach, ResolvedValue,
    SecretSlot, SecretValue, Timestamp, VarName,
};
use pirap_domain::{Level as LevelName, Resolved};

use super::{Level, Load, Missing, OnScreen, SendProblem, WhyMissing};
use crate::ports::{Randomness, SendError, StopSwitch};

const MOST_FILLED_BYTES: usize = 32 * 1024 * 1024;
const BYTES_OF_ONE_STEP: usize = 64;
const MOST_LEVELS_OF_VALUES: usize = 32;

pub(crate) trait ValuesOfScripts {
    fn may_hide_a_secret(&self, collection: &DocPath, home: &DocPath) -> bool;

    fn reached_something_private(&self) -> bool;
}

#[derive(Clone, Copy)]
pub(crate) struct Around<'a> {
    pub scripts: &'a dyn ValuesOfScripts,
    pub stop: &'a StopSwitch,
    pub now: Timestamp,
    pub random: Option<&'a dyn Randomness>,
}

#[derive(Default)]
pub(super) struct Filled {
    pub carried: Load,
    pub secrets: Vec<SecretValue>,
    pub has_a_value_of_a_script: bool,
}

pub(super) struct Filling<'a> {
    on_screen: &'a OnScreen,
    scope: LookupScope<'a>,
    around: Around<'a>,
    filled_bytes: usize,
    trouble: Option<SendProblem>,
    pub missing: BTreeSet<Missing>,
    homes_that_may_hide_a_secret: BTreeMap<DocPath, bool>,
}

fn values(level: &Level) -> LevelValues<'_> {
    LevelValues {
        variables: &level.variables,
        locals: &level.locals,
        secrets: &level.secrets,
    }
}

impl Level {
    pub(crate) fn reach_of(&self, name: &VarName) -> Reach {
        self.locals
            .get(name)
            .map(|local| local.reach.clone())
            .unwrap_or_default()
    }

    pub(crate) fn has_a_secret(&self) -> bool {
        let values = values(self).all();
        let mut values = values.values();
        values.any(|value| matches!(value, ResolvedValue::Secret(_)))
    }
}

fn scope_of(on_screen: &OnScreen) -> LookupScope<'_> {
    let (collections, folders): (Vec<_>, Vec<_>) =
        (on_screen.groups.iter()).partition(|level| level.path.kind() == DocKind::Collection);
    LookupScope {
        environment: on_screen.environment.as_ref().map(values),
        folders_innermost_first: folders.into_iter().map(values).collect(),
        collection: collections.into_iter().next().map(values),
        global: on_screen.globals.as_ref().map(values),
        run: on_screen.run.clone(),
        ..LookupScope::default()
    }
}

pub(crate) fn names_with_a_value(on_screen: &OnScreen) -> BTreeSet<VarName> {
    let scope = scope_of(on_screen);
    let levels = (on_screen.environment.iter())
        .chain(&on_screen.groups)
        .chain(&on_screen.globals);
    let written = levels.flat_map(|level| values(level).all().into_keys());
    let has_a_value = |name: &VarName| {
        let found = scope.resolve(name).map(|found| found.value);
        !matches!(found, None | Some(ResolvedValue::SecretNotOnThisComputer))
    };
    let dynamic = DynamicVariable::NAMES.iter();
    let dynamic = dynamic.filter_map(|name| VarName::parse(name).ok());
    written.filter(has_a_value).chain(dynamic).collect()
}

impl<'a> Filling<'a> {
    pub fn new(on_screen: &'a OnScreen, around: Around<'a>) -> Self {
        let scope = scope_of(on_screen);
        Self {
            on_screen,
            scope,
            around,
            filled_bytes: 0,
            trouble: None,
            missing: BTreeSet::new(),
            homes_that_may_hide_a_secret: BTreeMap::new(),
        }
    }

    pub fn finish(self) -> Result<(), SendProblem> {
        match self.trouble {
            Some(problem) => Err(problem),
            None if self.missing.is_empty() => Ok(()),
            None => Err(SendProblem::Missing(self.missing.into_iter().collect())),
        }
    }

    fn may_go_on(&mut self, more_bytes: usize, levels: usize) -> bool {
        self.filled_bytes = self
            .filled_bytes
            .saturating_add(more_bytes)
            .saturating_add(BYTES_OF_ONE_STEP);
        if self.trouble.is_none() && self.around.stop.is_stopped() {
            self.trouble = Some(SendProblem::NotAnswered {
                branch: self.on_screen.head.branch.clone(),
                error: SendError::Stopped,
            });
        }
        let is_too_large = self.filled_bytes > MOST_FILLED_BYTES || levels > MOST_LEVELS_OF_VALUES;
        if self.trouble.is_none() && is_too_large {
            self.trouble = Some(SendProblem::ValuesGrowTooLarge);
        }
        self.trouble.is_none()
    }

    fn level(&self, level: LevelName) -> Option<&'a Level> {
        match level {
            LevelName::Environment => self.on_screen.environment.as_ref(),
            LevelName::Folder { depth } => self.on_screen.groups.get(depth),
            LevelName::Collection => self.on_screen.collection(),
            LevelName::Global => self.on_screen.globals.as_ref(),
            LevelName::Run | LevelName::Flow => None,
        }
    }

    fn home(&self, level: LevelName) -> Option<&'a DocPath> {
        self.level(level).map(|level| &level.path)
    }

    fn note_a_script_value(&mut self, name: &VarName, level: LevelName, into: &mut Filled) {
        let Some(level) = self.level(level) else {
            return;
        };
        let is_asked_about = match level.reach_of(name) {
            Reach::Private => true,
            Reach::From(origins) => {
                let carried = self.carried_by_a_script();
                into.carried.insert_answers_of(&origins, &carried);
                self.is_a_secret_in_sight()
            }
            Reach::NothingPrivate => false,
            Reach::Unknown => {
                self.is_a_secret_in_sight() || self.may_hide_a_secret(level.path.clone())
            }
        };
        if is_asked_about {
            into.carried.insert(self.carried_by_a_script());
        }
    }

    fn is_a_secret_in_sight(&self) -> bool {
        let on_screen = self.on_screen;
        let mut in_sight = (on_screen.environment.iter())
            .chain(&on_screen.groups)
            .chain(&on_screen.globals);
        in_sight.any(Level::has_a_secret)
    }

    fn may_hide_a_secret(&mut self, home: DocPath) -> bool {
        let collection = self.on_screen.holder_of_the_scripts();
        let scripts = self.around.scripts;
        let known = self.homes_that_may_hide_a_secret.entry(home);
        *known.or_insert_with_key(|home| scripts.may_hide_a_secret(collection, home))
    }

    fn carried_by_a_script(&self) -> Carried {
        Carried::Script {
            document: self.on_screen.holder_of_the_scripts().clone(),
        }
    }

    pub fn note_what_this_run_reached(&self, into: &mut Filled) {
        if into.has_a_value_of_a_script && self.around.scripts.reached_something_private() {
            into.carried.insert(self.carried_by_a_script());
        }
    }

    pub fn fill(&mut self, text: &str, into: &mut Filled) -> String {
        self.expand(text, &mut Vec::new(), into)
    }

    fn expand(&mut self, text: &str, inside: &mut Vec<VarName>, into: &mut Filled) -> String {
        let mut whole = String::with_capacity(text.len());
        let mut done = 0;
        for one in placeholders(text) {
            whole.push_str(&text[done..one.range.start]);
            whole.push_str(&self.value(&one.name, inside, into));
            done = one.range.end;
        }
        whole.push_str(&text[done..]);
        whole
    }

    fn value(&mut self, name: &VarName, inside: &mut Vec<VarName>, into: &mut Filled) -> String {
        if inside.contains(name) {
            return self.miss(name, WhyMissing::RefersToItself);
        }
        let Some(Resolved {
            value,
            level,
            source,
        }) = self.scope.resolve(name)
        else {
            let dynamic = DynamicVariable::named(name.as_str());
            return match dynamic {
                Some(variable) if self.may_go_on(0, inside.len()) => {
                    let random = self.around.random.map(Randomness::bytes);
                    variable.value(self.around.now, &random.unwrap_or_default())
                }
                Some(_) => String::new(),
                None => self.miss(name, WhyMissing::NoValue),
            };
        };
        let more_bytes = match &value {
            ResolvedValue::Plain(text) => text.len(),
            ResolvedValue::Secret(secret) => secret.expose().len(),
            ResolvedValue::SecretNotOnThisComputer => 0,
        };
        if !self.may_go_on(more_bytes, inside.len()) {
            return String::new();
        }
        into.has_a_value_of_a_script |= level == LevelName::Run || source.is_a_script();
        match value {
            ResolvedValue::Plain(text) => {
                if source.is_a_script() {
                    self.note_a_script_value(name, level, into);
                }
                inside.push(name.clone());
                let text = self.expand(&text, inside, into);
                inside.pop();
                text
            }
            ResolvedValue::Secret(secret) => {
                let slot = SecretSlot::variable(name);
                let document = self.home(level).cloned();
                into.carried
                    .extend(document.map(|document| Carried::Secret { document, slot }));
                into.secrets.push(secret.clone());
                secret.expose().to_owned()
            }
            ResolvedValue::SecretNotOnThisComputer => {
                self.miss(name, WhyMissing::NotOnThisComputer)
            }
        }
    }

    fn miss(&mut self, name: &VarName, why: WhyMissing) -> String {
        let name = name.clone();
        self.missing.insert(Missing::Variable { name, why });
        String::new()
    }

    pub fn secret_field(
        &mut self,
        holder: &Level,
        slot: &SecretSlot,
        written: Option<&str>,
        into: &mut Filled,
    ) -> String {
        let kept = holder.fields.get(slot).map(SecretValue::expose);
        let text = written.filter(|text| !text.is_empty()).or(kept);
        let text = text.unwrap_or_default().to_owned();
        let whole = self.fill(&text, into);
        if !whole.is_empty() {
            into.secrets.push(SecretValue::new(whole.clone()));
        }
        if !text.is_empty() && !pirap_domain::template::is_only_a_placeholder(&text) {
            into.carried.insert(Carried::Secret {
                document: holder.path.clone(),
                slot: slot.clone(),
            });
        }
        whole
    }
}
