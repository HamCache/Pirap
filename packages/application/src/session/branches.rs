use std::collections::BTreeSet;
use std::num::NonZeroUsize;
use std::sync::Arc;

use pirap_domain::{Actor, BranchKey, DocPath, Event, Head};

use super::{Entry, LoadedBranch, LoadedEntry, Notice, SessionError, WorkspaceSession};
use crate::ports::{CommitPage, EditorError, WatchEvent};
use crate::tabs;

impl WorkspaceSession {
    pub fn current_branch(&self) -> BranchKey {
        self.state().head.branch.clone()
    }

    pub(super) fn on_watch_event(&self, event: WatchEvent) {
        self.work(|notices| match event {
            WatchEvent::HeadMoved(head) => self.follow(self.git.head().unwrap_or(head), notices),
            WatchEvent::DocumentsChanged(paths) => {
                if !self.follow_git(notices) {
                    self.reload(&paths, notices);
                }
            }
            WatchEvent::EventsWereLost => {
                if !self.follow_git(notices) {
                    self.reload_all(notices);
                    self.check_sources(notices);
                    self.check_exposed(notices);
                }
                notices.push(Notice::WorktreeChanged);
            }
            WatchEvent::WorktreeChanged => notices.push(Notice::WorktreeChanged),
            WatchEvent::RefsChanged => notices.push(Notice::BranchesChanged),
            WatchEvent::SourceFileChanged(_) => self.check_sources(notices),
            WatchEvent::IgnoreRulesChanged => self.check_exposed(notices),
        });
    }

    pub(super) fn follow_git(&self, notices: &mut Vec<Notice>) -> bool {
        match self.git.head() {
            Ok(head) if head.branch != self.state().head.branch => {
                self.follow(head, notices);
                true
            }
            Ok(_) => false,
            Err(error) => {
                notices.push(Notice::Trouble(error.into()));
                false
            }
        }
    }

    fn follow(&self, head: Head, notices: &mut Vec<Notice>) {
        let from = self.state().head.branch.clone();
        if from == head.branch {
            self.state().head = head;
            notices.push(Notice::BranchesChanged);
            self.reload_all(notices);
        } else if self.do_the_drafts_follow(&from, &head) {
            self.follow_with_the_drafts(head, notices);
        } else {
            self.switch_branch(from, head, notices);
        }
        self.check_sources(notices);
        self.check_exposed(notices);
    }

    fn check_exposed(&self, notices: &mut Vec<Notice>) {
        let exposed = self.documents.exposed_files();
        let is_trouble = |notice: &Notice| matches!(notice, Notice::Trouble(_));
        if exposed.is_err() && notices.iter().any(is_trouble) {
            return;
        }
        let before = std::mem::replace(&mut self.state().exposed, exposed.clone());
        if exposed != before {
            notices.push(match exposed {
                Ok(files) => Notice::FilesExposed(files),
                Err(error) => Notice::Trouble(error.into()),
            });
        }
    }

    pub(super) fn load_first_time(&self, head: Head, notices: &mut Vec<Notice>) {
        let last = self.state().head.branch.clone();
        if self.do_the_drafts_follow(&last, &head) {
            let commit = head.commit.clone();
            let before = Head {
                branch: last,
                commit,
            };
            self.load(before, notices);
            self.follow_with_the_drafts(head, notices);
            self.state().no_commit_runs();
            let _ = self.write_what_waits(notices);
        } else {
            self.state().no_commit_runs();
            self.load(head, notices);
        }
    }

    fn load(&self, head: Head, notices: &mut Vec<Notice>) {
        let last = self.state().head.branch.clone();
        if last != head.branch {
            let drafted = self.documents.list_drafts().unwrap_or_default();
            let with_drafts: BTreeSet<DocPath> = drafted
                .into_iter()
                .filter(|draft| draft.branch == last)
                .map(|draft| draft.path)
                .collect();
            self.state()
                .change_workspace(|state| tabs::leave_branch(state, &last, &with_drafts));
        }
        let loaded = self.load_branch(&head.branch, notices);
        self.read_labels(notices);
        self.state().arrive(head, loaded);
        self.drop_saved_drafts(notices);
        let _ = self.write_what_waits(notices);
        let branch = self.state().head.branch.clone();
        if last != branch {
            self.record_now(
                &Actor::Git,
                |_| Event::BranchSwitched {
                    from: last,
                    to: branch,
                },
                notices,
            );
        }
        self.check_sources(notices);
        self.check_exposed(notices);
    }

