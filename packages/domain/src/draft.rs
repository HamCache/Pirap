use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use crate::doc_path::DocPath;
use crate::document::Document;
use crate::git::BranchKey;
use crate::hash::ContentHash;
use crate::name::VarName;
use crate::time::Timestamp;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Draft {
    pub path: DocPath,
    pub branch: BranchKey,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base: Option<ContentHash>,
    pub changed_at: Timestamp,
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub typed_over_scripts: BTreeSet<VarName>,
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub scripts_wrote_last: BTreeSet<VarName>,
    pub document: Document,
}

impl Draft {
    pub fn is_new_item(&self) -> bool {
        self.base.is_none()
    }

    pub fn conflicts_with(&self, on_disk: Option<&ContentHash>) -> bool {
        self.base.as_ref() != on_disk
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::Environment;

    #[test]
    fn a_draft_conflicts_when_the_file_is_not_the_one_it_started_from() {
        let old = ContentHash::of(b"old");
        let new = ContentHash::of(b"new");
        let mut draft = Draft {
            path: "environments/dev.yaml".parse().unwrap(),
            branch: BranchKey::NoGit,
            base: Some(old),
            changed_at: Timestamp::from_millis(1),
            typed_over_scripts: Default::default(),
            scripts_wrote_last: Default::default(),
            document: Document::Environment(Environment::default()),
        };
        assert!(!draft.conflicts_with(Some(&old)));
        assert!(draft.conflicts_with(Some(&new)));
        assert!(draft.conflicts_with(None));
        draft.base = None;
        assert!(draft.is_new_item());
        assert!(!draft.conflicts_with(None));
        assert!(draft.conflicts_with(Some(&new)));
        let text = serde_json::to_string(&draft).unwrap();
        assert_eq!(serde_json::from_str::<Draft>(&text).unwrap(), draft);
    }
}
