use std::collections::BTreeSet;

use pirap_domain::template::placeholders;
use pirap_domain::{
    Carried, DocKind, DocPath, LevelValues, LookupScope, ResolvedValue, SecretSlot, SecretValue,
    VarName,
};
use pirap_domain::{Level as LevelName, Resolved};

use super::{Level, Missing, OnScreen, WhyMissing};

#[derive(Default)]
pub(super) struct Filled {
    pub carried: BTreeSet<Carried>,
    pub secrets: Vec<SecretValue>,
}

pub(super) struct Filling<'a> {
    on_screen: &'a OnScreen,
    scope: LookupScope<'a>,
    pub missing: BTreeSet<Missing>,
}

fn values(level: &Level) -> LevelValues<'_> {
    LevelValues {
        variables: &level.variables,
        locals: &level.locals,
        secrets: &level.secrets,
    }
}

impl<'a> Filling<'a> {
    pub fn new(on_screen: &'a OnScreen) -> Self {
        let (collections, folders): (Vec<_>, Vec<_>) =
            (on_screen.groups.iter()).partition(|level| level.path.kind() == DocKind::Collection);
        let scope = LookupScope {
            environment: on_screen.environment.as_ref().map(values),
            folders_innermost_first: folders.into_iter().map(values).collect(),
            collection: collections.into_iter().next().map(values),
            global: on_screen.globals.as_ref().map(values),
            ..LookupScope::default()
        };
        Self {
            on_screen,
            scope,
            missing: BTreeSet::new(),
        }
    }

    fn home(&self, level: LevelName) -> Option<&DocPath> {
        let level = match level {
            LevelName::Environment => self.on_screen.environment.as_ref(),
            LevelName::Folder { depth } => self.on_screen.groups.get(depth),
            LevelName::Collection => self.on_screen.groups.last(),
            LevelName::Global => self.on_screen.globals.as_ref(),
            LevelName::Run | LevelName::Flow => None,
        };
        level.map(|level| &level.path)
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
        let mut misses = |why| {
            let name = name.clone();
            self.missing.insert(Missing::Variable { name, why });
            String::new()
        };
        if inside.contains(name) {
            return misses(WhyMissing::RefersToItself);
        }
        let Some(Resolved { value, level, .. }) = self.scope.resolve(name) else {
            return misses(WhyMissing::NoValue);
        };
        match value {
            ResolvedValue::Plain(text) => {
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
            ResolvedValue::SecretNotOnThisComputer => misses(WhyMissing::NotOnThisComputer),
        }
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
