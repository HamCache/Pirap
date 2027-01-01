use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use pirap_domain::{
    ContentHash, Document, Draft, ImportSource, LocalMap, NameError, Origin, ScriptValue,
    SecretField, SecretMap, SecretSlot, SecretValue, TextProblem, VarName, Variable, VariableValue,
    secret_set_by_a_script,
};

use crate::ports::{LoadedDocument, LocalChanges, SecretChanges};
use crate::secret_fields;
use crate::secret_finder::SecretFinder;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum EditError {
    #[error("this document has no variables")]
    NoVariables,
    #[error("there is no variable {0}")]
    NoSuchVariable(VarName),
    #[error("there is already a variable {0}")]
    NameTaken(VarName),
    #[error(transparent)]
    Name(#[from] NameError),
    #[error(transparent)]
    Text(#[from] TextProblem),
    #[error("the variables changed after they were written as text")]
    ChangedMeanwhile,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VariableEdit {
    Add { name: VarName, value: SecretValue },
    Rename { from: VarName, to: VarName },
    SetValue { name: VarName, value: SecretValue },
    SetEnabled { name: VarName, enabled: bool },
    SetDescription { name: VarName, description: String },
    LabelSecret(VarName),
    RemoveSecretLabel(VarName),
    KeepScriptValue(VarName),
    Remove(VarName),
}

impl VariableEdit {
    pub fn can_bring_a_name(&self) -> bool {
        match self {
            Self::Add { .. } | Self::Rename { .. } | Self::KeepScriptValue(_) => true,
            Self::SetValue { .. }
            | Self::SetEnabled { .. }
            | Self::SetDescription { .. }
            | Self::LabelSecret(_)
            | Self::RemoveSecretLabel(_)
            | Self::Remove(_) => false,
        }
    }
}

#[derive(Clone, PartialEq, Eq)]
pub enum RowValue {
    Plain(String),
    FromScript(String),
    Secret { is_on_this_computer: bool },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VariableRow {
    pub name: VarName,
    pub value: RowValue,
    pub enabled: bool,
    pub description: String,
    pub origin: Origin,
    pub is_in_the_file: bool,
    pub is_from_script: bool,
    pub is_overridden_below: bool,
    pub looks_secret: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SeenValue<'a> {
    Plain(&'a str),
    Secret(Option<&'a str>),
}

impl fmt::Debug for SeenValue<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Plain(_) => "Plain",
            Self::Secret(_) => "Secret",
        })
    }
}

impl<'a> SeenValue<'a> {
    pub fn text(self) -> Option<&'a str> {
        match self {
            Self::Plain(text) => Some(text),
            Self::Secret(secret) => secret,
        }
    }

    pub fn is_secret(self) -> bool {
        matches!(self, Self::Secret(_))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Difference<'a> {
    pub name: Cow<'a, VarName>,
    pub from: Option<SeenValue<'a>>,
    pub to: Option<SeenValue<'a>>,
}

#[derive(Debug, Clone, Copy)]
pub struct Sheet<'a> {
    pub document: &'a Document,
    pub edited: &'a SecretMap,
    pub stored: Option<&'a LoadedDocument>,
    pub typed_over_scripts: &'a BTreeSet<VarName>,
    pub scripts_wrote_last: &'a BTreeSet<VarName>,
}

static NOTHING_EDITED: SecretMap = SecretMap::new();
static NO_LOCALS: LocalMap = LocalMap::new();
pub static NO_NAMES: BTreeSet<VarName> = BTreeSet::new();

impl<'a> Sheet<'a> {
    pub fn of_the_file(stored: &'a LoadedDocument) -> Self {
        Self {
            document: &stored.document,
            edited: &NOTHING_EDITED,
            stored: Some(stored),
            typed_over_scripts: &NO_NAMES,
            scripts_wrote_last: &NO_NAMES,
        }
    }

    fn variables(self) -> &'a [Variable] {
        self.document.variables()
    }

    fn stored_variables(self) -> &'a [Variable] {
        self.stored
            .map_or(&[], |stored| stored.document.variables())
    }

    fn stored_secrets(self) -> &'a SecretMap {
        self.stored
            .map_or(&NOTHING_EDITED, |stored| &stored.secrets)
    }

    fn locals(self) -> &'a LocalMap {
        self.stored.map_or(&NO_LOCALS, |stored| &stored.locals)
    }

    pub fn secret(self, name: &VarName) -> Option<&'a SecretValue> {
        value_of_secret(name, self.edited, self.stored_secrets())
    }

    pub fn field_secret(self, slot: &SecretSlot) -> Option<&'a SecretValue> {
        secret_fields::value_of(slot, self.edited, self.stored_secrets())
    }

    pub fn field_secrets_in_use(self) -> SecretMap {
        let kept_apart = |field: SecretField| {
            let is_apart = !field.is_typed() && !field.is_filled_by_a_variable();
            let value = self.field_secret(&field.slot).filter(|_| is_apart)?;
            Some((field.slot, value.clone()))
        };
        let fields = self.document.secret_fields().into_iter();
        fields.filter_map(kept_apart).collect()
    }

    pub fn token(self) -> SecretMap {
        let of_a_token = |slot: &SecretSlot| slot.is_of_a_token();
        let stored = self.stored_secrets().iter();
        let kept = stored
            .chain(self.edited)
            .filter(|(slot, _)| of_a_token(slot));
        let copied = kept.map(|(slot, value)| (slot.clone(), value.clone()));
        if secret_fields::asks_for_a_token(self.document) {
            copied.collect()
        } else {
            SecretMap::new()
        }
    }

    pub fn secrets_in_use(self) -> SecretMap {
        let labelled = self.variables().iter().filter(|v| v.is_secret());
        labelled
            .filter_map(|v| Some((SecretSlot::variable(&v.name), self.secret(&v.name)?.clone())))
            .collect()
    }

    pub fn secrets_from_scripts_in_use(self) -> SecretMap {
        let in_use = |(slot, value): (&SecretSlot, &SecretValue)| {
            self.script_text(&slot.as_set_by_a_script()?)?;
            Some((slot.clone(), value.clone()))
        };
        self.stored_secrets().iter().filter_map(in_use).collect()
    }

    pub fn secrets_labelled_elsewhere(self) -> impl Iterator<Item = (VarName, SecretValue)> + 'a {
        let kept = self.stored_secrets().iter();
        kept.filter_map(move |(slot, value)| {
            let variable = slot.as_variable()?;
            let is_covered = self.script_text(&variable).is_some();
            let here = self.effective(&variable).map(|here| self.seen(here));
            let is_seen_here = here
                .and_then(SeenValue::text)
                .is_some_and(|text| text.contains(value.expose()));
            (is_covered || !is_seen_here).then(|| (variable, value.clone()))
        })
    }

    pub fn locals_in_use(self) -> LocalMap {
        let in_use = |(name, _): &(&VarName, &ScriptValue)| self.script_text(name).is_some();
        let in_use = self.locals().iter().filter(in_use);
        in_use
            .map(|(name, value)| (name.clone(), value.clone()))
            .collect()
    }

    fn was_taken_out_here(self, name: &VarName) -> bool {
        let file = self.stored.map(Self::of_the_file);
        let saved = file.and_then(|file| file.effective(name));
        saved.is_some_and(|saved| match self.effective(name) {
            Some(here) => saved.enabled && !here.enabled,
            None => true,
        })
    }

    pub fn was_changed_by_the_user(self, name: &VarName) -> bool {
        if self.typed_over_scripts.contains(name) || self.was_taken_out_here(name) {
            return true;
        }
        let file = self.stored.map(Self::of_the_file);
        let before = file.and_then(|file| file.seen(file.effective(name)?).text());
        self.effective(name)
            .is_some_and(|here| self.seen(here).text() != before)
    }

    pub fn seen(self, variable: &'a Variable) -> SeenValue<'a> {
        match &variable.value {
            VariableValue::Plain(text) => SeenValue::Plain(text),
            VariableValue::Secret => {
                SeenValue::Secret(self.secret(&variable.name).map(SecretValue::expose))
            }
        }
    }

    pub fn script_value_in_effect(self, name: &VarName) -> Option<SeenValue<'a>> {
        let text = self.script_text(name)?;
        let is_labelled = self.effective(name).is_some_and(Variable::is_secret);
        let is_set_secretly = secret_set_by_a_script(self.stored_secrets(), name).is_some();
        Some(if is_labelled || is_set_secretly {
            SeenValue::Secret(Some(text))
        } else {
            SeenValue::Plain(text)
        })
    }

    pub fn secret_in_effect(self, name: &VarName) -> Option<SecretValue> {
        let from_script = || match self.script_value_in_effect(name)? {
            SeenValue::Secret(text) => text.map(SecretValue::new),
            SeenValue::Plain(_) => None,
        };
        from_script().or_else(|| self.secret(name).cloned())
    }

    pub fn effective(self, name: &VarName) -> Option<&'a Variable> {
        effective_index(self.variables(), name).map(|index| &self.variables()[index])
    }

    fn kept_by_a_script(self, name: &VarName) -> Option<&'a str> {
        self.stored.and_then(|stored| script_text_in(stored, name))
    }

    pub fn script_text(self, name: &VarName) -> Option<&'a str> {
        let local = self.kept_by_a_script(name)?;
        if self.scripts_wrote_last.contains(name) {
            return Some(local);
        }
        if self.typed_over_scripts.contains(name) || self.was_taken_out_here(name) {
            return None;
        }
        let Some(here) = self.effective(name) else {
            return Some(local);
        };
        let file = self.stored.map(Self::of_the_file);
        let saved = file.and_then(|file| file.effective(name));
        let in_the_file = file
            .zip(saved)
            .map(|(file, saved)| file.seen(saved).text().unwrap_or_default());
        let here = self.seen(here).text().unwrap_or_default();
        (here != local && in_the_file == Some(here)).then_some(local)
    }

    pub fn rows(self, finder: &SecretFinder) -> Vec<VariableRow> {
        let variables = self.variables();
        let mut rows: Vec<VariableRow> = variables
            .iter()
            .enumerate()
            .map(|(index, variable)| {
                let is_effective = effective_index(variables, &variable.name) == Some(index);
                let script_value = self
                    .script_value_in_effect(&variable.name)
                    .filter(|_| is_effective);
                let value = match (script_value, self.seen(variable)) {
                    (Some(SeenValue::Plain(text)), _) => RowValue::FromScript(text.to_owned()),
                    (Some(secret @ SeenValue::Secret(_)), _) => RowValue::Secret {
                        is_on_this_computer: secret.text().is_some(),
                    },
                    (None, SeenValue::Plain(text)) => RowValue::Plain(text.to_owned()),
                    (None, SeenValue::Secret(secret)) => RowValue::Secret {
                        is_on_this_computer: secret.is_some(),
                    },
                };
                VariableRow {
                    looks_secret: value.looks_secret(&variable.name, finder),
                    name: variable.name.clone(),
                    value,
                    enabled: variable.enabled,
                    description: variable.description.clone(),
                    origin: variable.origin.clone(),
                    is_in_the_file: true,
                    is_from_script: script_value.is_some(),
                    is_overridden_below: !is_effective,
                }
            })
            .collect();
        rows.extend(self.rows_only_from_scripts(finder));
        rows
    }

    fn rows_only_from_scripts(self, finder: &SecretFinder) -> Vec<VariableRow> {
        let is_in = |variables: &[Variable], name: &VarName| {
            variables.iter().any(|variable| variable.name == *name)
        };
        let is_declared = |name: &VarName| {
            let was_removed_last = !self.scripts_wrote_last.contains(name);
            is_in(self.variables(), name)
                || (was_removed_last && is_in(self.stored_variables(), name))
        };
        self.names_from_scripts()
            .into_iter()
            .filter(|name| !is_declared(name))
            .filter_map(|name| {
                let value = match self.script_value_in_effect(&name)? {
                    SeenValue::Plain(text) => RowValue::FromScript(text.to_owned()),
                    SeenValue::Secret(text) => RowValue::Secret {
                        is_on_this_computer: text.is_some(),
                    },
                };
                Some((name, value))
            })
            .map(|(name, value)| VariableRow {
                looks_secret: value.looks_secret(&name, finder),
                name,
                value,
                enabled: true,
                description: String::new(),
                origin: Origin::Script,
                is_in_the_file: false,
                is_from_script: true,
                is_overridden_below: false,
            })
            .collect()
    }

    fn names_from_scripts(self) -> BTreeSet<VarName> {
        let secret = names_set_secretly_by_scripts(self.stored_secrets());
        self.locals().keys().cloned().chain(secret).collect()
    }

    pub fn values(self) -> BTreeMap<Cow<'a, VarName>, SeenValue<'a>> {
        let is_on = |name: &VarName| self.effective(name).is_none_or(|variable| variable.enabled);
        let script_values = self.names_from_scripts().into_iter().filter_map(|name| {
            let value = self.script_value_in_effect(&name)?;
            Some((Cow::Owned(name), value))
        });
        self.values_in_the_file()
            .into_iter()
            .filter(|(name, _)| is_on(name))
            .chain(script_values)
            .collect()
    }

    pub fn values_in_the_file(self) -> BTreeMap<Cow<'a, VarName>, SeenValue<'a>> {
        self.variables()
            .iter()
            .filter_map(|variable| {
                let effective = self.effective(&variable.name)?;
                Some((Cow::Borrowed(&effective.name), self.seen(effective)))
            })
            .collect()
    }

    pub fn is_the_same_as_the_file(self) -> bool {
        self.stored.is_some_and(|stored| {
            stored.document == *self.document
                && self
                    .edited
                    .iter()
                    .all(|(slot, value)| stored.secrets.get(slot) == Some(value))
                && !self
                    .variables()
                    .iter()
                    .any(|v| self.keeps_a_script_value(v))
                && !self.forgets_a_script_value()
        })
    }

    fn forgets_a_script_value(self) -> bool {
        let mut typed_over = self.typed_over_scripts.iter();
        typed_over.any(|name| self.kept_by_a_script(name).is_some())
    }

    fn keeps_a_script_value(self, variable: &Variable) -> bool {
        let local = self.kept_by_a_script(&variable.name);
        let is_kept_anyway = self.scripts_wrote_last.contains(&variable.name);
        !is_kept_anyway && local.is_some() && self.seen(variable).text() == local
    }

    pub fn was_saved_already(self) -> bool {
        self.stored.is_some_and(|stored| {
            let is_stored = |(slot, value)| stored.secrets.get(slot) == Some(value);
            let of_fields = self.edited.iter();
            let mut of_fields = of_fields.filter(|(slot, _)| !is_of_a_variable(slot));
            !self.forgets_a_script_value()
                && of_fields.all(is_stored)
                && without_values(self.document) == without_values(&stored.document)
                && differences_in_the_file(Self::of_the_file(stored), self)
                    .iter()
                    .all(|difference| match (difference.from, difference.to) {
                        (Some(SeenValue::Secret(Some(secret))), Some(SeenValue::Plain(text))) => {
                            secret == text
                        }
                        _ => false,
                    })
        })
    }

    pub fn secret_changes(self, cleared: &Document, found: SecretMap) -> SecretChanges {
        let mut set = found;
        let mut in_use = BTreeSet::new();
        for variable in cleared.variables().iter().filter(|v| v.is_secret()) {
            let slot = SecretSlot::variable(&variable.name);
            if let Some(value) = self.edited.get(&slot) {
                set.entry(slot.clone()).or_insert_with(|| value.clone());
            }
            if self.secret(&variable.name).is_some() {
                in_use.insert(slot);
            }
        }
        let of_fields = self.field_secrets_in_use().into_iter().chain(self.token());
        for (slot, value) in of_fields {
            if self.edited.contains_key(&slot) {
                set.entry(slot.clone()).or_insert(value);
            }
            in_use.insert(slot);
        }
        let declared = cleared.variables().iter().chain(self.stored_variables());
        let of_fields = self.stored_secrets().keys();
        let of_fields = of_fields.filter(|slot| slot.is_of_a_field() || slot.is_of_a_token());
        let mut remove: BTreeSet<SecretSlot> = declared
            .map(|variable| SecretSlot::variable(&variable.name))
            .chain(of_fields.cloned())
            .collect();
        remove.retain(|slot| {
            let is_stored = self.stored_secrets().contains_key(slot);
            is_stored && !in_use.contains(slot) && !set.contains_key(slot)
        });
        let not_shown = self.stored_secrets().keys().filter(|slot| {
            let from_a_script = slot.as_set_by_a_script();
            from_a_script.is_some_and(|name| self.script_text(&name).is_none())
        });
        remove.extend(not_shown.cloned());
        SecretChanges { set, remove }
    }

    pub fn values_not_taken_over(self) -> SecretMap {
        let labelled = self.variables().iter().filter(|v| v.is_secret());
        let still_stored = labelled.filter(|v| {
            self.stored_secrets()
                .contains_key(&SecretSlot::variable(&v.name))
        });
        still_stored
            .filter_map(|v| {
                let (mark, value) = self.edited.get_key_value(&without_a_value(&v.name))?;
                Some((mark.clone(), value.clone()))
            })
            .collect()
    }

    pub fn local_changes(self) -> LocalChanges {
        let shown_as_script_values: BTreeSet<&VarName> = self
            .locals()
            .keys()
            .filter(|name| self.script_text(name).is_some())
            .collect();
        LocalChanges {
            set: LocalMap::new(),
            remove: self
                .locals()
                .keys()
                .filter(|name| !shown_as_script_values.contains(name))
                .cloned()
                .collect(),
        }
    }
}

