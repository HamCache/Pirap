use std::sync::Arc;

use pirap_domain::{ContentHash, DocPath, Document, LocalMap, SecretMap};

use super::{PrivateFiles, PrivateValues, StoreError};
use crate::save_guard::Cleared;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AsRead {
    pub path: DocPath,
    pub hash: ContentHash,
    pub private: PrivateValues,
}

#[derive(Debug, Clone, PartialEq)]
pub enum NewText {
    Written(Box<Cleared<Document>>),
    CopyOf(DocPath),
}

#[derive(Debug, Clone, PartialEq)]
pub struct NewContent {
    pub path: DocPath,
    pub text: NewText,
    pub secrets: SecretMap,
    pub locals: LocalMap,
    pub as_open_as: Option<DocPath>,
    pub beside: PrivateValues,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct ManyChanges {
    pub as_read: Vec<AsRead>,
    pub writes: Vec<NewContent>,
    pub removals: Vec<(DocPath, PrivateFiles)>,
}

pub trait FilesBefore: Send + Sync {
    fn put_back(&self) -> Result<(), StoreError>;
}

pub type SharedFilesBefore = Arc<dyn FilesBefore>;
