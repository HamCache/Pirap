use pirap_domain::{Draft, SecretMap, SecretSlot, VarName, Variable, variable_text};

use crate::ports::LoadedDocument;
use crate::variables::{EditError, forget_unused, type_over_a_script};

pub fn edit_as_text(
    draft: &mut Draft,
    edited: &mut SecretMap,
    stored: Option<&LoadedDocument>,
    before: &[Variable],
    text: &str,
) -> Result<(), EditError> {
    let Draft {
        document,
        typed_over_scripts,
        scripts_wrote_last,
        ..
    } = draft;
    let variables = document.variables_mut().ok_or(EditError::NoVariables)?;
    if variables.as_slice() != before {
        return Err(EditError::ChangedMeanwhile);
    }
    let read = variable_text::read(text, before)?;
    for variable in &read.variables {
        let is_as_before =
            |old: &Variable| (&old.name, &old.value) == (&variable.name, &variable.value);
        let slot = SecretSlot::variable(&variable.name);
        if !before.iter().any(is_as_before) || read.typed_secrets.contains_key(&slot) {
            type_over_a_script(
                typed_over_scripts,
                scripts_wrote_last,
                stored,
                &variable.name,
            );
        }
        let was_on = |old: &Variable| old.name == variable.name && old.enabled;
        if !variable.enabled && before.iter().any(was_on) {
            scripts_wrote_last.remove(&variable.name);
        }
    }
    let is_left = |name: &VarName| read.variables.iter().any(|variable| variable.name == *name);
    let is_removed = |name: &VarName| {
        let was_there = before.iter().any(|variable| variable.name == *name);
        was_there && !is_left(name)
    };
    typed_over_scripts.retain(|name| !is_removed(name));
    scripts_wrote_last.retain(|name| !is_removed(name));
    edited.extend(read.typed_secrets.clone());
    *variables = read.variables;
    forget_unused(edited, variables);
    Ok(())
}
