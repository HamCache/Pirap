mod changes;
mod ignore_lines;
mod privacy;
mod refs;
mod repository;
mod tree;
mod walk;

use std::collections::BTreeSet;
use std::num::NonZeroUsize;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use gix::Repository;
use gix::bstr::{BStr, ByteSlice};
use pirap_application::ports::{CommitPage, GitError, GitReader};
use pirap_domain::{
    BranchInfo, BranchKey, CommitId, CommitInfo, DocPath, Head, Timestamp, WorkspaceRoot,
};

pub(crate) use changes::is_a_lock_of_pirap;
pub use changes::{
    GitProgram, GitSurroundings, OwnIndex, RepositoryChanges, SearchPath, UserConfig,
};
pub(crate) use privacy::PrivacyCheck;
pub(crate) use refs::GitState;
pub(crate) use repository::{GitFolders, kind_of_failure, worktree_around};

use crate::folder::PIRAP;
use refs::RefSnapshot;
use walk::{CommitTable, TopoWalk};

type IgnoreLines = Box<dyn Fn() -> BTreeSet<String> + Send + Sync>;

pub struct RepositoryReader {
    root: PathBuf,
    ignore_lines: IgnoreLines,
    graph: Mutex<Option<Graph>>,
}

struct Graph {
    table: CommitTable,
    refs: RefSnapshot,
    walk: TopoWalk,
}

impl RepositoryReader {
    pub fn new(
        root: &WorkspaceRoot,
        ignore_lines: impl Fn() -> BTreeSet<String> + Send + Sync + 'static,
    ) -> Self {
        Self {
            root: root.as_path().to_owned(),
            ignore_lines: Box::new(ignore_lines),
            graph: Mutex::new(None),
        }
    }
}

impl GitReader for RepositoryReader {
    fn head(&self) -> Result<Head, GitError> {
        match repository::open(&self.root)? {
            Some(repository) => refs::head(&repository),
            None => Ok(Head {
                branch: BranchKey::NoGit,
                commit: None,
            }),
        }
    }

    fn branches(&self) -> Result<Vec<BranchInfo>, GitError> {
        repository::open(&self.root)?.map_or_else(|| Ok(Vec::new()), |repo| refs::branches(&repo))
    }

    fn commits(&self, skip: usize, limit: NonZeroUsize) -> Result<CommitPage, GitError> {
        let mut graph = self.graph.lock().unwrap_or_else(PoisonError::into_inner);
        let Some(repository) = repository::open(&self.root)? else {
            *graph = None;
            return Ok(CommitPage::default());
        };
        let current = match graph.take() {
            Some(current) if skip > 0 => current,
            earlier => start_graph(&repository, earlier)?,
        };
        let current = graph.insert(current);
        let page = current.walk.page(&current.table, skip, limit);
        let commits = page
            .ids
            .iter()
            .map(|id| commit_info(&repository, *id, current))
            .collect::<Result<_, _>>()?;
        Ok(CommitPage {
            commits,
            has_more: page.has_more,
        })
    }

    fn is_on_another_branch(&self, document: &DocPath) -> Result<bool, GitError> {
        let found = self.on_other_branches(std::slice::from_ref(document))?;
        Ok(!found.is_empty())
    }

    fn on_other_branches(&self, documents: &[DocPath]) -> Result<BTreeSet<DocPath>, GitError> {
        let Some(repository) = repository::open(&self.root)? else {
            return Ok(BTreeSet::new());
        };
        let files = files_of(documents);
        let found = refs::files_on_other_branches(&repository, &self.root, &files)?;
        Ok(found
            .into_iter()
            .map(|one| documents[one].clone())
            .collect())
    }

    fn in_the_last_commit(&self, documents: &[DocPath]) -> Result<BTreeSet<DocPath>, GitError> {
        let Some(repository) = repository::open(&self.root)? else {
            return Ok(BTreeSet::new());
        };
        let files = files_of(documents);
        let found = refs::files_in_the_last_commit(&repository, &self.root, &files)?;
        Ok(found
            .into_iter()
            .map(|one| documents[one].clone())
            .collect())
    }

