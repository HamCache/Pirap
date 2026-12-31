use std::collections::{BTreeMap, BTreeSet};
use std::num::NonZeroUsize;

use pirap_domain::{BranchKey, CommitId, DocPath, Head, LabelledNames};

use super::{LoadedBranch, Notice, State, WorkspaceSession};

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

    pub(super) fn do_the_drafts_follow(&self, from: &BranchKey, head: &Head) -> bool {
        match (from, &head.branch) {
            (BranchKey::NoGit, to) => *to != BranchKey::NoGit,
            (BranchKey::Detached(before), BranchKey::Detached(now)) => {
                self.state().workspace.is_committing && self.is_built_on(before, now)
            }
            _ => false,
        }
    }

    fn is_built_on(&self, before: &CommitId, now: &CommitId) -> bool {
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

    pub(super) fn follow_with_the_drafts(&self, head: Head, notices: &mut Vec<Notice>) {
        let (from, to) = (self.state().head.branch.clone(), head.branch.clone());
        let _ = self.write_what_waits(notices);
        let loaded = self.load_branch(&to, notices);
        self.read_labels(notices);
        let beside = self.state().everything_follows(head, loaded);
        for document in beside {
            match self.documents.keep_draft_beside(&from, &to, &document) {
                Ok(kept) => {
                    let key = (from.clone(), document.clone());
                    self.state().drafts_to_discard.insert(key);
                    let file = kept.map(|kept| kept.file);
                    let told = file.map(|file| Notice::DraftFromBeforeGitKept { document, file });
                    notices.extend(told);
                }
                Err(error) => notices.push(Notice::Trouble(error.into())),
            }
        }
        for _ in 0..2 {
            let _ = self.write_what_waits(notices);
        }
        self.reload_secrets_in_drafts();
        self.drop_saved_drafts(notices);
        notices.push(Notice::BranchFollowed(to));
    }
}

impl State {
    pub(super) fn no_commit_runs(&mut self) {
        self.change_workspace(|workspace| workspace.is_committing = false);
    }

    fn everything_follows(&mut self, head: Head, mut loaded: LoadedBranch) -> BTreeSet<DocPath> {
        let (from, to) = (self.head.branch.clone(), head.branch.clone());
        let mut beside = BTreeSet::new();
        for (path, mut open) in std::mem::take(&mut self.drafts) {
            let before = (from.clone(), path.clone());
            let after = (to.clone(), path.clone());
            let waiting = self.drafts_elsewhere.get(&after);
            let there = waiting
                .filter(|waiting| !waiting.is_written())
                .or_else(|| loaded.drafts.get(&path));
            if there.is_some_and(|there| !there.says_the_same_as(&open)) {
                if open.is_written() {
                    beside.insert(path);
                } else {
                    self.drafts_elsewhere.insert(before, open);
                }
                continue;
            }
            open.draft.branch = to.clone();
            open.revision = self.next_revision();
            self.drafts_to_discard.remove(&after);
            if loaded.drafts_on_disk.remove(&before).is_some() {
                self.followed.drafts.insert(after, from.clone());
            }
            loaded.drafts.insert(path, open);
        }
        self.change_workspace(|workspace| {
            let read = &mut workspace.sources_read_in_drafts;
            let mut documents = read.remove(&from).unwrap_or_default();
            documents.retain(|path, _| !beside.contains(path));
            if !documents.is_empty() {
                read.entry(to.clone()).or_default().extend(documents);
            }
        });
        self.labels_follow(&from, &to);
        self.arrive(head, loaded);
        self.followed.branches.insert(from, to);
        self.no_commit_runs();
        beside
    }

    pub(super) fn discard_where_it_was(&mut self, branch: &BranchKey, path: &DocPath) {
        let key = (branch.clone(), path.clone());
        if let Some(before) = self.followed.drafts.remove(&key) {
            self.drafts_to_discard.insert((before, path.clone()));
        }
    }

    fn labels_follow(&mut self, from: &BranchKey, to: &BranchKey) {
        let known = self.labels.known();
        let mut names = known.of(to).cloned().unwrap_or_default();
        for (path, labelled) in known.of(from).into_iter().flatten() {
            let there = names.entry(path.clone()).or_default();
            there.extend(labelled.iter().cloned());
        }
        self.labels.put(to, names);
        self.labels.put(from, LabelledNames::new());
    }
}
