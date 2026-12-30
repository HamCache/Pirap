use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::doc_path::DocPath;
use crate::git::BranchKey;
use crate::hash::ContentHash;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("the workspace folder needs an absolute path")]
pub struct NotAbsolute;

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "PathBuf", into = "PathBuf")]
pub struct WorkspaceRoot(PathBuf);

impl WorkspaceRoot {
    pub fn new(path: impl Into<PathBuf>) -> Result<Self, NotAbsolute> {
        let path = path.into();
        if path.is_absolute() {
            Ok(Self(path))
        } else {
            Err(NotAbsolute)
        }
    }

    pub fn as_path(&self) -> &Path {
        &self.0
    }

    pub fn folder_name(&self) -> String {
        self.0
            .file_name()
            .map_or_else(|| self.0.to_string_lossy(), |name| name.to_string_lossy())
            .into_owned()
    }
}

impl TryFrom<PathBuf> for WorkspaceRoot {
    type Error = NotAbsolute;

    fn try_from(path: PathBuf) -> Result<Self, Self::Error> {
        Self::new(path)
    }
}

impl From<WorkspaceRoot> for PathBuf {
    fn from(root: WorkspaceRoot) -> Self {
        root.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TabMenu {
    Request,
    Flows,
    Nfts,
    LoadTest,
    Environment,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct TabSet {
    #[serde(default)]
    pub tabs: Vec<DocPath>,
    #[serde(default)]
    pub active: Option<DocPath>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct WorkspaceState {
    #[serde(default)]
    pub active_environment: Option<DocPath>,
    #[serde(default)]
    pub open_tabs: BTreeMap<TabMenu, TabSet>,
    #[serde(default)]
    pub draft_tabs: BTreeMap<BranchKey, BTreeMap<TabMenu, Vec<DocPath>>>,
    #[serde(default)]
    pub open_folders: Vec<DocPath>,
    #[serde(default)]
    pub seen_sources: BTreeMap<DocPath, BTreeMap<String, ContentHash>>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_workspace_root_is_absolute_and_keeps_its_name() {
        assert_eq!(WorkspaceRoot::new("work/shop"), Err(NotAbsolute));
        for name in ["axum shop", "งาน", "-dash"] {
            let root = WorkspaceRoot::new(format!("/Users/me/{name}")).unwrap();
            assert_eq!(root.folder_name(), name);
        }
        assert!(serde_json::from_str::<WorkspaceRoot>(r#""relative""#).is_err());
    }

    #[test]
    fn the_state_reads_back_and_starts_empty() {
        let dev: DocPath = "environments/dev.yaml".parse().unwrap();
        let state = WorkspaceState {
            active_environment: Some(dev.clone()),
            open_tabs: BTreeMap::from([(
                TabMenu::Environment,
                TabSet {
                    tabs: vec![dev.clone()],
                    active: Some(dev.clone()),
                },
            )]),
            draft_tabs: BTreeMap::from([(
                "branch:feat/x".parse().unwrap(),
                BTreeMap::from([(TabMenu::Environment, vec![dev.clone()])]),
            )]),
            open_folders: Vec::new(),
            seen_sources: BTreeMap::from([(
                dev,
                BTreeMap::from([(".env".to_owned(), ContentHash::of(b"a=1"))]),
            )]),
        };
        let text = serde_json::to_string(&state).unwrap();
        assert_eq!(
            serde_json::from_str::<WorkspaceState>(&text).unwrap(),
            state
        );
        assert_eq!(
            serde_json::from_str::<WorkspaceState>("{}").unwrap(),
            WorkspaceState::default()
        );
    }
}
