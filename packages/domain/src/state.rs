use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::doc_path::DocPath;
use crate::git::{BranchKey, CommitId};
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preview: Option<DocPath>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunningCommit {
    pub started_on: CommitId,
    pub drafts_on: CommitId,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct WorkspaceState {
    #[serde(default)]
    pub branch: Option<BranchKey>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub running_commit: Option<RunningCommit>,
    #[serde(default)]
    pub active_environment: Option<DocPath>,
    #[serde(default)]
    pub open_tabs: BTreeMap<TabMenu, TabSet>,
    #[serde(default)]
    pub draft_tabs: BTreeMap<BranchKey, BTreeMap<TabMenu, Vec<DocPath>>>,
    #[serde(default)]
    pub active_draft_tabs: BTreeMap<BranchKey, BTreeMap<TabMenu, DocPath>>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub tabs_when_left: BTreeMap<BranchKey, BTreeMap<TabMenu, Vec<DocPath>>>,
    #[serde(default)]
    pub open_folders: Vec<DocPath>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub opened_last_first: Vec<DocPath>,
    #[serde(default)]
    pub seen_sources: BTreeMap<DocPath, SourceHashes>,
    #[serde(default)]
    pub sources_read_in_drafts: BTreeMap<BranchKey, BTreeMap<DocPath, SourceHashes>>,
}

impl WorkspaceState {
    pub const MOST_OPENED: usize = 50;

    pub fn was_opened(&mut self, path: &DocPath) {
        self.opened_last_first.retain(|other| other != path);
        self.opened_last_first.insert(0, path.clone());
        self.opened_last_first.truncate(Self::MOST_OPENED);
    }
}

pub type SourceHashes = BTreeMap<String, ContentHash>;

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
    fn what_was_opened_last_comes_first_and_the_oldest_falls_off() {
        let path =
            |number: usize| -> DocPath { format!("environments/{number}.yaml").parse().unwrap() };
        let mut state = WorkspaceState::default();
        for number in 0..=WorkspaceState::MOST_OPENED {
            state.was_opened(&path(number));
        }
        state.was_opened(&path(3));
        assert_eq!(state.opened_last_first.len(), WorkspaceState::MOST_OPENED);
        assert_eq!(state.opened_last_first[..2], [path(3), path(50)]);
        assert!(!state.opened_last_first.contains(&path(0)));
    }

    #[test]
    fn the_state_reads_back_and_starts_empty() {
        let dev: DocPath = "environments/dev.yaml".parse().unwrap();
        let main: BranchKey = "branch:main".parse().unwrap();
        let hashes = SourceHashes::from([(".env".to_owned(), ContentHash::of(b"a=1"))]);
        let state = WorkspaceState {
            branch: Some(main.clone()),
            running_commit: Some(RunningCommit {
                started_on: CommitId::parse(&"a".repeat(40)).unwrap(),
                drafts_on: CommitId::parse(&"b".repeat(40)).unwrap(),
            }),
            active_environment: Some(dev.clone()),
            open_tabs: BTreeMap::from([(
                TabMenu::Environment,
                TabSet {
                    tabs: vec![dev.clone()],
                    active: Some(dev.clone()),
                    preview: Some(dev.clone()),
                },
            )]),
            draft_tabs: BTreeMap::from([(
                "branch:feat/x".parse().unwrap(),
                BTreeMap::from([(TabMenu::Environment, vec![dev.clone()])]),
            )]),
            active_draft_tabs: BTreeMap::from([(
                main.clone(),
                BTreeMap::from([(TabMenu::Environment, dev.clone())]),
            )]),
            tabs_when_left: BTreeMap::from([(
                main.clone(),
                BTreeMap::from([(TabMenu::Request, vec![dev.clone()])]),
            )]),
            open_folders: Vec::new(),
            opened_last_first: vec![dev.clone()],
            seen_sources: BTreeMap::from([(dev.clone(), hashes.clone())]),
            sources_read_in_drafts: BTreeMap::from([(main, BTreeMap::from([(dev, hashes)]))]),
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