    fn switch_branch(&self, from: BranchKey, head: Head, notices: &mut Vec<Notice>) {
        let _ = self.write_what_waits(notices);
        let to = head.branch.clone();
        let loaded = self.load_branch(&to, notices);
        self.read_labels(notices);
        let (kept_drafts, restored_drafts) = {
            let mut state = self.state();
            (state.leave(&from), state.arrive(head, loaded))
        };
        let _ = self.write_what_waits(notices);
        notices.push(Notice::BranchSwitched {
            from: from.clone(),
            to: to.clone(),
            kept_drafts,
            restored_drafts,
        });
        notices.push(Notice::TabsChanged);
        self.drop_saved_drafts(notices);
        self.record_now(&Actor::Git, |_| Event::BranchSwitched { from, to }, notices);
    }

    fn reload_all(&self, notices: &mut Vec<Notice>) {
        self.reload_secrets_in_drafts();
        self.read_labels(notices);
        self.read_cookies(notices);
        self.read_the_vault(notices);
        match self.documents.list() {
            Ok(listing) => {
                let found = listing.documents.into_iter().chain(listing.without_yaml);
                let mut paths: BTreeSet<DocPath> = found.collect();
                let mut state = self.state();
                state.skipped = listing.skipped;
                state.unlisted = None;
                paths.extend(state.documents.keys().cloned());
                paths.extend(state.values_without_a_document.keys().cloned());
                drop(state);
                self.reload(&paths.into_iter().collect::<Vec<_>>(), notices);
            }
            Err(error) => {
                self.state().unlisted = Some(error.clone());
                notices.push(Notice::Trouble(error.into()));
            }
        }
    }

    pub(super) fn reload(&self, paths: &[DocPath], notices: &mut Vec<Notice>) {
        let finder = self.state().finder.clone();
        let mut changed = Vec::new();
        for (path, loaded) in self.load_entries(paths, &finder) {
            if self.put_entry(path, loaded) {
                changed.push(path.clone());
            }
        }
        if changed.is_empty() {
            return;
        }
        self.drop_saved_drafts(notices);
        let (conflicts, tabs_changed) = {
            let mut state = self.state();
            let gone: Vec<DocPath> = changed
                .iter()
                .filter(|path| !state.knows(path))
                .cloned()
                .collect();
            let tabs_changed = state.change_workspace(|workspace| {
                for path in &gone {
                    tabs::close_everywhere(workspace, path);
                }
            });
            let conflicts: Vec<DocPath> = changed
                .iter()
                .filter(|path| state.is_in_conflict(path))
                .cloned()
                .collect();
            (conflicts, tabs_changed)
        };
        notices.push(Notice::DocumentsChanged(changed));
        notices.extend(conflicts.into_iter().map(Notice::DraftConflicts));
        if tabs_changed {
            notices.push(Notice::TabsChanged);
        }
    }

    pub(super) fn reload_unread_secrets(&self, notices: &mut Vec<Notice>) {
        let (is_unlisted, unread, are_drafts_unread) = {
            let state = self.state();
            let private = state.values_without_a_document.iter();
            let unread = private.filter(|(_, read)| read.is_err());
            let unread: Vec<DocPath> = unread.map(|(path, _)| path.clone()).collect();
            let are_drafts_unread = state.unread_secrets_in_drafts().is_some();
            (state.unlisted.is_some(), unread, are_drafts_unread)
        };
        if self.state().unread_cookies().is_some() && !is_unlisted {
            self.read_cookies(notices);
        }
        if self.state().unread_vault().is_some() && !is_unlisted {
            self.read_the_vault(notices);
        }
        if are_drafts_unread && !is_unlisted {
            self.reload_secrets_in_drafts();
        }
        if is_unlisted {
            self.reload_all(notices);
        } else if !unread.is_empty() {
            self.reload(&unread, notices);
        }
    }

