use std::cmp::Reverse;
use std::collections::HashMap;
use std::num::NonZeroUsize;
use std::ops::Range;

use gix::objs::Kind;
use gix::traverse::commit::{Either, find};
use gix::{ObjectId, Repository};
use pirap_application::ports::GitError;

use super::{Part, unreadable};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Node(u32);

impl Node {
    fn at(index: usize) -> Result<Self, GitError> {
        u32::try_from(index)
            .map(Self)
            .map_err(|_| Part::Commits.into())
    }

    fn index(self) -> usize {
        self.0 as usize
    }
}

struct Commit {
    id: ObjectId,
    committed: i64,
    parents: Option<Range<usize>>,
}

#[derive(Default, PartialEq, Eq)]
struct Overrides {
    shallow: Vec<ObjectId>,
    replacements: Vec<(ObjectId, ObjectId)>,
}

pub(super) struct CommitTable {
    overrides: Overrides,
    commits: Vec<Commit>,
    parents: Vec<Node>,
    nodes: HashMap<ObjectId, Node>,
}

impl CommitTable {
    pub(super) fn matching(
        repository: &Repository,
        earlier: Option<Self>,
    ) -> Result<Self, GitError> {
        let overrides = Overrides {
            shallow: repository
                .shallow_commits()
                .map_err(unreadable(Part::Commits))?
                .map(|commits| commits.iter().copied().collect())
                .unwrap_or_default(),
            replacements: repository.objects.store_ref().replacements().collect(),
        };
        Ok(match earlier {
            Some(table) if table.overrides == overrides => table,
            Some(_) | None => Self {
                overrides,
                commits: Vec::new(),
                parents: Vec::new(),
                nodes: HashMap::new(),
            },
        })
    }

    pub(super) fn load(
        &mut self,
        repository: &Repository,
        tips: &[ObjectId],
    ) -> Result<Vec<Node>, GitError> {
        let mut starts = Vec::with_capacity(tips.len());
        for tip in tips {
            if self.nodes.contains_key(tip) || is_commit(repository, *tip) {
                starts.push(self.node_of(*tip)?);
            }
        }
        let cache = repository
            .commit_graph_if_enabled()
            .map_err(unreadable(Part::Commits))?;
        let mut buffer = Vec::new();
        let mut unread = starts.clone();
        while let Some(node) = unread.pop() {
            if self.commits[node.index()].parents.is_some() {
                continue;
            }
            let id = self.commits[node.index()].id;
            let found = find(cache.as_ref(), &repository.objects, &id, &mut buffer)
                .map_err(unreadable(Part::Commits))?;
            let committed = found.commit_time().unwrap_or(0);
            let ids = if self.overrides.shallow.contains(&id) {
                Vec::new()
            } else {
                parent_ids(found, cache.as_ref())?
            };
            let first = self.parents.len();
            for parent in ids {
                let parent = self.node_of(parent)?;
                self.parents.push(parent);
                unread.push(parent);
            }
            let commit = &mut self.commits[node.index()];
            commit.committed = committed;
            commit.parents = Some(first..self.parents.len());
        }
        Ok(starts)
    }

    pub(super) fn parents_of(&self, id: ObjectId) -> impl Iterator<Item = ObjectId> {
        self.nodes
            .get(&id)
            .into_iter()
            .flat_map(|node| self.parents(*node))
            .map(|parent| self.commits[parent.index()].id)
    }

    fn parents(&self, node: Node) -> &[Node] {
        self.commits[node.index()]
            .parents
            .clone()
            .map_or(&[], |range| &self.parents[range])
    }

    fn node_of(&mut self, id: ObjectId) -> Result<Node, GitError> {
        if let Some(node) = self.nodes.get(&id) {
            return Ok(*node);
        }
        let node = Node::at(self.commits.len())?;
        self.commits.push(Commit {
            id,
            committed: 0,
            parents: None,
        });
        self.nodes.insert(id, node);
        Ok(node)
    }
}

fn is_commit(repository: &Repository, id: ObjectId) -> bool {
    repository
        .find_header(id)
        .is_ok_and(|header| header.kind() == Kind::Commit)
}

fn parent_ids(
    commit: Either<'_, '_>,
    cache: Option<&gix::commitgraph::Graph>,
) -> Result<Vec<ObjectId>, GitError> {
    match (commit, cache) {
        (Either::CommitRefIter(commit), _) => Ok(commit.parent_ids().collect()),
        (Either::CachedCommit(commit), Some(cache)) => commit
            .iter_parents()
            .map(|position| {
                position
                    .map(|position| cache.commit_at(position).id().to_owned())
                    .map_err(unreadable(Part::Commits))
            })
            .collect(),
        (Either::CachedCommit(_), None) => Err(Part::Commits.into()),
    }
}

pub(super) struct Page {
    pub ids: Vec<ObjectId>,
    pub has_more: bool,
}

pub(super) struct TopoWalk {
    children_to_show: Vec<u32>,
    ready: Vec<Node>,
    shown: Vec<Node>,
}

impl TopoWalk {
    pub(super) fn from_tips(table: &CommitTable, mut tips: Vec<Node>) -> Self {
        let mut children_to_show = vec![0; table.commits.len()];
        let mut is_reached = vec![false; table.commits.len()];
        let mut unvisited = tips.clone();
        while let Some(node) = unvisited.pop() {
            if std::mem::replace(&mut is_reached[node.index()], true) {
                continue;
            }
            for parent in table.parents(node) {
                children_to_show[parent.index()] += 1;
                unvisited.push(*parent);
            }
        }
        tips.sort_by_key(|tip| Reverse(table.commits[tip.index()].committed));
        let mut is_listed = vec![false; table.commits.len()];
        let mut ready: Vec<Node> = tips
            .into_iter()
            .filter(|tip| {
                children_to_show[tip.index()] == 0
                    && !std::mem::replace(&mut is_listed[tip.index()], true)
            })
            .collect();
        ready.reverse();
        Self {
            children_to_show,
            ready,
            shown: Vec::new(),
        }
    }

    pub(super) fn page(&mut self, table: &CommitTable, skip: usize, limit: NonZeroUsize) -> Page {
        let end = skip.saturating_add(limit.get());
        while self.shown.len() < end {
            let Some(node) = self.ready.pop() else {
                break;
            };
            self.shown.push(node);
            for parent in table.parents(node) {
                let waiting = &mut self.children_to_show[parent.index()];
                *waiting -= 1;
                if *waiting == 0 {
                    self.ready.push(*parent);
                }
            }
        }
        let shown = self.shown.iter().skip(skip).take(limit.get());
        Page {
            ids: shown.map(|node| table.commits[node.index()].id).collect(),
            has_more: self.shown.len() > end || !self.ready.is_empty(),
        }
    }
}
