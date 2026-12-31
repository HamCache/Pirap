mod branches;
mod changes;
mod environments;
mod labels;
mod place;
mod records;
mod saving;
mod secrets_in_drafts;
mod sources;
mod views;

use std::collections::{BTreeMap, BTreeSet};
use std::num::NonZeroUsize;
use std::panic::resume_unwind;
use std::sync::{Arc, Mutex, Weak};
use std::thread;

use pirap_domain::env_file::ImportError;
use pirap_domain::{
    BranchKey, DocKind, DocPath, Document, Draft, Globals, Head, NameError, Redactor, SecretMap,
    SecretSlot, SecretValue, TabMenu, Timestamp, VarName, WorkspaceRoot, WorkspaceState,
};

pub use changes::{ChangedByHook, CommitOutcome, FindingPlace, SecretInCommit, SecretsInCommit};
pub use environments::{Deletion, NewName};
pub use place::{EditPlace, Landed};
pub use records::{HistoryView, HistoryWaiting};
pub use saving::SaveOutcome;
pub use sources::{
    ChosenRow, ExportPreview, ImportGroup, ImportPreview, ImportSummary, SourceProblem, SourceState,
};
pub use views::{
    BranchPanel, Conflict, DocumentSummary, DocumentView, DraftView, Overview, SourceView,
};

use crate::app::AppPorts;
use crate::document_fields::text_fields;
use labels::Labels;
use secrets_in_drafts::{SecretsInDrafts, known_in_a_draft};