pub fn names_set_secretly_by_scripts(secrets: &SecretMap) -> impl Iterator<Item = VarName> {
    secrets.keys().filter_map(SecretSlot::as_set_by_a_script)
}

pub fn script_text_in<'a>(stored: &'a LoadedDocument, name: &VarName) -> Option<&'a str> {
    let secret = secret_set_by_a_script(&stored.secrets, name);
    let secret = secret.map(|(_, value)| value.expose());
    secret.or_else(|| stored.locals.get(name).map(ScriptValue::text))
}

fn without_a_value(name: &VarName) -> SecretSlot {
    SecretSlot::parse(&format!("without_a_value/{name}")).expect("a variable name fits in a slot")
}

fn is_of_a_variable(slot: &SecretSlot) -> bool {
    slot.as_variable().is_some() || slot.as_str().starts_with("without_a_value/")
}

fn value_of_secret<'a>(
    name: &VarName,
    edited: &'a SecretMap,
    stored: &'a SecretMap,
) -> Option<&'a SecretValue> {
    let slot = SecretSlot::variable(name);
    let in_the_file = || {
        let has_one = !edited.contains_key(&without_a_value(name));
        has_one.then(|| stored.get(&slot)).flatten()
    };
    edited.get(&slot).or_else(in_the_file)
}

