use std::collections::{BTreeMap, BTreeSet};
use std::num::NonZeroUsize;

use pirap_domain::{BranchKey, CommitId, DocPath, Draft, Head, LabelledNames, RunningCommit};

use super::{LoadedBranch, Notice, OpenDraft, State, WorkspaceSession};
use crate::ports::{CommitPage, KeptDraft};

const COMMITS_IN_A_PAGE: NonZeroUsize = NonZeroUsize::new(256).unwrap();
const MOST_PAGES: usize = 16;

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
                let BranchKey::Detached(commit) = state.head.branch.clone() else {
                    return;
                };
                state.change_workspace(|workspace| {
                    workspace.running_commit = Some(RunningCommit {
                        started_on: commit.clone(),
                        drafts_on: commit,
                    });
                });
            }
            let _ = self.write_what_waits(notices);
        });
    }

    pub(super) fn a_commit_ended(&self) {
        self.work(|notices| {
            if self.state().workspace.running_commit.is_none() {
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
            (BranchKey::Detached(from), BranchKey::Detached(now)) => {
                let running = self.state().workspace.running_commit.clone();
                running.is_some_and(|running| {
                    running.drafts_on == *from && self.is_built_on(&running.started_on, now)
                })
            }
            _ => false,
        }
    }

    fn is_built_on(&self, before: &CommitId, now: &CommitId) -> bool {
        let mut newer = BTreeSet::from([now.clone()]);
        for page in 0..MOST_PAGES {
            if newer.contains(before) {
                return true;
            }
            let skip = page * COMMITS_IN_A_PAGE.get();
            let found = self.git.commits(skip, COMMITS_IN_A_PAGE);
            let CommitPage { commits, has_more } = found.unwrap_or_default();
            for commit in commits {
                if newer.contains(&commit.id) {
                    newer.extend(commit.parents);
                }
            }
            if !has_more {
                break;
            }
        }
        newer.contains(before)
    }

    pub(super) fn follow_with_the_drafts(&self, head: Head, notices: &mut Vec<Notice>) {
        let (from, to) = (self.state().head.branch.clone(), head.branch.clone());
        let _ = self.write_what_waits(notices);
        let loaded = self.load_branch(&to, notices);
        self.read_labels(notices);
        let beside = self.state().everything_follows(head, loaded);
        for open in beside {
            let document = open.draft.path.clone();
            let (draft, secrets) = open.for_the_disk(&self.privacy());
            let draft = Draft {
                branch: to.clone(),
                ..draft
            };
            match self.documents.keep_draft_beside(&draft, &secrets) {
                Ok(KeptDraft { file }) => {
                    let key = (from.clone(), document.clone());
                    let mut state = self.state();
                    state.drafts_elsewhere.remove(&key);
                    state.drafts_to_discard.insert(key);
                    drop(state);
                    notices.push(Notice::DraftFromBeforeGitKept { document, file });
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
        self.change_workspace(|workspace| workspace.running_commit = None);
    }

    fn everything_follows(&mut self, head: Head, mut loaded: LoadedBranch) -> Vec<OpenDraft> {
        let (from, to) = (self.head.branch.clone(), head.branch.clone());
        let mut beside = BTreeMap::new();
        for (path, mut open) in std::mem::take(&mut self.drafts) {
            let before = (from.clone(), path.clone());
            let after = (to.clone(), path.clone());
            let waiting = self.drafts_elsewhere.get(&after);
            let there = waiting
                .filter(|waiting| !waiting.is_written())
                .or_else(|| loaded.drafts.get(&path));
            if there.is_some_and(|there| !there.says_the_same_as(&open)) {
                self.drafts_elsewhere.insert(before, open.clone());
                beside.insert(path, open);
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
            if let (Some(running), BranchKey::Detached(now)) = (&mut workspace.running_commit, &to)
            {
                running.drafts_on = now.clone();
            }
            let read = &mut workspace.sources_read_in_drafts;
            let mut documents = read.remove(&from).unwrap_or_default();
            documents.retain(|path, _| !beside.contains_key(path));
            if !documents.is_empty() {
                read.entry(to.clone()).or_default().extend(documents);
            }
        });
        self.labels_follow(&from, &to);
        self.left_secrets_stay_at_home(&from, &to);
        self.moves.follow_the_branch(&from, &to);
        self.arrive(head, loaded);
        self.followed.branches.insert(from, to);
        beside.into_values().collect()
    }

    fn left_secrets_stay_at_home(&mut self, from: &BranchKey, to: &BranchKey) {
        let left = std::mem::take(&mut self.left_with_auth).into_iter();
        let left = left.map(|((branch, path), left)| {
            let branch = if branch == *from { to.clone() } else { branch };
            ((branch, path), left)
        });
        self.left_with_auth = left.collect();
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
