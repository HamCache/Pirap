use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};

use gix::bstr::ByteSlice;
use gix::head::Kind;
use gix::refs::TargetRef;
use gix::{ObjectId, Repository, Tree};
use pirap_application::ports::GitError;
use pirap_domain::{BranchInfo, BranchKey, BranchName, Head, RefLabel};

use super::{Part, commit_id, lossy, tree, unreadable};

const BRANCHES: &[u8] = b"refs/heads/";
const REMOTES: &[u8] = b"refs/remotes/";
const TAGS: &[u8] = b"refs/tags/";

pub(super) fn head(repository: &Repository) -> Result<Head, GitError> {
    let mut head = repository.head().map_err(unreadable(Part::Head))?;
    let branch = match &head.kind {
        Kind::Symbolic(reference) => Some(branch_name(reference.name.as_bstr())?),
        Kind::Unborn(name) => Some(branch_name(name.as_bstr())?),
        Kind::Detached { .. } => None,
    };
    let commit = head
        .try_peel_to_id()
        .map_err(unreadable(Part::References))?
        .map(|id| commit_id(id.detach()));
    let branch = match (branch, &commit) {
        (Some(name), _) => BranchKey::Named(name),
        (None, Some(commit)) => BranchKey::Detached(commit.clone()),
        (None, None) => return Err(Part::Head.into()),
    };
    Ok(Head { branch, commit })
}

pub(super) fn branch_of_the_head(
    repository: &Repository,
) -> Result<Option<gix::refs::FullName>, GitError> {
    repository.head_name().map_err(unreadable(Part::Head))
}

fn branch_name(full: &gix::bstr::BStr) -> Result<BranchName, GitError> {
    let short = full.strip_prefix(BRANCHES).unwrap_or(full);
    BranchName::parse(&short.to_str_lossy()).map_err(unreadable(Part::References))
}

pub(super) fn ahead(repository: &Repository) -> Result<Option<usize>, GitError> {
    let Some(name) = repository.head_name().map_err(unreadable(Part::Head))? else {
        return Ok(None);
    };
    let Some(head) = head_commit(repository)? else {
        return Ok(None);
    };
    let Some(upstream) = upstream(repository, &name) else {
        return Ok(None);
    };
    if head == upstream {
        return Ok(Some(0));
    }
    let not_there = repository
        .rev_walk([head])
        .with_hidden([upstream])
        .all()
        .map_err(unreadable(Part::Commits))?;
    let mut ahead = 0;
    for commit in not_there {
        commit.map_err(unreadable(Part::Commits))?;
        ahead += 1;
    }
    Ok(Some(ahead))
}

fn upstream(repository: &Repository, branch: &gix::refs::FullName) -> Option<ObjectId> {
    let config = repository.config_snapshot();
    let short = branch.as_ref().shorten().to_str().ok()?;
    let is_local = config.string(format!("branch.{short}.remote").as_str())? == ".";
    let name = if is_local {
        let merge = config.string(format!("branch.{short}.merge").as_str())?;
        gix::refs::FullName::try_from(merge).ok()?
    } else {
        let fetch = gix::remote::Direction::Fetch;
        let name = repository.branch_remote_tracking_ref_name(branch.as_ref(), fetch)?;
        name.ok()?
    };
    let upstream = repository.try_find_reference(name.as_ref()).ok()??;
    Some(upstream.into_fully_peeled_id().ok()?.detach())
}

pub(super) fn branches(repository: &Repository) -> Result<Vec<BranchInfo>, GitError> {
    let platform = repository
        .references()
        .map_err(unreadable(Part::References))?;
    let branches = platform
        .local_branches()
        .map_err(unreadable(Part::References))?
        .filter_map(Result::ok)
        .filter_map(|reference| {
            let name = branch_name(reference.name().as_bstr()).ok()?;
            let tip = reference.into_fully_peeled_id().ok()?;
            Some(BranchInfo {
                name,
                tip: commit_id(tip.detach()),
            })
        })
        .collect();
    Ok(branches)
}

pub(super) fn files_on_other_branches(
    repository: &Repository,
    root: &Path,
    files: &[PathBuf],
) -> Result<BTreeSet<usize>, GitError> {
    let Some(folder) = folder_in_the_worktree(repository, root)? else {
        return Ok(BTreeSet::new());
    };
    let files: Vec<PathBuf> = files.iter().map(|file| folder.join(file)).collect();
    let trees = trees_of_other_branches(repository)?;
    tree::which_are_there(trees, &files, Part::References)
}

pub(super) fn files_in_the_last_commit(
    repository: &Repository,
    root: &Path,
    files: &[PathBuf],
) -> Result<BTreeSet<usize>, GitError> {
    let (Some(folder), Some(commit)) = (
        folder_in_the_worktree(repository, root)?,
        head_commit(repository)?,
    ) else {
        return Ok(BTreeSet::new());
    };
    let files: Vec<PathBuf> = files.iter().map(|file| folder.join(file)).collect();
    let tree = tree_of(repository, commit)?;
    tree::which_are_there(vec![tree], &files, Part::References)
}

fn folder_in_the_worktree(
    repository: &Repository,
    root: &Path,
) -> Result<Option<PathBuf>, GitError> {
    let Some(worktree) = repository.workdir() else {
        return Ok(None);
    };
    let worktree = worktree
        .canonicalize()
        .map_err(unreadable(Part::References))?;
    let root = root.canonicalize().map_err(unreadable(Part::References))?;
    let folder = root
        .strip_prefix(&worktree)
        .map_err(unreadable(Part::References))?;
    Ok(Some(folder.to_owned()))
}

