use std::fmt;

use pirap_domain::{DocPath, Variable, variable_text};

use super::place::{EditPlace, Landed};
use super::{OpenDraft, ReadyDocument, SessionError, WorkspaceSession};
use crate::text_edit::edit_as_text;

#[derive(Clone, PartialEq)]
pub struct VariablesText {
    place: EditPlace,
    variables: Vec<Variable>,
    text: String,
}

impl VariablesText {
    pub fn as_str(&self) -> &str {
        &self.text
    }

    pub fn place(&self) -> &EditPlace {
        &self.place
    }

    pub fn moved_with(&self, item: &DocPath, to: &DocPath) -> Option<Self> {
        let place = self.place.moved_with(item, to)?;
        Some(Self {
            place,
            ..self.clone()
        })
    }
}

impl fmt::Debug for VariablesText {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("VariablesText")
            .field("place", &self.place)
            .finish_non_exhaustive()
    }
}

impl WorkspaceSession {
    pub fn variables_as_text(&self, path: &DocPath) -> Option<VariablesText> {
        let state = self.state();
        let variables = state.sheet(path)?.document.variables().to_vec();
        Some(VariablesText {
            place: EditPlace::new(
                state.head.branch.clone(),
                path.clone(),
                state.ready(path).cloned(),
            ),
            text: variable_text::write(&variables),
            variables,
        })
    }

    pub fn edit_variables_as_text(
        &self,
        before: &VariablesText,
        text: &str,
    ) -> Result<Landed, SessionError> {
        let secret_names = self.secret_names();
        let change = |open: &mut OpenDraft, ready: Option<&ReadyDocument>| {
            open.with_new_names_labelled(ready, &secret_names, |open| {
                edit_as_text(
                    &mut open.draft,
                    &mut open.edited,
                    ready.map(|ready| &ready.loaded),
                    &before.variables,
                    text,
                )
            })
        };
        self.edit_at(&before.place, change)
    }
}