pub fn forget_unused(edited: &mut SecretMap, variables: &[Variable]) {
    let secret_names = variables.iter().filter(|v| v.is_secret()).map(|v| &v.name);
    let in_use: BTreeSet<SecretSlot> = secret_names
        .flat_map(|name| {
            let slot = SecretSlot::variable(name);
            let is_typed = edited.contains_key(&slot);
            [Some(slot), (!is_typed).then(|| without_a_value(name))]
        })
        .flatten()
        .collect();
    edited.retain(|slot, _| in_use.contains(slot) || !is_of_a_variable(slot));
}

fn without_values(document: &Document) -> Document {
    let mut document = document.clone();
    for variable in document.variables_mut().into_iter().flatten() {
        variable.value = VariableValue::Secret;
    }
    document
}

impl fmt::Debug for RowValue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Plain(_) => "Plain",
            Self::FromScript(_) => "FromScript",
            Self::Secret { .. } => "Secret",
        })
    }
}

impl RowValue {
    fn looks_secret(&self, name: &VarName, finder: &SecretFinder) -> bool {
        match self {
            Self::Plain(text) | Self::FromScript(text) => {
                finder.looks_secret(Some(name.as_str()), text)
            }
            Self::Secret { .. } => false,
        }
    }
}

fn effective_index(variables: &[Variable], name: &VarName) -> Option<usize> {
    let is_named = |variable: &Variable| variable.name == *name;
    variables
        .iter()
        .rposition(|variable| is_named(variable) && variable.enabled)
        .or_else(|| variables.iter().rposition(is_named))
}