    fn put_entry(&self, path: &DocPath, loaded: LoadedEntry) -> bool {
        let LoadedEntry {
            entry,
            without_a_document,
        } = loaded;
        let mut state = self.state();
        state.put_values_without_a_document(path, without_a_document);
        let is_same = match (state.documents.get(path), &entry) {
            (Some(Entry::Ready(before)), Some(Entry::Ready(after))) => {
                before.loaded == after.loaded
            }
            (Some(Entry::Broken(before)), Some(Entry::Broken(after))) => before == after,
            (None, None) => true,
            (Some(_), _) | (None, Some(_)) => false,
        };
        if is_same {
            return false;
        }
        match entry {
            Some(entry) => state.documents.insert(path.clone(), entry),
            None => state.documents.remove(path),
        };
        state.labels_were_seen(path);
        state.secrets_changed();
        true
    }

    pub(super) fn drop_saved_drafts(&self, notices: &mut Vec<Notice>) {
        let mut state = self.state();
        let saved: Vec<DocPath> = state
            .drafts
            .iter()
            .filter(|(path, open)| {
                let ready = state.ready(path).map(Arc::as_ref);
                open.without_a_place.is_empty()
                    && state.is_in_conflict(path)
                    && open.sheet(ready).was_saved_already()
            })
            .map(|(path, _)| path.clone())
            .collect();
        for path in saved {
            state.keep_sources_read_in_draft(&path);
            state.drop_draft(&path);
            notices.push(Notice::DraftChanged(path));
        }
    }

    pub fn commits(&self, skip: usize, limit: NonZeroUsize) -> Result<CommitPage, SessionError> {
        Ok(self.git.commits(skip, limit)?)
    }

    pub fn open_in_editor(&self) -> Result<(), EditorError> {
        self.app.editor.open_folder(&self.root)
    }

    pub fn refresh(&self) {
        self.on_watch_event(WatchEvent::EventsWereLost);
    }
}

impl super::State {
    fn leave(&mut self, branch: &BranchKey) -> usize {
        let left = std::mem::take(&mut self.drafts);
        let with_drafts: BTreeSet<DocPath> = left.keys().cloned().collect();
        self.change_workspace(|workspace| tabs::leave_branch(workspace, branch, &with_drafts));
        for (path, open) in left {
            self.drafts_elsewhere.insert((branch.clone(), path), open);
        }
        with_drafts.len()
    }

    pub(super) fn arrive(&mut self, head: Head, loaded: LoadedBranch) -> usize {
        let branch = head.branch.clone();
        self.followed.arrived_at(&branch);
        self.head = head;
        self.documents = loaded.documents;
        self.values_without_a_document = loaded.values_without_a_document;
        let is_complete = loaded.unlisted.is_none();
        self.unlisted = loaded.unlisted;
        self.secrets_in_drafts = loaded.secrets_in_drafts;
        self.skipped = loaded.skipped;
        self.drafts = loaded.drafts;
        for (draft_branch, path) in self.drafts_to_discard.clone() {
            if draft_branch == branch {
                self.drafts.remove(&path);
            }
        }
        self.drafts_on_disk = loaded.drafts_on_disk;
        let waiting = std::mem::take(&mut self.drafts_elsewhere);
        for ((draft_branch, path), open) in waiting {
            if draft_branch == branch {
                if !open.is_written() {
                    self.drafts.insert(path, open);
                }
            } else {
                self.drafts_elsewhere.insert((draft_branch, path), open);
            }
        }
        let existing: BTreeSet<DocPath> = self
            .documents
            .keys()
            .chain(self.drafts.keys())
            .cloned()
            .collect();
        self.change_workspace(|workspace| {
            tabs::arrive_at_branch(workspace, &branch, |tab| {
                !is_complete || existing.contains(tab)
            });
        });
        self.labels_were_loaded(is_complete);
        self.secrets_changed();
        self.drafts.len()
    }

    pub(super) fn is_in_conflict(&self, path: &DocPath) -> bool {
        let on_disk = match self.documents.get(path) {
            Some(Entry::Ready(ready)) => Some(&ready.loaded.hash),
            Some(Entry::Broken(_)) => return false,
            None => None,
        };
        self.drafts
            .get(path)
            .is_some_and(|open| open.draft.conflicts_with(on_disk))
    }

    pub(super) fn keep_sources_read_in_draft(&mut self, path: &DocPath) {
        let branch = self.head.branch.clone();
        self.change_workspace(|workspace| {
            let read = workspace
                .sources_read_in_drafts
                .get_mut(&branch)
                .and_then(|documents| documents.remove(path));
            if let Some(read) = read {
                workspace
                    .seen_sources
                    .entry(path.clone())
                    .or_default()
                    .extend(read);
            }
        });
    }
}
