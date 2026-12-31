use std::fmt;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use pirap_domain::{
    BranchName, ChangeSide, Changes, CommitId, Document, FileDiff, IndexId, Operation, RawText,
    RedactedText, SecretValue, WorkspacePath,
};

use super::{GitError, StoreError};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PrivateFile {
    pub path: WorkspacePath,
    pub is_in_last_commit: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SwitchRefusal {
    NotCommitted(Vec<String>),
    InTheWay(Vec<String>),
    Unfinished(Operation),
    OpenIn(PathBuf),
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ChangesError<Output = RedactedText> {
    #[error(transparent)]
    Git(#[from] GitError),
    #[error("this folder has no git repository")]
    NoRepository,
    #[error("{0:?} is there already")]
    GitIsThere(PathBuf),
    #[error("the git program is not on this computer")]
    GitMissing,
    #[error("another git program works on the index")]
    IndexLocked,
    #[error("another stage, unstage or commit of this workspace is running")]
    Busy,
    #[error("it was stopped")]
    Stopped,
    #[error("private files cannot go into git: {0:?}")]
    PrivateFiles(Vec<PrivateFile>),
    #[error("a merge conflict is not solved: {0:?}")]
    Conflicted(Vec<WorkspacePath>),
    #[error("nothing is staged")]
    NothingStaged,
    #[error("the commit has no message")]
    EmptyMessage,
    #[error("{0:?} is not finished")]
    OperationInProgress(Operation),
    #[error("the index changed while it was searched for secrets")]
    IndexMoved,
    #[error("which values are secret is unknown: {0}")]
    SecretsUnread(#[source] StoreError),
    #[error("the commit {commit} was made, but not on the last commit that was checked")]
    HeadMoved {
        commit: CommitId,
        index_is_behind: bool,
    },
    #[error("the drafts could not be written")]
    DraftsUnwritten,
    #[error("git init failed and {git:?} is left")]
    InitLeftGit { git: PathBuf, output: Output },
    #[error("git refused to switch: {why:?}")]
    SwitchRefused { why: SwitchRefusal, output: Output },
    #[error("the branch was switched, but then a hook failed")]
    HookFailedAfterSwitch { output: Output },
    #[error("the branch was switched, but then its hook was stopped")]
    HookStoppedAfterSwitch,
    #[error("git knows no name or email for the commit")]
    NoIdentity,
    #[error("the commit could not be signed")]
    SigningFailed { output: Output },
    #[error("the hook {hook} refused")]
    HookRefused { hook: String, output: Output },
    #[error("git failed")]
    Failed { output: Output },
}

impl<Before> ChangesError<Before> {
    pub fn map_output<After>(self, change: impl FnOnce(Before) -> After) -> ChangesError<After> {
        match self {
            Self::Git(error) => ChangesError::Git(error),
            Self::NoRepository => ChangesError::NoRepository,
            Self::GitIsThere(path) => ChangesError::GitIsThere(path),
            Self::GitMissing => ChangesError::GitMissing,
            Self::IndexLocked => ChangesError::IndexLocked,
            Self::Busy => ChangesError::Busy,
            Self::Stopped => ChangesError::Stopped,
            Self::PrivateFiles(files) => ChangesError::PrivateFiles(files),
            Self::Conflicted(files) => ChangesError::Conflicted(files),
            Self::NothingStaged => ChangesError::NothingStaged,
            Self::EmptyMessage => ChangesError::EmptyMessage,
            Self::OperationInProgress(operation) => ChangesError::OperationInProgress(operation),
            Self::IndexMoved => ChangesError::IndexMoved,
            Self::SecretsUnread(error) => ChangesError::SecretsUnread(error),
            Self::HeadMoved {
                commit,
                index_is_behind,
            } => ChangesError::HeadMoved {
                commit,
                index_is_behind,
            },
            Self::DraftsUnwritten => ChangesError::DraftsUnwritten,
            Self::InitLeftGit { git, output } => ChangesError::InitLeftGit {
                git,
                output: change(output),
            },
            Self::SwitchRefused { why, output } => ChangesError::SwitchRefused {
                why,
                output: change(output),
            },
            Self::HookFailedAfterSwitch { output } => ChangesError::HookFailedAfterSwitch {
                output: change(output),
            },
            Self::HookStoppedAfterSwitch => ChangesError::HookStoppedAfterSwitch,
            Self::NoIdentity => ChangesError::NoIdentity,
            Self::SigningFailed { output } => ChangesError::SigningFailed {
                output: change(output),
            },
            Self::HookRefused { hook, output } => ChangesError::HookRefused {
                hook,
                output: change(output),
            },
            Self::Failed { output } => ChangesError::Failed {
                output: change(output),
            },
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct StopSwitch(Arc<AtomicBool>);

impl StopSwitch {
    pub fn stop(&self) {
        self.0.store(true, Ordering::Release);
    }

    pub fn is_stopped(&self) -> bool {
        self.0.load(Ordering::Acquire)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CommitSource {
    Index,
    Commit(CommitId),
}

#[derive(Clone, PartialEq)]
pub enum FileContent {
    Nothing,
    Text {
        text: SecretValue,
        document: Option<Box<Document>>,
    },
    TooLarge,
}

impl fmt::Debug for FileContent {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Nothing => "Nothing",
            Self::Text { .. } => "Text",
            Self::TooLarge => "TooLarge",
        })
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct CommittedFile {
    pub path: WorkspacePath,
    pub now: FileContent,
    pub before: FileContent,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommitContent {
    pub index: IndexId,
    pub files: usize,
    pub private: Vec<PrivateFile>,
    pub operation: Option<Operation>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewCommit {
    pub id: CommitId,
    pub is_the_checked_index: bool,
    pub index_is_behind: bool,
}

pub trait GitChanges: Send + Sync {
    fn read(&self) -> Result<Option<Changes>, GitError>;

    fn diff(&self, file: &WorkspacePath, side: ChangeSide) -> Result<FileDiff, GitError>;

    fn read_content(
        &self,
        source: &CommitSource,
        visit: &mut dyn FnMut(CommittedFile),
    ) -> Result<CommitContent, ChangesError<RawText>>;

    fn worktree(&self) -> Option<PathBuf>;

    fn init(&self, stop: &StopSwitch) -> Result<(), ChangesError<RawText>>;

    fn switch(&self, branch: &BranchName, stop: &StopSwitch) -> Result<(), ChangesError<RawText>>;

    fn stage(
        &self,
        files: &[WorkspacePath],
        stop: &StopSwitch,
    ) -> Result<(), ChangesError<RawText>>;

    fn unstage(
        &self,
        files: &[WorkspacePath],
        stop: &StopSwitch,
    ) -> Result<(), ChangesError<RawText>>;

    fn commit(
        &self,
        message: &str,
        checked: &IndexId,
        stop: &StopSwitch,
    ) -> Result<NewCommit, ChangesError<RawText>>;
}
