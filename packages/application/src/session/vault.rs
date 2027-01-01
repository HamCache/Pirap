use std::collections::BTreeSet;

use pirap_domain::{Actor, DocKind, DocPath, NameError, SecretValue};

use super::consent::Gate;
use super::scripts::Scripting;
use super::secret_sources::secret_parts_of;
use super::{Notice, SessionError, State, WorkspaceSession};
use crate::ports::{
    ScriptPlace, StopSwitch, StoreError, VaultCall, VaultQuestion, VaultRefusal, VaultUse,
    VaultValues,
};
use crate::secret_finder::SecretFinder;

#[derive(Clone, Default)]
pub(super) struct VaultSeen(Vec<(String, SecretValue)>);

impl VaultSeen {
    fn add_all_of(&mut self, values: &VaultValues) {
        for (name, value) in values {
            let is_known = (self.0.iter()).any(|(known, text)| known == name && text == value);
            if !is_known {
                self.0.push((name.clone(), value.clone()));
            }
        }
    }

    pub(super) fn secrets(&self, finder: &SecretFinder) -> Vec<SecretValue> {
        let whole = self.0.iter().map(|(_, value)| value.clone());
        let parts = self.0.iter();
        let parts = parts.flat_map(|(name, value)| secret_parts_of(name, value.expose(), finder));
        whole.chain(parts).collect()
    }
}

impl Gate<'_> {
    fn let_into_the_vault(
        &self,
        collection: &DocPath,
        question: impl FnOnce(&VaultValues) -> VaultQuestion,
        stop: &StopSwitch,
    ) -> Result<(), VaultRefusal> {
        if *self.actor != Actor::User {
            return Err(VaultRefusal::NotAllowed);
        }
        let _others_wait = self.wait_for_my_question();
        check_stop(stop)?;
        let session = self.session;
        if session.collections_with_the_vault()?.contains(collection) {
            return Ok(());
        }
        let question = question(&session.vault_now()?);
        let is_allowed = self.consent.may_use_the_vault(&question, stop);
        check_stop(stop)?;
        if !is_allowed {
            return Err(VaultRefusal::NotAllowed);
        }
        session.work_on_private_files(|notices| {
            let store = &session.app.store;
            if let Err(error) = store.allow_the_vault(&session.root, collection) {
                notices.push(Notice::Trouble(error.into()));
            }
        });
        Ok(())
    }
}

fn check_stop(stop: &StopSwitch) -> Result<(), VaultRefusal> {
    if stop.is_stopped() {
        Err(VaultRefusal::Stopped)
    } else {
        Ok(())
    }
}

impl From<SessionError> for VaultRefusal {
    fn from(error: SessionError) -> Self {
        Self::Failed(error.to_string())
    }
}

impl Scripting<'_> {
    pub(super) fn use_the_vault(
        &self,
        place: &ScriptPlace,
        call: &VaultCall,
        stop: &StopSwitch,
    ) -> Result<Option<SecretValue>, VaultRefusal> {
        let collection = self.on_screen.collection();
        let collection = collection.ok_or(VaultRefusal::NotAllowed)?;
        if let VaultUse::Write(value) = &call.wanted {
            self.hide_from_now_on(&call.name, value);
        }
        let question = |values: &VaultValues| VaultQuestion {
            collection: collection.path.clone(),
            collection_title: collection.title.clone(),
            script: place.clone(),
            line: call.line,
            action: call.wanted.action(),
            name: self.hidden(&call.name),
            is_in_the_vault: values.contains_key(&call.name),
        };
        self.gate
            .let_into_the_vault(&collection.path, question, stop)?;
        let session = self.session;
        match &call.wanted {
            VaultUse::Read => {
                let value = session.vault_now()?.remove(&call.name);
                if let Some(value) = &value {
                    self.hide_from_now_on(&call.name, value);
                }
                Ok(value)
            }
            VaultUse::Write(value) => {
                session.put_in_the_vault(&call.name, value)?;
                Ok(None)
            }
            VaultUse::Delete => {
                session.remove_from_the_vault(&call.name)?;
                Ok(None)
            }
        }
    }

    fn hide_from_now_on(&self, name: &str, value: &SecretValue) {
        self.remember_the_secret(name, value.expose());
        self.tell_the_engine_what_to_hide();
    }
}

impl State {
    fn put_the_vault(&mut self, read: Result<VaultValues, StoreError>) {
        if self.vault != read {
            if let Ok(values) = &read {
                self.vault_seen.add_all_of(values);
            }
            self.vault = read;
            self.secrets_changed();
        }
    }

    pub(super) fn unread_vault(&self) -> Option<&StoreError> {
        self.vault.as_ref().err()
    }
}

impl WorkspaceSession {
    pub(super) fn read_the_vault(&self, notices: &mut Vec<Notice>) {
        let read = self.documents.load_vault();
        let is_new_trouble = read.is_err() && self.state().vault != read;
        if let Err(error) = &read
            && is_new_trouble
        {
            notices.push(Notice::Trouble(error.clone().into()));
        }
        self.state().put_the_vault(read);
    }

    fn vault_now(&self) -> Result<VaultValues, SessionError> {
        self.work_on_private_files(|notices| {
            self.read_the_vault(notices);
            let values = self.state().vault.clone();
            Ok(values?)
        })
    }

    fn change_the_vault(&self, change: impl Fn(&mut VaultValues)) -> Result<(), SessionError> {
        self.work_on_private_files(|_| {
            let values = self.documents.change_vault(&change)?;
            self.state().put_the_vault(Ok(values));
            Ok(())
        })
    }

    pub fn names_in_the_vault(&self) -> Result<Vec<String>, SessionError> {
        Ok(self.vault_now()?.into_keys().collect())
    }

    pub fn reveal_from_the_vault(&self, name: &str) -> Result<Option<SecretValue>, SessionError> {
        Ok(self.vault_now()?.remove(name))
    }

    pub fn put_in_the_vault(&self, name: &str, value: &SecretValue) -> Result<(), SessionError> {
        if name.is_empty() {
            return Err(NameError::Empty.into());
        }
        self.change_the_vault(|values| {
            values.insert(name.to_owned(), value.clone());
        })
    }

    pub fn remove_from_the_vault(&self, name: &str) -> Result<(), SessionError> {
        self.change_the_vault(|values| {
            values.remove(name);
        })
    }

    pub fn collections_with_the_vault(&self) -> Result<BTreeSet<DocPath>, SessionError> {
        Ok(self.app.store.collections_with_the_vault(&self.root)?)
    }

    pub fn forbid_the_vault(&self, collection: &DocPath) -> Result<(), SessionError> {
        Ok(self.app.store.forbid_the_vault(&self.root, collection)?)
    }

    pub(super) fn forbid_the_vault_to_a_deleted(&self, item: &DocPath, notices: &mut Vec<Notice>) {
        if item.kind() == DocKind::Collection
            && let Err(error) = self.forbid_the_vault(item)
        {
            notices.push(Notice::Trouble(error));
        }
    }
}
