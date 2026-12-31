use pirap_domain::request::Request;
use pirap_domain::{Actor, DocPath, Document, Event, SecretSlot, SecretValue};

use super::{Notice, SessionError, WorkspaceSession};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FieldState {
    Empty,
    FilledByAVariable(String),
    OnThisComputer,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SecretFieldView {
    pub slot: SecretSlot,
    pub state: FieldState,
}

impl OpenDraft {
    pub(super) fn set_secret_field(
        &mut self,
        ready: Option<&ReadyDocument>,
        slot: &SecretSlot,
        value: SecretValue,
    ) -> Result<(), SessionError> {
        let document = &mut self.draft.document;
        let mut fields = document.secret_fields().into_iter();
        if !fields.any(|field| field.slot == *slot) {
            return Err(SessionError::NoSuchField(slot.clone()));
        }
        let nothing = SecretMap::new();
        let stored = ready.map_or(&nothing, |ready| &ready.loaded.secrets);
        if is_only_a_placeholder(value.expose()) {
            let text = value.expose().trim().to_owned();
            document.set_secret_field(slot, Some(text));
            secret_fields::forget_edit(slot, &mut self.edited);
        } else {
            document.set_secret_field(slot, None);
            secret_fields::put(slot, value, &mut self.edited, stored);
        }
        Ok(())
    }
}

impl WorkspaceSession {
    pub fn request(&self, path: &DocPath) -> Option<Request> {
        let state = self.state();
        match state.sheet(path)?.document {
            Document::Request(request) => Some(Request::clone(request)),
            _ => None,
        }
    }

    pub fn secret_fields(&self, path: &DocPath) -> Vec<SecretFieldView> {
        let state = self.state();
        let Some(sheet) = state.sheet(path) else {
            return Vec::new();
        };
        let fields = sheet.document.secret_fields().into_iter();
        fields
            .map(|field| SecretFieldView {
                state: match &field.text {
                    Some(text) if field.is_filled_by_a_variable() => {
                        FieldState::FilledByAVariable(text.clone())
                    }
                    _ if field.is_typed() || sheet.field_secret(&field.slot).is_some() => {
                        FieldState::OnThisComputer
                    }
                    _ => FieldState::Empty,
                },
                slot: field.slot,
            })
            .collect()
    }

    pub fn set_secret_field(
        &self,
        path: &DocPath,
        slot: &SecretSlot,
        value: SecretValue,
    ) -> Result<(), SessionError> {
        let is_known = |document: &Document| {
            let mut fields = document.secret_fields().into_iter();
            fields.any(|field| field.slot == *slot)
        };
        {
            let state = self.state();
            let sheet = state.sheet(path);
            let sheet = sheet.ok_or_else(|| SessionError::NotOpen(path.clone()))?;
            if !is_known(sheet.document) {
                return Err(SessionError::NoSuchField(slot.clone()));
            }
        }
        self.edit_draft(path, |open, ready| {
            open.set_secret_field(ready, slot, value);
            Ok(())
        })?;
        self.tell(Notice::DraftChanged(path.clone()));
        Ok(())
    }

    pub fn reveal_field(
        &self,
        path: &DocPath,
        slot: &SecretSlot,
    ) -> Result<SecretValue, SessionError> {
        self.hand_out_field(path, slot, |document, slot| Event::SecretViewed {
            document,
            slot,
        })
    }

    pub fn copy_field(
        &self,
        path: &DocPath,
        slot: &SecretSlot,
    ) -> Result<SecretValue, SessionError> {
        self.hand_out_field(path, slot, |document, slot| Event::SecretCopied {
            document,
            slot,
        })
    }

    fn hand_out_field(
        &self,
        path: &DocPath,
        slot: &SecretSlot,
        event: impl FnOnce(DocPath, SecretSlot) -> Event,
    ) -> Result<SecretValue, SessionError> {
        self.work_on_this_branch(|notices| {
            let value = {
                let state = self.state();
                let sheet = state.sheet(path);
                let sheet = sheet.ok_or_else(|| SessionError::NotOpen(path.clone()))?;
                let mut fields = sheet.document.secret_fields().into_iter();
                let field = fields.find(|field| field.slot == *slot);
                let field = field.ok_or_else(|| SessionError::NoSuchField(slot.clone()))?;
                let kept = sheet.field_secret(slot).cloned();
                match field.text {
                    Some(text) if !text.is_empty() => SecretValue::new(text),
                    Some(_) | None => {
                        kept.ok_or_else(|| SessionError::NoSuchField(slot.clone()))?
                    }
                }
            };
            let event = event(path.clone(), slot.clone());
            self.record_now(&Actor::User, |_| event, notices);
            Ok(value)
        })
    }
}
