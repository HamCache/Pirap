use std::collections::BTreeMap;

use crate::name::VarName;
use crate::secret::{LocalMap, SecretMap, SecretSlot, SecretValue, secret_set_by_a_script};
use crate::variable::{Variable, VariableValue};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Level {
    Run,
    Environment,
    Flow,
    Folder { depth: usize },
    Collection,
    Global,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ValueSource {
    ThisRun,
    LocalFile,
    SecretFromScript,
    SecretFile,
    Document,
}

impl ValueSource {
    pub fn is_a_script(self) -> bool {
        match self {
            Self::LocalFile | Self::SecretFromScript => true,
            Self::ThisRun | Self::SecretFile | Self::Document => false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RunValue {
    Plain(String),
    Secret(SecretValue),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ResolvedValue {
    Plain(String),
    Secret(SecretValue),
    SecretNotOnThisComputer,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Resolved {
    pub value: ResolvedValue,
    pub level: Level,
    pub source: ValueSource,
}

#[derive(Debug, Clone, Copy)]
pub struct LevelValues<'a> {
    pub variables: &'a [Variable],
    pub locals: &'a LocalMap,
    pub secrets: &'a SecretMap,
}

#[derive(Debug, Clone, Default)]
pub struct LookupScope<'a> {
    pub run: BTreeMap<VarName, RunValue>,
    pub environment: Option<LevelValues<'a>>,
    pub flow: Option<LevelValues<'a>>,
    pub folders_innermost_first: Vec<LevelValues<'a>>,
    pub collection: Option<LevelValues<'a>>,
    pub global: Option<LevelValues<'a>>,
}

impl LookupScope<'_> {
    pub fn resolve(&self, name: &VarName) -> Option<Resolved> {
        let from_run = self.run.get(name).map(|value| Resolved {
            value: match value {
                RunValue::Plain(text) => ResolvedValue::Plain(text.clone()),
                RunValue::Secret(secret) => ResolvedValue::Secret(secret.clone()),
            },
            level: Level::Run,
            source: ValueSource::ThisRun,
        });
        from_run.or_else(|| {
            self.levels().find_map(|(level, values)| {
                let (value, source) = values.resolve(name)?;
                Some(Resolved {
                    value,
                    level,
                    source,
                })
            })
        })
    }

    fn levels(&self) -> impl Iterator<Item = (Level, &LevelValues<'_>)> {
        let folders = self
            .folders_innermost_first
            .iter()
            .enumerate()
            .map(|(depth, values)| (Level::Folder { depth }, values));
        let at = |level: Level| move |values| (level, values);
        (self.environment.iter().map(at(Level::Environment)))
            .chain(self.flow.iter().map(at(Level::Flow)))
            .chain(folders)
            .chain(self.collection.iter().map(at(Level::Collection)))
            .chain(self.global.iter().map(at(Level::Global)))
    }
}

impl LevelValues<'_> {
    pub fn all(&self) -> BTreeMap<VarName, ResolvedValue> {
        let from_scripts = self.secrets.keys();
        let from_scripts = from_scripts.filter_map(SecretSlot::as_set_by_a_script);
        let declared = self.variables.iter().map(|variable| variable.name.clone());
        let names = declared
            .chain(self.locals.keys().cloned())
            .chain(from_scripts);
        names
            .filter_map(|name| {
                let (value, _) = self.resolve(&name)?;
                Some((name, value))
            })
            .collect()
    }

    fn resolve(&self, name: &VarName) -> Option<(ResolvedValue, ValueSource)> {
        let mut declared = self.variables.iter().filter(|v| v.name == *name);
        let enabled = declared.clone().rfind(|variable| variable.enabled);
        let is_labelled = enabled
            .or(declared.next_back())
            .is_some_and(Variable::is_secret);
        if let Some((_, secret)) = secret_set_by_a_script(self.secrets, name) {
            let value = ResolvedValue::Secret(secret.clone());
            return Some((value, ValueSource::SecretFromScript));
        }
        if let Some(local) = self.locals.get(name) {
            let value = if is_labelled {
                ResolvedValue::Secret(SecretValue::new(local.text()))
            } else {
                ResolvedValue::Plain(local.text().to_owned())
            };
            return Some((value, ValueSource::LocalFile));
        }
        enabled.map(|variable| match &variable.value {
            VariableValue::Plain(text) => {
                (ResolvedValue::Plain(text.clone()), ValueSource::Document)
            }
            VariableValue::Secret => {
                let secret = self.secrets.get(&SecretSlot::variable(name));
                let value = secret.map_or(ResolvedValue::SecretNotOnThisComputer, |secret| {
                    ResolvedValue::Secret(secret.clone())
                });
                (value, ValueSource::SecretFile)
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct Values {
        variables: Vec<Variable>,
        locals: LocalMap,
        secrets: SecretMap,
    }

    impl Values {
        fn plain(value: &str) -> Self {
            Self {
                variables: vec![Variable::plain(token(), value)],
                ..Self::default()
            }
        }

        fn view(&self) -> LevelValues<'_> {
            LevelValues {
                variables: &self.variables,
                locals: &self.locals,
                secrets: &self.secrets,
            }
        }
    }

    fn token() -> VarName {
        VarName::parse("token").unwrap()
    }

    fn plain(value: &str, level: Level, source: ValueSource) -> Option<Resolved> {
        Some(Resolved {
            value: ResolvedValue::Plain(value.to_owned()),
            level,
            source,
        })
    }

    #[test]
    fn the_nearest_level_wins_in_the_order_of_the_plan() {
        let levels: Vec<Values> = ["env", "flow", "inner", "outer", "collection", "global"]
            .into_iter()
            .map(Values::plain)
            .collect();
        let mut scope = LookupScope {
            run: BTreeMap::from([(token(), RunValue::Plain("run".to_owned()))]),
            environment: Some(levels[0].view()),
            flow: Some(levels[1].view()),
            folders_innermost_first: vec![levels[2].view(), levels[3].view()],
            collection: Some(levels[4].view()),
            global: Some(levels[5].view()),
        };
        let document = ValueSource::Document;
        assert_eq!(
            scope.resolve(&token()),
            plain("run", Level::Run, ValueSource::ThisRun)
        );
        scope.run.clear();
        assert_eq!(
            scope.resolve(&token()),
            plain("env", Level::Environment, document)
        );
        scope.environment = None;
        assert_eq!(
            scope.resolve(&token()),
            plain("flow", Level::Flow, document)
        );
        scope.flow = None;
        assert_eq!(
            scope.resolve(&token()),
            plain("inner", Level::Folder { depth: 0 }, document)
        );
        scope.folders_innermost_first.remove(0);
        assert_eq!(
            scope.resolve(&token()),
            plain("outer", Level::Folder { depth: 0 }, document)
        );
        scope.folders_innermost_first.clear();
        assert_eq!(
            scope.resolve(&token()),
            plain("collection", Level::Collection, document)
        );
        scope.collection = None;
        assert_eq!(
            scope.resolve(&token()),
            plain("global", Level::Global, document)
        );
        scope.global = None;
        assert_eq!(scope.resolve(&token()), None);
    }

    fn resolve_in(values: &Values) -> Option<Resolved> {
        LookupScope {
            environment: Some(values.view()),
            ..LookupScope::default()
        }
        .resolve(&token())
    }

    #[test]
    fn a_local_value_comes_before_the_document_and_only_at_its_level() {
        let mut environment = Values::plain("yaml");
        environment.locals.insert(token(), "local".into());
        assert_eq!(
            resolve_in(&environment),
            plain("local", Level::Environment, ValueSource::LocalFile)
        );

        let near = Values::plain("near");
        let scope = LookupScope {
            environment: Some(near.view()),
            global: Some(environment.view()),
            ..LookupScope::default()
        };
        assert_eq!(
            scope.resolve(&token()),
            plain("near", Level::Environment, ValueSource::Document)
        );
    }

    #[test]
    fn a_secret_comes_from_its_own_file() {
        let mut values = Values {
            variables: vec![Variable::secret(token())],
            ..Values::default()
        };
        let resolved = resolve_in(&values).unwrap();
        assert_eq!(resolved.value, ResolvedValue::SecretNotOnThisComputer);

        let secret = SecretValue::new("s");
        values
            .secrets
            .insert(SecretSlot::variable(&token()), secret.clone());
        let resolved = resolve_in(&values).unwrap();
        assert_eq!(resolved.value, ResolvedValue::Secret(secret.clone()));
        assert_eq!(resolved.source, ValueSource::SecretFile);

        values.variables = vec![Variable::plain(token(), "open")];
        let unlabelled_here = resolve_in(&values).unwrap();
        assert_eq!(
            unlabelled_here.value,
            ResolvedValue::Plain("open".to_owned())
        );
        values.variables.clear();
        assert_eq!(resolve_in(&values), None, "it belongs to another branch");
    }

    #[test]
    fn a_local_value_of_a_labelled_variable_stays_secret() {
        let mut values = Values {
            variables: vec![Variable::secret(token())],
            ..Values::default()
        };
        values.locals.insert(token(), "local".into());
        let expected = Resolved {
            value: ResolvedValue::Secret(SecretValue::new("local")),
            level: Level::Environment,
            source: ValueSource::LocalFile,
        };
        assert_eq!(resolve_in(&values), Some(expected.clone()));
        values
            .secrets
            .insert(SecretSlot::variable(&token()), SecretValue::new("s"));
        assert_eq!(resolve_in(&values), Some(expected));
    }

    #[test]
    fn a_secret_that_a_script_set_comes_before_the_document_and_stays_secret() {
        let mut values = Values::plain("yaml");
        values.locals.insert(token(), "local".into());
        let slot = SecretSlot::set_by_a_script(&token());
        values.secrets.insert(slot, SecretValue::new("s"));
        let secret = ResolvedValue::Secret(SecretValue::new("s"));
        let expected = Resolved {
            value: secret.clone(),
            level: Level::Environment,
            source: ValueSource::SecretFromScript,
        };
        assert_eq!(resolve_in(&values), Some(expected.clone()));
        values.variables.clear();
        assert_eq!(resolve_in(&values), Some(expected), "no document names it");

        let order_id = VarName::parse("order_id").unwrap();
        values.locals.insert(order_id.clone(), "7".into());
        let host = VarName::parse("host").unwrap();
        values
            .variables
            .push(Variable::plain(host.clone(), "a.test"));
        values.variables.push(Variable {
            enabled: false,
            ..Variable::plain(VarName::parse("off").unwrap(), "1")
        });
        let plain = |text: &str| ResolvedValue::Plain(text.to_owned());
        let all = [
            (host, plain("a.test")),
            (order_id, plain("7")),
            (token(), secret),
        ];
        assert_eq!(values.view().all(), all.into());
    }

    #[test]
    fn a_variable_that_is_switched_off_lets_the_next_level_answer() {
        let mut environment = Values::plain("off");
        environment.variables[0].enabled = false;
        let global = Values::plain("global");
        let scope = LookupScope {
            environment: Some(environment.view()),
            global: Some(global.view()),
            ..LookupScope::default()
        };
        assert_eq!(
            scope.resolve(&token()),
            plain("global", Level::Global, ValueSource::Document)
        );
    }

    #[test]
    fn a_value_a_script_set_is_used_when_the_variable_is_switched_off() {
        for (variable, expected) in [
            (
                Variable::plain(token(), "off"),
                ResolvedValue::Plain("local".to_owned()),
            ),
            (
                Variable::secret(token()),
                ResolvedValue::Secret(SecretValue::new("local")),
            ),
        ] {
            let mut environment = Values::default();
            environment.variables.push(Variable {
                enabled: false,
                ..variable
            });
            environment.locals.insert(token(), "local".into());
            let scope = LookupScope {
                environment: Some(environment.view()),
                ..LookupScope::default()
            };
            let resolved = scope.resolve(&token()).unwrap();
            assert_eq!(resolved.value, expected);
            assert_eq!(resolved.source, ValueSource::LocalFile);
        }
    }

    #[test]
    fn the_last_enabled_line_of_a_repeated_name_wins() {
        let mut values = Values::plain("first");
        values.variables.push(Variable::plain(token(), "second"));
        values.variables.push(Variable {
            enabled: false,
            ..Variable::plain(token(), "third")
        });
        assert_eq!(
            resolve_in(&values),
            plain("second", Level::Environment, ValueSource::Document)
        );
    }
}