pub fn differences_in_the_file<'a>(before: Sheet<'a>, after: Sheet<'a>) -> Vec<Difference<'a>> {
    compare(before.values_in_the_file(), after.values_in_the_file())
}

pub fn differences_in_effect<'a>(
    before: Option<Sheet<'a>>,
    after: Option<Sheet<'a>>,
) -> Vec<Difference<'a>> {
    let values = |sheet: Option<Sheet<'a>>| sheet.map(Sheet::values).unwrap_or_default();
    compare(values(before), values(after))
}

fn compare<'a>(
    before: BTreeMap<Cow<'a, VarName>, SeenValue<'a>>,
    after: BTreeMap<Cow<'a, VarName>, SeenValue<'a>>,
) -> Vec<Difference<'a>> {
    let names: BTreeSet<Cow<'a, VarName>> = before.keys().chain(after.keys()).cloned().collect();
    names
        .into_iter()
        .map(|name| Difference {
            from: before.get(&name).copied(),
            to: after.get(&name).copied(),
            name,
        })
        .filter(|difference| difference.from != difference.to)
        .collect()
}

pub fn type_over_a_script(
    typed_over_scripts: &mut BTreeSet<VarName>,
    scripts_wrote_last: &mut BTreeSet<VarName>,
    stored: Option<&LoadedDocument>,
    name: &VarName,
) {
    scripts_wrote_last.remove(name);
    if stored.is_some_and(|stored| script_text_in(stored, name).is_some()) {
        typed_over_scripts.insert(name.clone());
    }
}

