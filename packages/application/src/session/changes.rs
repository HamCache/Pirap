use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;
use std::sync::{Arc, MutexGuard, TryLockError};

use pirap_domain::{
    BranchKey, BranchName, ChangeSide, Changes, CommitId, DocPath, Document, FileDiff, Globals,
    IndexId, RawText, RedactedText, SecretMap, WorkspacePath,
};

use super::{Notice, WorkspaceSession};
use crate::document_fields::{FieldPlace, text_fields};
use crate::ports::{
    ChangesError, CommitContent, CommitSource, CommittedFile, FileContent, GitError, PrivateFile,
    StopSwitch,
};
use crate::save_guard::{LabelledSecrets, SaveGuard, SecretHolder};
use crate::secret_finder::SecretFinder;
use crate::variables::{NO_NAMES, Sheet};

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

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SecretInMessage {
    pub line: usize,
    pub copy_of: Option<SecretHolder>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SecretsInCommit {
    pub in_message: Vec<SecretInMessage>,
    pub found: Vec<SecretInCommit>,
    pub too_large_to_search: Vec<WorkspacePath>,
}

impl SecretsInCommit {
    pub fn is_empty(&self) -> bool {
        self.in_message.is_empty() && self.found.is_empty() && self.too_large_to_search.is_empty()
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
        let in_fields = document
            .as_ref()
            .map(|document| self.in_fields(document, document_before))
            .unwrap_or_default();
        let text = FileText::of(text.expose(), document.as_deref());
        let in_lines = self.in_lines(&text, text_before, &in_fields);
        let found = in_fields.into_iter().chain(in_lines);
        let found = found.map(|(place, copy_of)| SecretInCommit {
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

    fn in_message(&self, message: &str) -> Vec<SecretInMessage> {
        let found = self.in_lines(&FileText::of(message, None), "", &Found::new());
        found
            .into_iter()
            .filter_map(|(place, copy_of)| match place {
                FindingPlace::Line(line) => Some(SecretInMessage { line, copy_of }),
                FindingPlace::Field { .. } => None,
            })
            .collect()
    }

    fn in_lines(&self, text: &FileText<'_>, before: &str, in_fields: &Found) -> Found {
        let mut found = BTreeMap::new();
        if !text.is_binary() {
            for line in self.guessed_lines(text, before) {
                found.insert(line, None);
            }
        }
        let has_told_the_copy = in_fields.iter().any(|(_, copy_of)| copy_of.is_some());
        for (line, copy_of) in self.labelled.lines_with_a_copy(text.whole, before) {
            let is_in_a_comment = || {
                let comment = text.comment_in(line - 1);
                !(self.labelled.lines_with_a_copy(comment, "")).is_empty()
            };
            if !has_told_the_copy || !text.is_the_line_of_a_field(line - 1) || is_in_a_comment() {
                found.insert(line, copy_of);
            }
        }
        let place = |(line, copy_of)| (FindingPlace::Line(line), copy_of);
        found.into_iter().map(place).collect()
    }

    fn guessed_lines(&self, text: &FileText<'_>, before: &str) -> BTreeSet<usize> {
        let known: BTreeSet<&str> = before.lines().collect();
        let parts = self.finder.parts_in_a_file(text.whole);
        parts
            .into_iter()
            .filter(|part| !text.is_judged_as_a_field(part))
            .filter_map(|part| {
                let mut lines = text.line_at(part.start)..=text.line_at(part.end.max(1) - 1);
                lines.find(|line| !known.contains(text.line(*line)))
            })
            .map(|line| line + 1)
            .collect()
    }
}

struct FileText<'a> {
    whole: &'a str,
    starts: Vec<usize>,
    in_fields: Option<String>,
}

impl<'a> FileText<'a> {
    const FAR_ENOUGH_TO_KNOW_A_BINARY: usize = 8_000;
    const MOST_BYTES_TO_COMPARE_WITH_FIELDS: usize = 256 * 1024;

    fn of(whole: &'a str, document: Option<&Document>) -> Self {
        let line_ends = whole.match_indices('\n').map(|(end, _)| end + 1);
        let is_short = whole.len() <= Self::MOST_BYTES_TO_COMPARE_WITH_FIELDS;
        let in_fields = document.filter(|_| is_short).map(|document| {
            let fields = text_fields(document).into_iter();
            let fields: Vec<String> = fields.map(|field| squeezed(&field.text)).collect();
            fields.join("\n")
        });
        Self {
            whole,
            starts: std::iter::once(0).chain(line_ends).collect(),
            in_fields,
        }
    }

    fn is_binary(&self) -> bool {
        let bytes = self.whole.bytes().take(Self::FAR_ENOUGH_TO_KNOW_A_BINARY);
        bytes.into_iter().any(|byte| byte == 0)
    }

    fn line_at(&self, place: usize) -> usize {
        self.starts.partition_point(|start| *start <= place) - 1
    }

    fn line(&self, number: usize) -> &'a str {
        let start = self.starts.get(number).copied();
        let rest = &self.whole[start.unwrap_or(self.whole.len())..];
        rest.lines().next().unwrap_or_default()
    }

    fn comment_in(&self, number: usize) -> &'a str {
        let line = self.line(number);
        &line[start_of_a_comment(line).unwrap_or(line.len())..]
    }

    fn is_the_line_of_a_field(&self, number: usize) -> bool {
        let line = self.line(number);
        let content = &line[..start_of_a_comment(line).unwrap_or(line.len())];
        let content = content.trim().trim_start_matches("- ");
        let value = content.split_once(": ").map_or(content, |(_, value)| value);
        let value = value.trim().trim_matches(['"', '\'']);
        let in_fields = self.in_fields.as_deref().unwrap_or_default();
        in_fields.contains(&squeezed(value))
    }

    fn is_judged_as_a_field(&self, part: &Range<usize>) -> bool {
        let Some(in_fields) = &self.in_fields else {
            return false;
        };
        let number = self.line_at(part.start);
        let line = self.line(number);
        let is_in_a_comment = start_of_a_comment(line)
            .is_some_and(|comment| self.starts[number] + comment <= part.start);
        let looked_for = if is_in_a_comment {
            line
        } else {
            &self.whole[part.clone()]
        };
        in_fields.contains(&squeezed(looked_for))
    }
}

fn squeezed(text: &str) -> String {
    text.chars()
        .filter(|character| !character.is_whitespace() && *character != '\\')
        .collect()
}

fn start_of_a_comment(line: &str) -> Option<usize> {
    let mut quote = None;
    let mut before = ' ';
    for (at, character) in line.char_indices() {
        match quote {
            Some(open) if character == open => quote = None,
            Some(_) => {}
            None if character == '#' && before.is_whitespace() => return Some(at),
            None if matches!(character, '"' | '\'') && " [{,:-".contains(before) => {
                quote = Some(character);
            }
            None => {}
        }
        before = character;
    }
    None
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

    pub fn init_git(&self, stop: &StopSwitch) -> Result<(), ChangesError> {
        let _alone = self.write_to_git()?;
        self.write_the_drafts()?;
        let made = self.changes.init(stop);
        self.follow_our_git();
        made.map_err(|error| self.masked(error))
    }

    pub fn switch_to(&self, branch: &BranchName, stop: &StopSwitch) -> Result<(), ChangesError> {
        let _alone = self.write_to_git()?;
        let switched = self.work_while_git_switches(|notices| {
            let written = self.alone_on_the_disk(|| self.write_what_waits(notices));
            if written.is_err() && self.has_unwritten_drafts() {
                return Err(ChangesError::DraftsUnwritten);
            }
            let switched = self.changes.switch(branch, stop);
            self.alone_on_the_disk(|| self.follow_git(notices));
            notices.push(Notice::WorktreeChanged);
            switched
        });
        switched.map_err(|error| self.masked(error))
    }

    fn write_the_drafts(&self) -> Result<(), ChangesError> {
        let _ = self.flush();
        if self.has_unwritten_drafts() {
            Err(ChangesError::DraftsUnwritten)
        } else {
            Ok(())
        }
    }

    fn follow_our_git(&self) {
        self.work(|notices| {
            self.follow_git(notices);
            notices.push(Notice::WorktreeChanged);
        });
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
        let in_message = search.in_message(message);
        for _ in 0..Self::MOST_CHECKS {
            let (content, mut secrets) = self.search_in(&CommitSource::Index, &search)?;
            secrets.in_message.clone_from(&in_message);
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
            let asked_about = index.with(message);
            if !secrets.is_empty() && confirmed != Some(&asked_about) {
                return Ok(CommitOutcome::NeedsAnswer {
                    index: asked_about,
                    secrets,
                });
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
            let only_the_index = made.index_is_behind.then(|| ChangedByHook {
                secrets: Some(SecretsInCommit::default()),
                private: Vec::new(),
                index_is_behind: true,
            });
            let changed_by_hook = changed_by_hook.or(only_the_index);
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
        let privacy = self.privacy();
        error.map_output(|output| {
            if privacy.knows_every_secret {
                privacy.known.redact_raw(output)
            } else {
                RedactedText::hidden()
            }
        })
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
                typed_over_scripts: &NO_NAMES,
                scripts_wrote_last: &NO_NAMES,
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
