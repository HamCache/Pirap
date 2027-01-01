use pirap_domain::{SecretValue, VarName, Variable};

use crate::variables::{SeenValue, Sheet, script_text_in};

impl<'a> Sheet<'a> {
    pub fn written(self, name: &VarName) -> Option<(&'a Variable, SeenValue<'a>)> {
        let variable = self.effective(name)?;
        Some((variable, self.seen(variable)))
    }

    pub fn shown(self, name: &VarName) -> Option<SeenValue<'a>> {
        self.script_value_in_effect(name)
            .or_else(|| Some(self.written(name)?.1))
    }

    pub fn written_secret(self, name: &VarName) -> Option<SecretValue> {
        match self.written(name)?.1 {
            SeenValue::Secret(secret) => secret.map(SecretValue::new),
            SeenValue::Plain(_) => None,
        }
    }

    pub fn holds_the_same_as(self, other: Sheet<'_>, name: &VarName) -> bool {
        let is_written_the_same = match (self.written(name), other.written(name)) {
            (Some((here, value)), Some((there, other))) => {
                here.enabled == there.enabled && value == other
            }
            (None, None) => true,
            (Some(_), None) | (None, Some(_)) => false,
        };
        is_written_the_same && self.script_text(name) == other.script_text(name)
    }

    pub fn changes_the_variable(self, name: &VarName) -> bool {
        let here = self.document.variables().iter();
        let in_the_file = self.stored.map_or(&[][..], |s| s.document.variables());
        let is_named = |variable: &&Variable| variable.name == *name;
        let is_typed_over = self.typed_over_scripts.contains(name)
            && self
                .stored
                .is_some_and(|s| script_text_in(s, name).is_some());
        let stored = self.stored.map(Self::of_the_file);
        is_typed_over
            || !here
                .filter(is_named)
                .eq(in_the_file.iter().filter(is_named))
            || self.secret(name) != stored.and_then(|file| file.secret(name))
    }
}

pub fn put_variable(variables: &mut Vec<Variable>, name: &VarName, from: &[Variable]) {
    let mut new = from.iter().filter(|variable| variable.name == *name);
    variables.retain_mut(|variable| {
        if variable.name != *name {
            return true;
        }
        match new.next() {
            Some(changed) => {
                variable.clone_from(changed);
                true
            }
            None => false,
        }
    });
    variables.extend(new.cloned());
}
