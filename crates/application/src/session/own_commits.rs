use std::collections::{BTreeMap, BTreeSet};
use std::num::NonZeroUsize;

use pirap_domain::{BranchKey, DocPath, Head, LabelledNames};

use super::{Notice, State, WorkspaceSession};

const NEWEST_COMMITS: NonZeroUsize = NonZeroUsize::new(64).unwrap();

#[derive(Default)]
pub(super) struct Followed {
    branches: BTreeMap<BranchKey, BranchKey>,
    drafts: BTreeMap<(BranchKey, DocPath), BranchKey>,
}

impl Followed {
    pub(super) fn now(&self, branch: &BranchKey) -> BranchKey {
        let mut now = branch;
        while let Some(next) = self.branches.get(now) {
            now = next;
        }
        now.clone()
    }

    pub(super) fn arrived_at(&mut self, branch: &BranchKey) {
        self.branches.remove(branch);
    }
}

impl WorkspaceSession {
    pub(super) fn a_commit_starts(&self) {
        self.work(|notices| {
            {
                let mut state = self.state();
                if !matches!(state.head.branch, BranchKey::Detached(_)) {
                    return;
                }
                state.change_workspace(|workspace| workspace.is_committing = true);
            }
            let _ = self.write_what_waits(notices);
        });
    }

    pub(super) fn a_commit_ended(&self) {
        self.work(|notices| {
            if !self.state().workspace.is_committing {
                return;
            }
            self.follow_git(notices);
            self.state().no_commit_runs();
            let _ = self.write_what_waits(notices);
        });
    }

    pub(super) fn is_after_our_commit(&self, from: &BranchKey, head: &Head) -> bool {
        let (BranchKey::Detached(before), BranchKey::Detached(now)) = (from, &head.branch) else {
            return false;
        };
        if !self.state().workspace.is_committing {
            return false;
        }
        let page = self.git.commits(0, NEWEST_COMMITS).unwrap_or_default();
        let parents: BTreeMap<_, _> = page
            .commits
            .into_iter()
            .map(|commit| (commit.id, commit.parents))
            .collect();
        let mut seen = BTreeSet::new();
        let mut next = vec![now];
        while let Some(commit) = next.pop() {
            if commit == before {
                return true;
            }
            if seen.insert(commit) {
                next.extend(parents.get(commit).into_iter().flatten());
            }
        }
        false
    }

    pub(super) fn follow_our_commit(&self, head: Head, notices: &mut Vec<Notice>) {
        let to = head.branch.clone();
        self.state().everything_follows(head);
        for _ in 0..2 {
            let _ = self.write_what_waits(notices);
        }
        notices.push(Notice::DraftsFollowedTheCommit(to));
    }
}

impl State {
    pub(super) fn no_commit_runs(&mut self) {
        self.change_workspace(|workspace| workspace.is_committing = false);
    }

    fn everything_follows(&mut self, head: Head) {
        let from = std::mem::replace(&mut self.head, head).branch;
        let to = self.head.branch.clone();
        for mut open in std::mem::take(&mut self.drafts).into_values() {
            open.draft.branch = to.clone();
            self.put_draft(open);
        }
        let on_disk = std::mem::take(&mut self.drafts_on_disk);
        for ((branch, path), changed_at) in on_disk {
            let is_moved = branch == from && self.drafts.contains_key(&path);
            let branch = if is_moved { to.clone() } else { branch };
            if is_moved {
                let key = (to.clone(), path.clone());
                self.followed.drafts.insert(key, from.clone());
            }
            self.drafts_on_disk.insert((branch, path), changed_at);
        }
        self.change_workspace(|workspace| {
            let read = &mut workspace.sources_read_in_drafts;
            if let Some(documents) = read.remove(&from) {
                read.insert(to.clone(), documents);
            }
        });
        self.labels_follow(&from, &to);
        self.followed.branches.insert(from, to);
        self.no_commit_runs();
    }

    pub(super) fn discard_where_it_was(&mut self, branch: &BranchKey, path: &DocPath) {
        let key = (branch.clone(), path.clone());
        if let Some(before) = self.followed.drafts.remove(&key) {
            self.drafts_to_discard.insert((before, path.clone()));
        }
    }

    fn labels_follow(&mut self, from: &BranchKey, to: &BranchKey) {
        let names = self.labels.known().of(from).cloned().unwrap_or_default();
        self.labels.put(to, names);
        self.labels.put(from, LabelledNames::new());
    }
}
