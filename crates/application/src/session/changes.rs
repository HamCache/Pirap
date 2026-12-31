use std::collections::BTreeSet;
use std::sync::{Arc, MutexGuard, TryLockError};

use pirap_domain::{
    BranchKey, ChangeSide, Changes, CommitId, DocPath, Document, FileDiff, Globals, IndexId,
    RawText, SecretMap, WorkspacePath,
};

use super::{Notice, WorkspaceSession};
use crate::document_fields::FieldPlace;
use crate::ports::{
    ChangesError, CommitContent, CommitSource, CommittedFile, FileContent, GitError, PrivateFile,
    StopSwitch,
};
use crate::save_guard::{LabelledSecrets, SaveGuard, SecretHolder};
use crate::secret_finder::SecretFinder;
use crate::variables::{NOTHING_TYPED_OVER, Sheet};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FindingPlace {
    Field { place: FieldPlace, line: usize },
    Line(usize),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SecretInCommit {
    pub file: WorkspacePath,
    pub place: FindingPlace,
    pub copy_of: Option<SecretHolder>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SecretsInCommit {
    pub found: Vec<SecretInCommit>,
    pub too_large_to_search: Vec<WorkspacePath>,
}

impl SecretsInCommit {
    pub fn is_empty(&self) -> bool {
        self.found.is_empty() && self.too_large_to_search.is_empty()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChangedByHook {
    pub secrets: Option<SecretsInCommit>,
    pub private: Vec<PrivateFile>,
    pub index_is_behind: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[must_use]
pub enum CommitOutcome {
    Committed {
        commit: CommitId,
        files: usize,
        changed_by_hook: Option<ChangedByHook>,
    },
    NeedsAnswer {
        index: IndexId,
        secrets: SecretsInCommit,
    },
}

fn is_the_same_branch(a: &BranchKey, b: &BranchKey) -> bool {
    match (a, b) {
        (BranchKey::Detached(_), BranchKey::Detached(_)) => true,
        _ => a == b,
    }
}

struct Search {
    finder: Arc<SecretFinder>,
    labelled: LabelledSecrets,
}

type Found = Vec<(FindingPlace, Option<SecretHolder>)>;

impl Search {
    fn look_at(&self, file: CommittedFile, into: &mut SecretsInCommit) {
        let CommittedFile { path, now, before } = file;
        let (text, document) = match now {
            FileContent::Nothing => return,
            FileContent::TooLarge => {
                into.too_large_to_search.push(path);
                return;
            }
            FileContent::Text { text, document } => (text, document),
        };
        let (text_before, document_before) = match &before {
            FileContent::Text { text, document } => (text.expose(), document.as_deref()),
            FileContent::Nothing | FileContent::TooLarge => ("", None),
        };
        let mut found = match &document {
            Some(document) => self.in_fields(document, document_before),
            None if path.document().is_some() => self.in_broken_yaml(text.expose(), text_before),
            None => Vec::new(),
        };
        if found.iter().all(|(_, copy_of)| copy_of.is_none()) {
            for (line, copy_of) in self.labelled.lines_with_a_copy(text.expose(), text_before) {
                let place = FindingPlace::Line(line);
                found.retain(|(known, _)| *known != place);
                found.push((place, copy_of));
            }
        }
        let found = found.into_iter().map(|(place, copy_of)| SecretInCommit {
            file: path.clone(),
            place,
            copy_of,
        });
        into.found.extend(found);
    }

    fn in_fields(&self, now: &Document, before: Option<&Document>) -> Found {
        let guard = SaveGuard::new(&self.finder).with_labelled(&self.labelled);
        let known: BTreeSet<_> = before
            .into_iter()
            .flat_map(|before| guard.inspect(before))
            .map(|finding| finding.id)
            .collect();
        guard
            .inspect(now)
            .into_iter()
            .filter(|finding| !known.contains(&finding.id))
            .map(|finding| {
                let place = FindingPlace::Field {
                    place: finding.place,
                    line: finding.line,
                };
                (place, finding.copy_of)
            })
            .collect()
    }

    fn in_broken_yaml(&self, text: &str, before: &str) -> Found {
        let known: BTreeSet<&str> = before.lines().collect();
        let lines = text.lines().enumerate();
        lines
            .filter(|(_, line)| !known.contains(line) && self.finder.looks_secret(None, line))
            .map(|(index, _)| (FindingPlace::Line(index + 1), None))
            .collect()
    }
}

impl WorkspaceSession {
    const MOST_CHECKS: usize = 3;

    pub fn changes(&self) -> Result<Option<Changes>, GitError> {
        self.changes.read()
    }

    pub fn diff(&self, file: &WorkspacePath, side: ChangeSide) -> Result<FileDiff, GitError> {
        self.changes.diff(file, side)
    }

    pub fn stage(&self, files: &[WorkspacePath], stop: &StopSwitch) -> Result<(), ChangesError> {
        let _alone = self.write_to_git()?;
        let staged = self.changes.stage(files, stop);
        self.tell(Notice::WorktreeChanged);
        staged.map_err(|error| self.masked(error))
    }

    pub fn unstage(&self, files: &[WorkspacePath], stop: &StopSwitch) -> Result<(), ChangesError> {
        let _alone = self.write_to_git()?;
        let unstaged = self.changes.unstage(files, stop);
        self.tell(Notice::WorktreeChanged);
        unstaged.map_err(|error| self.masked(error))
    }

    pub fn commit(
        &self,
        message: &str,
        confirmed: Option<&IndexId>,
        stop: &StopSwitch,
    ) -> Result<CommitOutcome, ChangesError> {
        if message.trim().is_empty() {
            return Err(ChangesError::EmptyMessage);
        }
        let _alone = self.write_to_git()?;
        let branch = self.git.head()?.branch;
        let search = self.search_for_secrets()?;
        for _ in 0..Self::MOST_CHECKS {
            let (content, secrets) = self.search_in(&CommitSource::Index, &search)?;
            if let Some(operation) = content.operation {
                return Err(ChangesError::OperationInProgress(operation));
            }
            if !content.private.is_empty() {
                return Err(ChangesError::PrivateFiles(content.private));
            }
            if content.files == 0 {
                return Err(ChangesError::NothingStaged);
            }
            let index = content.index;
            if !secrets.is_empty() && confirmed != Some(&index) {
                return Ok(CommitOutcome::NeedsAnswer { index, secrets });
            }
            self.a_commit_starts();
            let made = self.changes.commit(message, &index, stop);
            self.a_commit_ended();
            if matches!(made, Err(ChangesError::IndexMoved)) {
                if !is_the_same_branch(&branch, &self.git.head()?.branch) {
                    break;
                }
                continue;
            }
            self.tell(Notice::WorktreeChanged);
            let made = made.map_err(|error| self.masked(error))?;
            let mut files = content.files;
            let changed_by_hook = (!made.is_the_checked_index).then(|| {
                let source = CommitSource::Commit(made.id.clone());
                let searched = self.search_in(&source, &search).ok();
                let (private, secrets) = searched.map_or_else(Default::default, |found| {
                    files = found.0.files;
                    (found.0.private, Some(found.1))
                });
                ChangedByHook {
                    secrets,
                    private,
                    index_is_behind: made.index_is_behind,
                }
            });
            return Ok(CommitOutcome::Committed {
                commit: made.id,
                files,
                changed_by_hook,
            });
        }
        Err(ChangesError::IndexMoved)
    }

    fn write_to_git(&self) -> Result<MutexGuard<'_, ()>, ChangesError> {
        match self.git_writes.try_lock() {
            Ok(alone) => Ok(alone),
            Err(TryLockError::Poisoned(alone)) => Ok(alone.into_inner()),
            Err(TryLockError::WouldBlock) => Err(ChangesError::Busy),
        }
    }

    fn masked(&self, error: ChangesError<RawText>) -> ChangesError {
        error.map_output(|output| self.privacy().known.redact_raw(output))
    }

    fn search_for_secrets(&self) -> Result<Search, ChangesError> {
        self.work(|notices| {
            self.reload_unread_secrets(notices);
            if let Some(error) = self.state().unread_secrets() {
                return Err(ChangesError::SecretsUnread(error.clone()));
            }
            let globals = DocPath::globals();
            let ready = self.state().ready(&globals).cloned();
            let (nothing, no_globals) = (SecretMap::new(), Document::Globals(Globals::default()));
            let empty = Sheet {
                document: &no_globals,
                edited: &nothing,
                stored: None,
                typed_over_scripts: &NOTHING_TYPED_OVER,
            };
            let sheet = ready.as_ref().map_or(empty, |ready| ready.sheet());
            let labelled = self.labelled_secrets(&globals, sheet);
            let finder = self.state().finder.clone();
            Ok(Search { finder, labelled })
        })
    }

    fn search_in(
        &self,
        source: &CommitSource,
        search: &Search,
    ) -> Result<(CommitContent, SecretsInCommit), ChangesError> {
        let mut secrets = SecretsInCommit::default();
        let content = self
            .changes
            .read_content(source, &mut |file| search.look_at(file, &mut secrets))
            .map_err(|error| self.masked(error))?;
        Ok((content, secrets))
    }
}