use crate::draft_secrets::{
    Restored, put_secrets_back, take_names_back, take_names_out, take_secrets_out,
};
use crate::lock;
use crate::ports::{
    AppStoreError, DiscardedDraft, DocumentStore, DraftSecrets, DraftSummary, ExposedFile,
    ExternalFileError, GitChanges, GitError, GitReader, HistoryError, HistoryStore, KeptDraft,
    LoadedDocument, OpenWorkspace, PrivateValues, SkippedFile, StoreError, WatchError, WatchEvent,
    WatchHandle,
};
use crate::privacy::Privacy;
use crate::secret_finder::SecretFinder;
use crate::settings::SettingsBook;
use crate::tabs;
use crate::variables::{self, EditError, Sheet, VariableEdit};

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SessionError {
    #[error(transparent)]
    Store(#[from] StoreError),
    #[error(transparent)]
    App(#[from] AppStoreError),
    #[error(transparent)]
    Git(#[from] GitError),
    #[error(transparent)]
    History(#[from] HistoryError),
    #[error(transparent)]
    Watch(#[from] WatchError),
    #[error(transparent)]
    ExternalFile(#[from] ExternalFileError),
    #[error(transparent)]
    Import(#[from] ImportError),
    #[error(transparent)]
    Edit(#[from] EditError),
    #[error(transparent)]
    Name(#[from] NameError),
    #[error("{0} is not open")]
    NotOpen(DocPath),
    #[error("there is already an Environment with this name")]
    TitleTaken,
    #[error("the name looks like a secret")]
    NameLooksSecret,
    #[error("there is no value for {0} on this computer")]
    NoValue(VarName),
    #[error("two variables are named {0}")]
    TwoVariablesShareAName(VarName),
    #[error("{0} does not name this source")]
    NoSuchSource(DocPath),
    #[error("the branch changed before this was done")]
    BranchMoved,
    #[error("which values are secret is unknown: {0}")]
    SecretsUnread(#[source] StoreError),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Notice {
    DocumentsChanged(Vec<DocPath>),
    DraftChanged(DocPath),
    DraftConflicts(DocPath),
    DraftHasTextWithoutAPlace(DocPath),
    DraftOfAnotherWindowKept {
        document: DocPath,
        file: String,
    },
    BranchSwitched {
        from: BranchKey,
        to: BranchKey,
        kept_drafts: usize,
        restored_drafts: usize,
    },
    BranchesChanged,
    WorktreeChanged,
    EnvironmentSwitched(Option<DocPath>),
    TabsChanged,
    SourcesChanged,
    HistoryAdded,
    HistoryWaiting(Option<HistoryWaiting>),
    FilesExposed(Vec<ExposedFile>),
    Trouble(SessionError),
}

pub type NoticeSink = Arc<dyn Fn(Notice) + Send + Sync>;

pub struct WorkspaceSession {
    root: WorkspaceRoot,
    documents: Arc<dyn DocumentStore>,
    history: Arc<dyn HistoryStore>,
    git: Arc<dyn GitReader>,
    changes: Arc<dyn GitChanges>,
    app: AppPorts,
    settings: Arc<SettingsBook>,
    notify: NoticeSink,
    disk_work: Mutex<()>,
    git_writes: Mutex<()>,
    state: Mutex<State>,
    watch: Mutex<Option<Box<dyn WatchHandle>>>,
}

struct State {
    head: Head,
    documents: BTreeMap<DocPath, Entry>,
    values_without_a_document: BTreeMap<DocPath, PrivateRead>,
    unlisted: Option<StoreError>,
    secrets_in_drafts: SecretsInDrafts,
    skipped: Vec<SkippedFile>,
    drafts: BTreeMap<DocPath, OpenDraft>,
    drafts_elsewhere: BTreeMap<(BranchKey, DocPath), OpenDraft>,
    drafts_on_disk: BTreeMap<(BranchKey, DocPath), Timestamp>,
    drafts_to_discard: BTreeSet<(BranchKey, DocPath)>,
    kept_drafts_told: BTreeSet<String>,
    labels: Labels,
    workspace: WorkspaceState,
    workspace_is_changed: bool,
    workspace_stays_in_memory: bool,
    finder: Arc<SecretFinder>,
    known_secrets: Option<Arc<Redactor>>,
    secrets_version: u64,
    sources: BTreeMap<DocPath, Vec<SourceView>>,
    history_waiting: Option<HistoryWaiting>,
    exposed: Result<Vec<ExposedFile>, StoreError>,
    last_prune: Option<Timestamp>,
    last_revision: u64,
}

#[derive(Clone)]
enum Entry {
    Ready(Arc<ReadyDocument>),
    Broken(StoreError),
}

type PrivateRead = Result<Arc<PrivateValues>, StoreError>;

struct ReadAgain {
    path: DocPath,
    before: Arc<ReadyDocument>,
    after: Arc<ReadyDocument>,
}

struct LoadedEntry {
    entry: Option<Entry>,
    without_a_document: Option<PrivateRead>,
}

struct ReadyDocument {
    loaded: LoadedDocument,
    secrets_in_plain_text: Vec<SecretValue>,
}

impl ReadyDocument {
    fn new(loaded: LoadedDocument, finder: &SecretFinder) -> Self {
        let mut secrets_in_plain_text = secret_texts(&loaded.document, finder);
        for (name, text) in &loaded.locals {
            let parts = finder.parts(Some(name.as_str()), text);
            secrets_in_plain_text
                .extend(parts.into_iter().map(|part| SecretValue::new(&text[part])));
        }
        let labelled = Sheet::of_the_file(&loaded).labelled_script_values();
        secrets_in_plain_text.extend(labelled.map(|(_, value)| value));
        Self {
            loaded,
            secrets_in_plain_text,
        }
    }

    fn sheet(&self) -> Sheet<'_> {
        Sheet::of_the_file(&self.loaded)
    }
}

fn secret_texts(document: &Document, finder: &SecretFinder) -> Vec<SecretValue> {
    text_fields(document)
        .iter()
        .flat_map(|field| {
            finder
                .parts(field.hint.as_deref(), &field.text)
                .into_iter()
                .map(|part| SecretValue::new(&field.text[part]))
        })
        .collect()
}

#[derive(Clone)]
struct OpenDraft {
    draft: Draft,
    edited: SecretMap,
    without_a_place: SecretMap,
    revision: u64,
    written: u64,
}

impl OpenDraft {
    fn new(
        branch: &BranchKey,
        path: &DocPath,
        ready: Option<&ReadyDocument>,
        now: Timestamp,
    ) -> Result<Self, SessionError> {
        let (document, base) = match ready {
            Some(ready) => (ready.loaded.document.clone(), Some(ready.loaded.hash)),
            None if path.kind() == DocKind::Globals => {
                (Document::Globals(Globals::default()), None)
            }
            None => return Err(SessionError::NotOpen(path.clone())),
        };
        Ok(Self {
            draft: Draft {
                path: path.clone(),
                branch: branch.clone(),
                base,
                changed_at: now,
                typed_over_scripts: BTreeSet::new(),
                document,
            },
            edited: SecretMap::new(),
            without_a_place: SecretMap::new(),
            revision: 0,
            written: 0,
        })
    }

    fn is_written(&self) -> bool {
        self.revision == self.written
    }

    fn edit_variable(
        &mut self,
        ready: Option<&ReadyDocument>,
        change: VariableEdit,
    ) -> Result<(), EditError> {
        variables::edit(
            &mut self.draft.document,
            &mut self.edited,
            &mut self.draft.typed_over_scripts,
            ready.map(|ready| &ready.loaded),
            change,
        )
    }

    fn sheet<'a>(&'a self, ready: Option<&'a ReadyDocument>) -> Sheet<'a> {
        Sheet {
            document: &self.draft.document,
            edited: &self.edited,
            stored: ready.map(|ready| &ready.loaded),
            typed_over_scripts: &self.draft.typed_over_scripts,
        }
    }
}

struct Page {
    open: Option<OpenDraft>,
    ready: Option<Arc<ReadyDocument>>,
}

impl Page {
    fn sheet(&self) -> Option<Sheet<'_>> {
        let ready = self.ready.as_deref();
        match &self.open {
            Some(open) => Some(open.sheet(ready)),
            None => ready.map(ReadyDocument::sheet),
        }
    }
}

struct SecretHolders {
    ready: Vec<Arc<ReadyDocument>>,
    without_a_document: Vec<Arc<PrivateValues>>,
    in_closed_drafts: Vec<Arc<DraftSecrets>>,
    labelled_elsewhere: Vec<SecretValue>,
    drafts: Vec<Page>,
}

impl SecretHolders {
    fn secrets(&self, finder: &SecretFinder) -> Vec<SecretValue> {
        let in_files = self.ready.iter().flat_map(|ready| {
            let labelled = ready.loaded.secrets.values();
            labelled.chain(&ready.secrets_in_plain_text).cloned()
        });
        let in_drafts = self.drafts.iter().flat_map(|page| {
            let open = page.open.iter();
            let kept =
                open.flat_map(|open| open.edited.values().chain(open.without_a_place.values()));
            let sheet = page.sheet().into_iter();
            let read = sheet.flat_map(|sheet| {
                let from_scripts = sheet.labelled_script_values().map(|(_, value)| value);
                from_scripts.chain(secret_texts(sheet.document, finder))
            });
            kept.cloned().chain(read)
        });
        let without_a_document = self.without_a_document.iter().flat_map(|private| {
            let from_scripts = private.locals.iter().flat_map(|(name, text)| {
                if private.secrets.contains_key(&SecretSlot::variable(name)) {
                    return vec![SecretValue::new(text)];
                }
                let parts = finder.parts(Some(name.as_str()), text).into_iter();
                parts.map(|part| SecretValue::new(&text[part])).collect()
            });
            private.secrets.values().cloned().chain(from_scripts)
        });
        in_files
            .chain(in_drafts)
            .chain(without_a_document)
            .chain(self.labelled_elsewhere.iter().cloned())
            .chain((self.in_closed_drafts.iter()).flat_map(|file| known_in_a_draft(file, finder)))
            .collect()
    }
}

struct PrivacySource {
    finder: Arc<SecretFinder>,
    known: Result<Arc<Redactor>, SecretHolders>,
    knows_every_secret: bool,
    version: u64,
}

impl State {
    fn next_revision(&mut self) -> u64 {
        self.last_revision += 1;
        self.last_revision
    }

    fn waiting_elsewhere(&self) -> impl Iterator<Item = (&(BranchKey, DocPath), &OpenDraft)> {
        let elsewhere = self.drafts_elsewhere.iter();
        elsewhere.filter(|(_, open)| !open.is_written())
    }

    fn put_draft(&mut self, open: OpenDraft) {
        let path = open.draft.path.clone();
        self.drafts_to_discard
            .remove(&(self.head.branch.clone(), path.clone()));
        let revision = self.next_revision();
        self.drafts.insert(path, OpenDraft { revision, ..open });
        self.secrets_changed();
    }

    fn change_draft(&mut self, path: &DocPath, change: impl FnOnce(&mut OpenDraft)) {
        if let Some(mut open) = self.drafts.remove(path) {
            change(&mut open);
            self.put_draft(open);
        }
    }

    fn ready(&self, path: &DocPath) -> Option<&Arc<ReadyDocument>> {
        match self.documents.get(path) {
            Some(Entry::Ready(ready)) => Some(ready),
            Some(Entry::Broken(_)) | None => None,
        }
    }

    fn expect_ready(&self, path: &DocPath) -> Result<Arc<ReadyDocument>, SessionError> {
        match self.documents.get(path) {
            Some(Entry::Ready(ready)) => Ok(ready.clone()),
            Some(Entry::Broken(error)) => Err(error.clone().into()),
            None => Err(SessionError::NotOpen(path.clone())),
        }
    }

    fn knows(&self, path: &DocPath) -> bool {
        self.documents.contains_key(path) || self.drafts.contains_key(path)
    }

    fn sheet(&self, path: &DocPath) -> Option<Sheet<'_>> {
        let ready = self.ready(path).map(Arc::as_ref);
        match self.drafts.get(path) {
            Some(open) => Some(open.sheet(ready)),
            None => ready.map(ReadyDocument::sheet),
        }
    }

    fn active_environment(&self) -> Option<&DocPath> {
        let active = self.workspace.active_environment.as_ref();
        active.filter(|path| self.knows(path))
    }

    fn secrets_changed(&mut self) {
        self.known_secrets = None;
        self.secrets_version += 1;
    }

    fn change_workspace(&mut self, change: impl FnOnce(&mut WorkspaceState)) -> bool {
        let before = self.workspace.clone();
        change(&mut self.workspace);
        let is_changed = self.workspace != before;
        self.workspace_is_changed |= is_changed;
        is_changed
    }

    fn page(&self, path: &DocPath) -> Page {
        Page {
            open: self.drafts.get(path).cloned(),
            ready: self.ready(path).cloned(),
        }
    }

    fn privacy_source(&self) -> PrivacySource {
        PrivacySource {
            finder: self.finder.clone(),
            known: self
                .known_secrets
                .clone()
                .ok_or_else(|| self.secret_holders()),
            knows_every_secret: self.unread_secrets().is_none(),
            version: self.secrets_version,
        }
    }

    fn unread_secrets(&self) -> Option<&StoreError> {
        let private = self.values_without_a_document.values();
        let unread = private.filter_map(|read| read.as_ref().err());
        let unlisted = self.unlisted.as_ref().into_iter();
        (unlisted.chain(unread).next()).or_else(|| self.unread_secrets_in_drafts())
    }

    fn put_values_without_a_document(&mut self, path: &DocPath, read: Option<PrivateRead>) {
        if self.values_without_a_document.get(path) == read.as_ref() {
            return;
        }
        match read {
            Some(read) => self.values_without_a_document.insert(path.clone(), read),
            None => self.values_without_a_document.remove(path),
        };
        self.secrets_changed();
    }

    fn secret_holders(&self) -> SecretHolders {
        let ready = self.documents.values().filter_map(|entry| match entry {
            Entry::Ready(ready) => Some(ready.clone()),
            Entry::Broken(_) => None,
        });
        let here = self.drafts.keys().map(|path| self.page(path));
        let elsewhere = self.waiting_elsewhere().map(|((_, path), open)| Page {
            open: Some(open.clone()),
            ready: self.ready(path).cloned(),
        });
        SecretHolders {
            ready: ready.collect(),
            without_a_document: (self.values_without_a_document.values())
                .filter_map(|read| read.clone().ok())
                .collect(),
            in_closed_drafts: self.secrets_in_closed_drafts().cloned().collect(),
            labelled_elsewhere: (self.script_values_labelled_in_closed_drafts())
                .chain(self.script_values_labelled_on_other_branches())
                .map(|(value, _)| value)
                .collect(),
            drafts: here.chain(elsewhere).collect(),
        }
    }

    fn use_finder(&mut self, finder: Arc<SecretFinder>, read_again: Vec<ReadAgain>) {
        self.finder = finder;
        for ReadAgain {
            path,
            before,
            after,
        } in read_again
        {
            if let Some(Entry::Ready(ready)) = self.documents.get_mut(&path)
                && Arc::ptr_eq(ready, &before)
            {
                *ready = after;
            }
        }
        self.secrets_changed();
    }

    fn sources_read_in_draft(&self, branch: &BranchKey, path: &DocPath) -> bool {
        self.workspace
            .sources_read_in_drafts
            .get(branch)
            .is_some_and(|read| read.contains_key(path))
    }

    fn drop_draft(&mut self, path: &DocPath) -> Option<OpenDraft> {
        let branch = self.head.branch.clone();
        let dropped = self.drafts.remove(path)?;
        self.forget_draft(branch, path);
        Some(dropped)
    }

    fn forget_draft(&mut self, branch: BranchKey, path: &DocPath) {
        if self
            .drafts_on_disk
            .contains_key(&(branch.clone(), path.clone()))
        {
            self.drafts_to_discard
                .insert((branch.clone(), path.clone()));
        }
        self.change_workspace(|workspace| {
            let read = &mut workspace.sources_read_in_drafts;
            if let Some(documents) = read.get_mut(&branch) {
                documents.remove(path);
            }
            read.retain(|_, documents| !documents.is_empty());
        });
        self.secrets_changed();
    }
}

const FEWEST_FOR_A_THREAD: usize = 16;

struct LoadedBranch {
    documents: BTreeMap<DocPath, Entry>,
    values_without_a_document: BTreeMap<DocPath, PrivateRead>,
    unlisted: Option<StoreError>,
    secrets_in_drafts: SecretsInDrafts,
    skipped: Vec<SkippedFile>,
    drafts: BTreeMap<DocPath, OpenDraft>,
    drafts_on_disk: BTreeMap<(BranchKey, DocPath), Timestamp>,
}

impl WorkspaceSession {
    pub(crate) fn open(
        app: &AppPorts,
        settings: Arc<SettingsBook>,
        root: &WorkspaceRoot,
        notify: NoticeSink,
    ) -> Result<Arc<Self>, SessionError> {
        let OpenWorkspace {
            root,
            documents,
            history,
            git,
            changes,
            watcher,
        } = app.workspaces.open(root)?;
        let not_secret = app.store.values_that_are_not_secret(&root)?;
        let finder = Arc::new(SecretFinder::new(not_secret));
        let head = git.head()?;
        let workspace = documents.load_state().unwrap_or_default();
        let session = Arc::new(Self {
            root,
            documents,
            history,
            git,
            changes,
            app: app.clone(),
            settings,
            notify,
            disk_work: Mutex::new(()),
            git_writes: Mutex::new(()),
            state: Mutex::new(State {
                head: Head {
                    branch: workspace
                        .branch
                        .clone()
                        .unwrap_or_else(|| head.branch.clone()),
                    commit: head.commit.clone(),
                },
                documents: BTreeMap::new(),
                values_without_a_document: BTreeMap::new(),
                unlisted: None,
                secrets_in_drafts: SecretsInDrafts::default(),
                skipped: Vec::new(),
                drafts: BTreeMap::new(),
                drafts_elsewhere: BTreeMap::new(),
                drafts_on_disk: BTreeMap::new(),
                drafts_to_discard: BTreeSet::new(),
                kept_drafts_told: BTreeSet::new(),
                labels: Labels::default(),
                workspace,
                workspace_is_changed: false,
                workspace_stays_in_memory: false,
                finder,
                known_secrets: None,
                secrets_version: 0,
                sources: BTreeMap::new(),
                history_waiting: None,
                exposed: Ok(Vec::new()),
                last_prune: None,
                last_revision: 0,
            }),
            watch: Mutex::new(None),
        });
        session.work(|notices| {
            let weak: Weak<Self> = Arc::downgrade(&session);
            let sink = move |event: WatchEvent| {
                if let Some(session) = weak.upgrade() {
                    session.on_watch_event(event);
                }
            };
            match watcher.start(Arc::new(sink)) {
                Ok(handle) => *lock(&session.watch) = Some(handle),
                Err(error) => notices.push(Notice::Trouble(error.into())),
            }
            session.load_first_time(head, notices);
            session.prune_when_due(notices);
        });
        Ok(session)
    }

    pub fn root(&self) -> &WorkspaceRoot {
        &self.root
    }

    fn work<T>(&self, task: impl FnOnce(&mut Vec<Notice>) -> T) -> T {
        let mut notices = Vec::new();
        let result = {
            let _one_at_a_time = lock(&self.disk_work);
            task(&mut notices)
        };
        for notice in notices {
            (self.notify)(notice);
        }
        result
    }

    fn state(&self) -> std::sync::MutexGuard<'_, State> {
        lock(&self.state)
    }

    fn privacy(&self) -> Privacy {
        let source = self.state().privacy_source();
        self.privacy_from(source)
    }

    fn privacy_from(&self, source: PrivacySource) -> Privacy {
        let finder = source.finder;
        let known = source.known.unwrap_or_else(|holders| {
            let known = Arc::new(Redactor::new(&holders.secrets(&finder)));
            let mut state = self.state();
            if state.secrets_version == source.version {
                state.known_secrets = Some(known.clone());
            }
            known
        });
        Privacy {
            finder,
            known,
            knows_every_secret: source.knows_every_secret,
        }
    }

    fn tell(&self, notice: Notice) {
        (self.notify)(notice);
    }

    pub fn edit_variable(&self, path: &DocPath, change: VariableEdit) -> Result<(), SessionError> {
        self.edit_draft(path, |open, ready| open.edit_variable(ready, change))?;
        self.tell(Notice::DraftChanged(path.clone()));
        Ok(())
    }

    pub fn edit_document(
        &self,
        path: &DocPath,
        change: impl FnOnce(&mut Document),
    ) -> Result<(), SessionError> {
        self.edit_draft(path, |open, _| {
            change(&mut open.draft.document);
            Ok(())
        })?;
        self.tell(Notice::DraftChanged(path.clone()));
        Ok(())
    }

    fn edit_draft(
        &self,
        path: &DocPath,
        change: impl FnOnce(&mut OpenDraft, Option<&ReadyDocument>) -> Result<(), EditError>,
    ) -> Result<(), SessionError> {
        let now = self.app.clock.now();
        self.state().edit_here(path, now, change)
    }

    pub fn open_tab(&self, menu: TabMenu, path: &DocPath) {
        self.change_tabs(|workspace| tabs::open(workspace, menu, path));
    }

    pub fn close_tab(&self, menu: TabMenu, path: &DocPath) {
        self.change_tabs(|workspace| tabs::close(workspace, menu, path));
    }

    fn change_tabs(&self, change: impl FnOnce(&mut WorkspaceState)) {
        let is_changed = self.state().change_workspace(change);
        if is_changed {
            self.tell(Notice::TabsChanged);
        }
    }

    pub fn flush(&self) -> Result<(), SessionError> {
        self.work(|notices| self.write_what_waits(notices))
    }

    pub fn has_unwritten_drafts(&self) -> bool {
        let state = self.state();
        let is_unwritten = |open: &OpenDraft| !open.is_written();
        state.drafts.values().any(is_unwritten) || state.waiting_elsewhere().next().is_some()
    }

    pub fn close(&self) -> Result<(), SessionError> {
        let written = self.retry_history();
        self.flush().and(written)
    }

    fn write_what_waits(&self, notices: &mut Vec<Notice>) -> Result<(), SessionError> {
        let mut first_error = Ok(());
        let mut told = Vec::new();
        let mut check = |result: Result<(), StoreError>| {
            if let Err(error) = result {
                notices.push(Notice::Trouble(error.clone().into()));
                if first_error.is_ok() {
                    first_error = Err(error.into());
                }
            }
        };
        let (discards, waiting, source) = {
            let mut state = self.state();
            let discards = std::mem::take(&mut state.drafts_to_discard);
            let waiting: Vec<OpenDraft> = state
                .drafts
                .values()
                .filter(|open| !open.is_written())
                .chain(state.waiting_elsewhere().map(|(_, open)| open))
                .cloned()
                .collect();
            let source = (!waiting.is_empty()).then(|| state.privacy_source());
            (discards, waiting, source)
        };
        let mut is_left = false;
        for (branch, path) in discards {
            let discarded = self.documents.discard_draft(&branch, &path);
            let mut state = self.state();
            match &discarded {
                Ok(DiscardedDraft::LeftToAnotherSession) => is_left = true,
                Ok(DiscardedDraft::Removed) => {
                    state.draft_was_removed(&branch, &path);
                    state.drafts_on_disk.remove(&(branch, path));
                }
                Err(StoreError::NewerFormat { .. }) => {}
                Err(_) => {
                    state.drafts_to_discard.insert((branch, path));
                }
            }
            drop(state);
            check(discarded.map(|_| ()));
        }
        if is_left {
            self.reload_secrets_in_drafts();
        }
        if let Some(source) = source {
            let privacy = self.privacy_from(source);
            for open in waiting {
                let kept = self.write_draft(&open, &privacy);
                if let Ok(Some(kept)) = &kept {
                    told.extend(self.tell_of_a_kept_draft(&open.draft.path, kept));
                }
                check(kept.map(|_| ()));
            }
        }
        check(self.write_labels(&mut told));
        let workspace = {
            let mut state = self.state();
            let branch = Some(state.head.branch.clone());
            state.change_workspace(|workspace| workspace.branch = branch);
            let is_changed = std::mem::take(&mut state.workspace_is_changed);
            let is_written = is_changed && !state.workspace_stays_in_memory;
            is_written.then(|| state.workspace.clone())
        };
        if let Some(workspace) = workspace {
            match self.documents.save_state(&workspace) {
                Ok(()) => {}
                Err(error @ StoreError::NewerFormat { .. }) => {
                    self.state().workspace_stays_in_memory = true;
                    notices.push(Notice::Trouble(error.into()));
                }
                Err(error) => {
                    self.state().workspace_is_changed = true;
                    check(Err(error));
                }
            }
        }
        notices.extend(told);
        first_error
    }

    fn tell_of_a_kept_draft(&self, document: &DocPath, kept: &KeptDraft) -> Option<Notice> {
        self.reload_secrets_in_drafts();
        let is_new = self.state().kept_drafts_told.insert(kept.file.clone());
        is_new.then(|| Notice::DraftOfAnotherWindowKept {
            document: document.clone(),
            file: kept.file.clone(),
        })
    }

    fn write_draft(
        &self,
        open: &OpenDraft,
        privacy: &Privacy,
    ) -> Result<Option<KeptDraft>, StoreError> {
        let (document, mut secrets) = take_secrets_out(&open.draft.document, &open.edited, privacy);
        secrets.extend(open.without_a_place.clone());
        let typed_over_scripts =
            take_names_out(&open.draft.typed_over_scripts, &mut secrets, privacy);
        let draft = Draft {
            document,
            typed_over_scripts,
            ..open.draft.clone()
        };
        let kept = self.documents.save_draft(&draft, &secrets)?;
        let key = (draft.branch, draft.path);
        let mut state = self.state();
        state.drafts_on_disk.insert(key.clone(), draft.changed_at);
        state.draft_was_written(&key.0, &key.1, secrets);
        let current = if state.head.branch == key.0 {
            state.drafts.get_mut(&key.1)
        } else {
            state.drafts_elsewhere.get_mut(&key)
        };
        match current {
            Some(current) => current.written = open.revision,
            None => {
                state.drafts_to_discard.insert(key);
            }
        }
        Ok(kept)
    }

    fn load_branch(&self, branch: &BranchKey, notices: &mut Vec<Notice>) -> LoadedBranch {
        let finder = self.state().finder.clone();
        let mut trouble = |error: StoreError| notices.push(Notice::Trouble(error.into()));
        let listed = self.documents.list();
        let unlisted = listed.as_ref().err().cloned();
        let listing = listed.unwrap_or_else(|error| {
            trouble(error);
            Default::default()
        });
        let mut documents = BTreeMap::new();
        let mut values_without_a_document = BTreeMap::new();
        let paths = [listing.documents, listing.without_yaml].concat();
        for (path, loaded) in self.load_entries(&paths, &finder) {
            if let Some(entry) = loaded.entry {
                documents.insert(path.clone(), entry);
            }
            if let Some(read) = loaded.without_a_document {
                values_without_a_document.insert(path.clone(), read);
            }
        }
        let summaries = self.documents.list_drafts().unwrap_or_else(|error| {
            trouble(error);
            Vec::new()
        });
        let mut drafts = BTreeMap::new();
        let mut not_placed = Vec::new();
        let is_newer_in_memory = {
            let state = self.state();
            let waiting = state.waiting_elsewhere().map(|(key, _)| key);
            waiting
                .chain(&state.drafts_to_discard)
                .cloned()
                .collect::<BTreeSet<_>>()
        };
        for DraftSummary { path, .. } in summaries.iter().filter(|draft| draft.branch == *branch) {
            if is_newer_in_memory.contains(&(branch.clone(), path.clone())) {
                continue;
            }
            match self.documents.load_draft(branch, path) {
                Ok(Some(mut loaded)) => {
                    let hidden_names = take_names_back(&mut loaded.secrets);
                    loaded.draft.typed_over_scripts.extend(hidden_names);
                    let Restored {
                        document,
                        edited,
                        without_a_place,
                    } = put_secrets_back(&loaded.draft.document, loaded.secrets);
                    if !without_a_place.is_empty() {
                        not_placed.push(path.clone());
                    }
                    let draft = Draft {
                        document,
                        ..loaded.draft
                    };
                    let open = OpenDraft {
                        draft,
                        edited,
                        without_a_place,
                        revision: 0,
                        written: 0,
                    };
                    drafts.insert(path.clone(), open);
                }
                Ok(None) => {}
                Err(error) => trouble(error),
            }
        }
        notices.extend(
            not_placed
                .into_iter()
                .map(Notice::DraftHasTextWithoutAPlace),
        );
        LoadedBranch {
            documents,
            values_without_a_document,
            unlisted,
            secrets_in_drafts: SecretsInDrafts::read(self.documents.list_draft_secrets()),
            skipped: listing.skipped,
            drafts,
            drafts_on_disk: summaries
                .into_iter()
                .map(|draft| ((draft.branch, draft.path), draft.changed_at))
                .collect(),
        }
    }

    fn load_entries<'a>(
        &self,
        paths: &'a [DocPath],
        finder: &SecretFinder,
    ) -> Vec<(&'a DocPath, LoadedEntry)> {
        let load_all = |paths: &'a [DocPath]| -> Vec<_> {
            let load = |path| (path, self.load_entry(path, finder));
            paths.iter().map(load).collect()
        };
        let threads = thread::available_parallelism().map_or(1, NonZeroUsize::get);
        let share = paths.len().div_ceil(threads).max(FEWEST_FOR_A_THREAD);
        if paths.len() <= share {
            return load_all(paths);
        }
        thread::scope(|scope| {
            let started: Vec<_> = paths
                .chunks(share)
                .map(|paths| scope.spawn(move || load_all(paths)))
                .collect();
            started
                .into_iter()
                .flat_map(|thread| thread.join().unwrap_or_else(|panic| resume_unwind(panic)))
                .collect()
        })
    }

    fn load_entry(&self, path: &DocPath, finder: &SecretFinder) -> LoadedEntry {
        let entry = self.load_document(path, finder);
        let without_a_document = match entry {
            Some(Entry::Ready(_)) => None,
            Some(Entry::Broken(_)) | None => self.load_values_without_a_document(path),
        };
        LoadedEntry {
            entry,
            without_a_document,
        }
    }

    fn load_values_without_a_document(&self, path: &DocPath) -> Option<PrivateRead> {
        let read = self.documents.load_private_values(path).map(Arc::new);
        let is_empty = read
            .as_ref()
            .is_ok_and(|private| **private == PrivateValues::default());
        (!is_empty).then_some(read)
    }

    fn load_document(&self, path: &DocPath, finder: &SecretFinder) -> Option<Entry> {
        if !Document::is_supported(path.kind()) {
            return Some(Entry::Broken(StoreError::UnsupportedKind(path.kind())));
        }
        match self.documents.load(path) {
            Ok(loaded) => Some(Entry::Ready(Arc::new(ReadyDocument::new(loaded, finder)))),
            Err(StoreError::NotFound(_)) => None,
            Err(error) => Some(Entry::Broken(error)),
        }
    }
}

impl State {
    fn edit_here(
        &mut self,
        path: &DocPath,
        now: Timestamp,
        change: impl FnOnce(&mut OpenDraft, Option<&ReadyDocument>) -> Result<(), EditError>,
    ) -> Result<(), SessionError> {
        let ready = self.ready(path).cloned();
        let mut open = match self.drafts.get(path) {
            Some(open) => open.clone(),
            None => {
                if let Some(Entry::Broken(error)) = self.documents.get(path) {
                    return Err(error.clone().into());
                }
                OpenDraft::new(&self.head.branch, path, ready.as_deref(), now)?
            }
        };
        change(&mut open, ready.as_deref())?;
        if self.is_the_file(&open, ready.as_deref()) {
            self.drop_draft(path);
        } else {
            open.draft.changed_at = now;
            self.put_draft(open);
        }
        Ok(())
    }

    fn is_the_file(&self, open: &OpenDraft, ready: Option<&ReadyDocument>) -> bool {
        open.without_a_place.is_empty()
            && open.sheet(ready).is_the_same_as_the_file()
            && !(open.draft).conflicts_with(ready.map(|ready| &ready.loaded.hash))
            && !self.sources_read_in_draft(&open.draft.branch, &open.draft.path)
    }
}