    fn has_uncommitted_ignore_line(&self) -> Result<bool, GitError> {
        repository::open(&self.root)?.map_or(Ok(false), |repository| {
            ignore_lines::any_uncommitted(&repository, &self.root, &(self.ignore_lines)())
        })
    }
}

fn files_of(documents: &[DocPath]) -> Vec<PathBuf> {
    let files = documents.iter().map(DocPath::as_str);
    files.map(|file| Path::new(PIRAP).join(file)).collect()
}

fn start_graph(repository: &Repository, earlier: Option<Graph>) -> Result<Graph, GitError> {
    let refs = RefSnapshot::read(repository)?;
    let mut table = CommitTable::matching(repository, earlier.map(|graph| graph.table))?;
    let tips = table.load(repository, refs.tips())?;
    let walk = TopoWalk::from_tips(&table, tips);
    Ok(Graph { table, refs, walk })
}

fn commit_info(
    repository: &Repository,
    id: gix::ObjectId,
    graph: &Graph,
) -> Result<CommitInfo, GitError> {
    let info = info_of(repository, id)?;
    Ok(CommitInfo {
        parents: graph.table.parents_of(id).map(commit_id).collect(),
        refs: graph.refs.labels_of(id),
        ..info
    })
}

fn head_info(repository: &Repository) -> Result<Option<CommitInfo>, GitError> {
    let head = refs::head_commit(repository)?;
    head.map(|id| info_of(repository, id)).transpose()
}

fn info_of(repository: &Repository, id: gix::ObjectId) -> Result<CommitInfo, GitError> {
    let commit = repository
        .find_commit(id)
        .map_err(unreadable(Part::Commits))?;
    let decoded = commit.decode().map_err(unreadable(Part::Commits))?;
    let author = decoded
        .author()
        .map_or_else(|_| String::new(), |author| lossy(author.name));
    let seconds = decoded.committer().map_or(0, |by| by.seconds());
    Ok(CommitInfo {
        id: commit_id(id),
        parents: decoded.parents().map(commit_id).collect(),
        author,
        committed_at: Timestamp::from_millis(seconds.saturating_mul(1000)),
        summary: lossy(decoded.message().summary().as_ref()),
        refs: Vec::new(),
    })
}

fn commit_id(id: gix::ObjectId) -> CommitId {
    CommitId::parse(&id.to_hex().to_string()).expect("git writes ids as 40 or 64 hex digits")
}

fn lossy(text: &BStr) -> String {
    text.to_str_lossy().trim().to_owned()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Part {
    Repository,
    Head,
    References,
    Reftables,
    Commits,
    Index,
    IgnoreFile,
    Attributes,
    Worktree,
}

impl From<Part> for GitError {
    fn from(part: Part) -> Self {
        let text = match part {
            Part::Repository => "its folder or config is damaged",
            Part::Head => "its HEAD is damaged",
            Part::References => "its branches or tags are damaged",
            Part::Reftables => "it keeps its branches in the reftable format",
            Part::Commits => "a commit is missing or damaged",
            Part::Index => "its index or ignore rules cannot be read",
            Part::IgnoreFile => "a .gitignore cannot be read",
            Part::Attributes => "a .gitattributes cannot be read",
            Part::Worktree => "a file of the workspace cannot be read",
        };
        Self::Unreadable(text.to_owned())
    }
}

fn unreadable<E>(part: Part) -> impl FnOnce(E) -> GitError {
    move |_| part.into()
}

pub(crate) fn git_spellings(root: &Path, path: &Path) -> Vec<PathBuf> {
    let repository = repository::open(root).ok().flatten();
    privacy::git_spellings(repository.as_ref(), path)
}

pub(crate) fn state(root: &Path) -> Result<GitState, GitError> {
    repository::open(root)?.map_or_else(
        || Ok(GitState::without_repository()),
        |repository| GitState::read(&repository),
    )
}