fn tree_of(repository: &Repository, commit: ObjectId) -> Result<Tree<'_>, GitError> {
    repository
        .find_commit(commit)
        .map_err(unreadable(Part::References))?
        .tree()
        .map_err(unreadable(Part::References))
}

fn trees_of_other_branches(repository: &Repository) -> Result<Vec<Tree<'_>>, GitError> {
    let own = head(repository)?.branch;
    let mut tips = HashSet::new();
    let platform = repository
        .references()
        .map_err(unreadable(Part::References))?;
    for reference in platform
        .local_branches()
        .map_err(unreadable(Part::References))?
    {
        let reference = reference.map_err(unreadable(Part::References))?;
        let is_own =
            branch_name(reference.name().as_bstr()).is_ok_and(|name| own == BranchKey::Named(name));
        if !is_own {
            let tip = reference
                .into_fully_peeled_id()
                .map_err(unreadable(Part::References))?;
            tips.insert(tip.detach());
        }
    }
    tips.into_iter()
        .map(|tip| tree_of(repository, tip))
        .collect()
}

pub(super) struct RefSnapshot {
    tips: Vec<ObjectId>,
    labels: HashMap<ObjectId, Vec<RefLabel>>,
}

impl RefSnapshot {
    pub(super) fn read(repository: &Repository) -> Result<Self, GitError> {
        let mut tips = Vec::new();
        let mut labels: HashMap<ObjectId, Vec<RefLabel>> = HashMap::new();
        let own_head = head_commit(repository)?;
        if let Some(commit) = own_head {
            labels.entry(commit).or_default().push(RefLabel::Head);
        }
        let platform = repository
            .references()
            .map_err(unreadable(Part::References))?;
        for reference in platform
            .all()
            .map_err(unreadable(Part::References))?
            .filter_map(Result::ok)
        {
            let label = label(reference.name().as_bstr());
            let Ok(target) = reference.into_fully_peeled_id() else {
                continue;
            };
            tips.push(target.detach());
            if let Some(label) = label {
                labels.entry(target.detach()).or_default().push(label);
            }
        }
        tips.extend(own_head);
        tips.extend(heads_of_other_worktrees(repository)?);
        Ok(Self { tips, labels })
    }

    pub(super) fn tips(&self) -> &[ObjectId] {
        &self.tips
    }

    pub(super) fn labels_of(&self, commit: ObjectId) -> Vec<RefLabel> {
        self.labels.get(&commit).cloned().unwrap_or_default()
    }
}

fn label(full: &gix::bstr::BStr) -> Option<RefLabel> {
    if let Some(name) = full.strip_prefix(BRANCHES) {
        return BranchName::parse(&name.to_str_lossy())
            .ok()
            .map(RefLabel::Branch);
    }
    if let Some(name) = full.strip_prefix(REMOTES) {
        let is_default_branch_pointer = name.ends_with(b"/HEAD");
        return (!is_default_branch_pointer)
            .then(|| BranchName::parse(&name.to_str_lossy()).ok())?
            .map(RefLabel::Remote);
    }
    full.strip_prefix(TAGS)
        .map(|name| RefLabel::Tag(lossy(name.as_bstr())))
}

pub(super) fn head_commit(repository: &Repository) -> Result<Option<ObjectId>, GitError> {
    let mut head = repository.head().map_err(unreadable(Part::Head))?;
    let commit = head.try_peel_to_id().map_err(unreadable(Part::Head))?;
    Ok(commit.map(gix::Id::detach))
}

fn heads_of_other_worktrees(repository: &Repository) -> Result<Vec<ObjectId>, GitError> {
    let own = repository
        .git_dir()
        .canonicalize()
        .map_err(unreadable(Part::References))?;
    let heads = repository
        .worktrees_including_main()
        .map_err(unreadable(Part::References))?
        .filter_map(Result::ok)
        .filter(|worktree| {
            worktree
                .git_dir()
                .canonicalize()
                .is_ok_and(|dir| dir != own)
        })
        .filter_map(|worktree| head_commit(&worktree).ok()?)
        .collect();
    Ok(heads)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct GitState {
    pub head: Head,
    pub refs: Vec<(String, String)>,
}

impl GitState {
    pub(super) fn without_repository() -> Self {
        Self {
            head: Head {
                branch: BranchKey::NoGit,
                commit: None,
            },
            refs: Vec::new(),
        }
    }

    pub(super) fn read(repository: &Repository) -> Result<Self, GitError> {
        let platform = repository
            .references()
            .map_err(unreadable(Part::References))?;
        let mut refs: Vec<(String, String)> = platform
            .all()
            .map_err(unreadable(Part::References))?
            .filter_map(Result::ok)
            .map(|reference| {
                let name = reference.name().as_bstr().to_string();
                let target = match reference.target() {
                    TargetRef::Object(id) => id.to_string(),
                    TargetRef::Symbolic(name) => name.as_bstr().to_string(),
                };
                (name, target)
            })
            .collect();
        let others = heads_of_other_worktrees(repository)?;
        refs.extend(
            others
                .into_iter()
                .map(|id| ("HEAD".to_owned(), id.to_string())),
        );
        Ok(Self {
            head: head(repository)?,
            refs,
        })
    }
}