pub fn edit(
    draft: &mut Draft,
    edited: &mut SecretMap,
    stored: Option<&LoadedDocument>,
    change: VariableEdit,
) -> Result<(), EditError> {
    let Draft {
        document,
        typed_over_scripts,
        scripts_wrote_last,
        ..
    } = draft;
    let in_the_file = stored.map_or(&NOTHING_EDITED, |stored| &stored.secrets);
    let secret_of =
        |edited: &SecretMap, name: &VarName| value_of_secret(name, edited, in_the_file).cloned();
    let variables = document.variables_mut().ok_or(EditError::NoVariables)?;
    let index_of = |variables: &[Variable], name: &VarName| {
        effective_index(variables, name).ok_or_else(|| EditError::NoSuchVariable(name.clone()))
    };
    let check_is_free = |variables: &[Variable], name: &VarName| {
        if variables.iter().any(|variable| variable.name == *name) {
            Err(EditError::NameTaken(name.clone()))
        } else {
            Ok(())
        }
    };
    let mut is_typed = |name: &VarName| {
        type_over_a_script(typed_over_scripts, scripts_wrote_last, stored, name);
    };
    match change {
        VariableEdit::Add { name, value } => {
            check_is_free(variables, &name)?;
            is_typed(&name);
            variables.push(Variable::plain(name, value.expose()));
        }
        VariableEdit::Rename { from, to } => {
            let index = index_of(variables, &from)?;
            if from == to {
                return Ok(());
            }
            check_is_free(variables, &to)?;
            if variables[index].is_secret() {
                let slot = SecretSlot::variable(&to);
                if let Some(value) = secret_of(edited, &from) {
                    edited.insert(slot, value);
                } else if in_the_file.contains_key(&slot) {
                    edited.insert(without_a_value(&to), SecretValue::new(""));
                }
            }
            scripts_wrote_last.remove(&from);
            scripts_wrote_last.remove(&to);
            variables[index].name = to;
        }
        VariableEdit::SetValue { name, value } => {
            let index = index_of(variables, &name)?;
            is_typed(&name);
            match &mut variables[index].value {
                VariableValue::Plain(text) => value.expose().clone_into(text),
                VariableValue::Secret => {
                    edited.insert(SecretSlot::variable(&name), value);
                }
            }
        }
        VariableEdit::SetEnabled { name, enabled } => {
            let index = index_of(variables, &name)?;
            variables[index].enabled = enabled;
            if !enabled {
                scripts_wrote_last.remove(&name);
            }
        }
        VariableEdit::SetDescription { name, description } => {
            let index = index_of(variables, &name)?;
            variables[index].description = description;
        }
        VariableEdit::LabelSecret(name) => {
            let index = index_of(variables, &name)?;
            let value = std::mem::replace(&mut variables[index].value, VariableValue::Secret);
            if let VariableValue::Plain(text) = value {
                edited.insert(SecretSlot::variable(&name), SecretValue::new(text));
            }
        }
        VariableEdit::RemoveSecretLabel(name) => {
            let index = index_of(variables, &name)?;
            if variables[index].is_secret() {
                let value = secret_of(edited, &name);
                let text = value.map_or_else(String::new, |value| value.expose().to_owned());
                variables[index].value = VariableValue::Plain(text);
            }
        }
        VariableEdit::KeepScriptValue(name) => {
            let local = stored.and_then(|stored| script_text_in(stored, &name));
            let is_set_secretly = secret_set_by_a_script(in_the_file, &name).is_some();
            let declared = effective_index(variables, &name);
            let value = match (local, declared) {
                (Some(text), declared)
                    if is_set_secretly
                        || declared.is_some_and(|index| variables[index].is_secret()) =>
                {
                    let slot = SecretSlot::variable(&name);
                    edited.insert(slot, SecretValue::new(text));
                    VariableValue::Secret
                }
                (Some(text), _) => VariableValue::Plain(text.to_owned()),
                (None, _) => return Err(EditError::NoSuchVariable(name)),
            };
            scripts_wrote_last.remove(&name);
            match declared {
                Some(index) => variables[index].value = value,
                None => variables.push(Variable {
                    origin: Origin::Script,
                    value,
                    ..Variable::secret(name)
                }),
            }
        }
        VariableEdit::Remove(name) => {
            let index = index_of(variables, &name)?;
            variables.remove(index);
            typed_over_scripts.remove(&name);
            scripts_wrote_last.remove(&name);
        }
    }
    forget_unused(edited, variables);
    Ok(())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IncomingVariable {
    pub name: VarName,
    pub value: SecretValue,
    pub is_secret: bool,
}

pub fn merge(
    draft: &mut Draft,
    edited: &mut SecretMap,
    stored: Option<&LoadedDocument>,
    incoming: &[IncomingVariable],
    source: &ImportSource,
) -> Result<(), EditError> {
    let Draft {
        document,
        typed_over_scripts,
        scripts_wrote_last,
        ..
    } = draft;
    let origin = Origin::Imported(source.kind.clone());
    let key = Some(source.key());
    let variables = document.variables_mut().ok_or(EditError::NoVariables)?;
    for row in incoming {
        type_over_a_script(typed_over_scripts, scripts_wrote_last, stored, &row.name);
        let slot = SecretSlot::variable(&row.name);
        let value = if row.is_secret {
            edited.insert(slot, row.value.clone());
            VariableValue::Secret
        } else {
            VariableValue::Plain(row.value.expose().to_owned())
        };
        match effective_index(variables, &row.name) {
            Some(index) => {
                variables[index].value = value;
                variables[index].origin = origin.clone();
                variables[index].source = key.clone();
            }
            None => variables.push(Variable {
                value,
                origin: origin.clone(),
                source: key.clone(),
                ..Variable::secret(row.name.clone())
            }),
        }
    }
    forget_unused(edited, variables);
    Ok(())
}

pub fn hashes_of_secret_parts(
    finder: &SecretFinder,
    name: &VarName,
    value: &SecretValue,
) -> Vec<ContentHash> {
    let text = value.expose();
    finder
        .parts(Some(name.as_str()), text)
        .into_iter()
        .map(|part| ContentHash::of(text[part].as_bytes()))
        .collect()
}
