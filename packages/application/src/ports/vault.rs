use std::collections::BTreeMap;

use pirap_domain::{DocPath, RedactedText, SecretValue};

use super::ScriptPlace;

pub type VaultValues = BTreeMap<String, SecretValue>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VaultUse {
    Read,
    Write(SecretValue),
    Delete,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VaultCall {
    pub name: String,
    pub wanted: VaultUse,
    pub line: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VaultRefusal {
    NotAllowed,
    Stopped,
    Failed(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum VaultAction {
    Read,
    Write,
    Delete,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VaultQuestion {
    pub collection: DocPath,
    pub collection_title: String,
    pub script: ScriptPlace,
    pub line: Option<u32>,
    pub action: VaultAction,
    pub name: RedactedText,
    pub is_in_the_vault: bool,
}

impl VaultUse {
    pub fn action(&self) -> VaultAction {
        match self {
            Self::Read => VaultAction::Read,
            Self::Write(_) => VaultAction::Write,
            Self::Delete => VaultAction::Delete,
        }
    }
}
