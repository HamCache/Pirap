use indexmap::IndexMap;
use pirap_domain::env_file::{ImportWarning, ImportedVariable, WarningReason};
use pirap_domain::{SecretValue, VarName};

#[derive(Default)]
pub(super) struct Collector {
    variables: IndexMap<VarName, Found>,
    warnings: Vec<ImportWarning>,
}

struct Found {
    value: SecretValue,
    line: usize,
}

impl Collector {
    pub(super) fn add(
        &mut self,
        name: &str,
        value: impl Into<String>,
        line: usize,
        notes: impl IntoIterator<Item = WarningReason>,
    ) {
        let Some(name) = self.name(name, line) else {
            return;
        };
        for reason in notes {
            self.warn(line, Some(name.clone()), reason);
        }
        let found = Found {
            value: SecretValue::new(value),
            line,
        };
        if let Some(before) = self.variables.insert(name.clone(), found) {
            let first_line = before.line;
            self.warn(line, Some(name), WarningReason::RepeatedName { first_line });
        }
    }

    pub(super) fn skip(&mut self, name: &str, line: usize, reason: WarningReason) {
        if let Some(name) = self.name(name, line) {
            self.warn(line, Some(name), reason);
        }
    }

    pub(super) fn warn(&mut self, line: usize, name: Option<VarName>, reason: WarningReason) {
        self.warnings.push(ImportWarning { line, name, reason });
    }

    pub(super) fn has(&self, name: &str) -> bool {
        self.variables.contains_key(name)
    }

    pub(super) fn finish(self) -> (Vec<ImportedVariable>, Vec<ImportWarning>) {
        let variables = self
            .variables
            .into_iter()
            .map(|(name, found)| ImportedVariable {
                name,
                value: found.value,
                line: found.line,
            })
            .collect();
        (variables, self.warnings)
    }

    fn name(&mut self, name: &str, line: usize) -> Option<VarName> {
        match VarName::parse(name) {
            Ok(name) => Some(name),
            Err(error) => {
                self.warn(line, None, WarningReason::NameSkipped(error));
                None
            }
        }
    }
}

pub(super) fn has_reference(text: &str) -> bool {
    text.match_indices('$').any(|(at, _)| {
        text[at + 1..]
            .chars()
            .next()
            .is_some_and(|next| next == '{' || next == '_' || next.is_ascii_alphabetic())
    })
}

pub(super) fn has_command(text: &str) -> bool {
    text.contains("$(")
}
