mod around_request;
mod branches;
mod changes;
mod consent;
mod cookies;
mod dev_log;
mod environments;
mod following;
mod graphql_schema;
mod group_settings;
mod header_sets;
mod labels;
mod one_variable;
mod packages;
mod place;
mod pressed;
mod records;
mod reopened;
mod request_menu;
mod requests;
mod saving;
mod scripts;
mod search;
mod secret_sources;
mod secrets_in_drafts;
mod sending;
mod sent_bodies;
mod sources;
mod tokens;
mod tree;
mod under_way;
mod variable_card;
mod variables_as_text;
mod vault;
mod views;
mod visualizer;

use std::collections::{BTreeMap, BTreeSet};
use std::num::NonZeroUsize;
use std::panic::resume_unwind;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, TryLockError, Weak};
use std::thread;

use pirap_domain::env_file::ImportError;
use pirap_domain::{
    BranchKey, Cookies, DocKind, DocPath, Document, Draft, Globals, Head, NameError, Redactor,
    SecretMap, SecretSlot, SecretValue, TabMenu, Timestamp, VarName, WorkspaceRoot, WorkspaceState,
};

pub use around_request::{AroundRequest, AuthAbove, ScriptsAbove, UnreadyFile, attached_to};
pub use changes::{
    ChangedByHook, CommitOutcome, FindingPlace, SecretInCommit, SecretInMessage, SecretsInCommit,
};
pub use cookies::{
    CookieForm, CookieFormError, CookieGroup, CookieList, CookiePlace, CookieScope, DeletedCookies,
};
pub use dev_log::{
    ConsoleFilter, ConsoleRow, FoundRows, FoundUpTo, MOST_CONSOLE_ROWS, MOST_NETWORK_ROWS,
    NetworkFilter, NetworkRow, RequestOrigin, RequestState, Wake,
};
pub use environments::{Deletion, NewName};
pub use graphql_schema::{LoadedSchema, SchemaProblem};
pub use group_settings::{
    AroundGroup, CertificatePart, GoneRow, GroupCounts, HeaderAbove, NewRequestPresets, Preset,
    ProxyAbove, RowFiles, SecretOfACollection, SecretPlace,
};
pub use header_sets::HeaderSetAt;
pub use one_variable::{VariableSaved, VariableUndo, VariableUndone, WhyAsk};
pub use place::{EditPlace, Landed};
pub use records::{HistoryView, HistoryWaiting};
pub use reopened::{KeptOfTheBody, Reopened};
pub use request_menu::{RequestItem, RequestMenu};
pub use requests::{FieldState, SecretFieldView};
pub use saving::{MoveOutcome, SaveOutcome};
pub use search::{Found, FoundKind};
pub use sources::{
    ChosenRow, ExportPreview, ImportGroup, ImportPreview, ImportSummary, SourceProblem, SourceState,
};
pub use tokens::TokenView;
pub use tree::{
    CarriedVariable, ExampleWords, InheritedAuth, MovePreview, MoveUndo, Moved, MovedItem, Place,
    Step, TreeDeletion, TreeError, TreeItem, TreeKind,
};
pub use variable_card::{
    CardSlot, DraftBeside, ShownValue, Standing, ValueHolder, ValueInUse, VariableCard,
};
pub use variables_as_text::VariablesText;
pub use views::{
    BranchPanel, Conflict, DocumentSummary, DocumentView, DraftView, Overview, SourceView,
};
pub use visualizer::{HostQuestion, PageAccess, PageAnswerError, PageResource};

use crate::app::AppPorts;
use crate::document_fields::text_fields;
use cookies::CookieValues;
use following::Followed;
use graphql_schema::Schemas;
use labels::Labels;
use secret_sources::{SecretSources, secret_script_values};
use secrets_in_drafts::SecretsInDrafts;
use tokens::Logins;
use vault::VaultSeen;

use crate::draft_secrets::{
    NameList, Restored, put_secrets_back, take_names_back, take_names_out, take_secrets_out,
};
use crate::lock;
use crate::ports::{
    AppStoreError, DiscardedDraft, DocumentStore, DraftSummary, ExposedFile, ExternalFileError,
    GitChanges, GitError, GitReader, HistoryError, HistoryStore, KeptDraft, LoadedDocument,
    OpenWorkspace, PrivateValues, SkippedFile, StoreError, VaultValues, WatchError, WatchEvent,
    WatchHandle,
};
use crate::privacy::{Privacy, SecretNames};
use crate::secret_fields::{LeftWithAuth, change_apart, typed_in};
use crate::secret_finder::SecretFinder;
use crate::settings::SettingsBook;
use crate::tabs;
use crate::turns::{Taken, Turns};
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
    #[error("this name is taken")]
    TitleTaken,
    #[error("the name looks like a secret")]
    NameLooksSecret,
    #[error("there is no value for {0} on this computer")]
    NoValue(VarName),
    #[error("this document has no secret field {0}")]
    NoSuchField(SecretSlot),
    #[error("two variables are named {0}")]
    TwoVariablesShareAName(VarName),
    #[error("{0} does not name this source")]
    NoSuchSource(DocPath),
    #[error("the branch changed before this was done")]
    BranchMoved,
    #[error("which values are secret is unknown: {0}")]
    SecretsUnread(#[source] StoreError),
    #[error("a header set needs a name")]
    HeaderSetNameEmpty,
    #[error("another header set has this name")]
    HeaderSetNameTaken,
    #[error("there is no header set of this name")]
    NoSuchHeaderSet,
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
    DraftFromBeforeGitKept {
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
    BranchFollowed(BranchKey),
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
    turns: Arc<Turns>,
    folder: PathBuf,
    notify: NoticeSink,
    disk_work: Mutex<()>,
    pressed: pressed::Pressed,
    logins: Logins,
    schemas: Schemas,
    search_index: search::SearchIndex,
    git_writes: Mutex<()>,
    dev_log: dev_log::DevLog,
    sends_under_way: under_way::SendsUnderWay,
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
    left_with_auth: BTreeMap<(BranchKey, DocPath), LeftWithAuth>,
    followed: Followed,
    kept_drafts_told: BTreeSet<String>,
    labels: Labels,
    workspace: WorkspaceState,
    workspace_is_changed: bool,
    workspace_stays_in_memory: bool,
    cookies: Result<Cookies, StoreError>,
    cookies_seen: CookieValues,
    vault: Result<VaultValues, StoreError>,
    vault_seen: VaultSeen,
    cookies_deleted: Vec<cookies::DeletedSet>,
    finder: Arc<SecretFinder>,
    known_secrets: Option<KnownSecrets>,
    secrets_version: u64,
    sources: BTreeMap<DocPath, Vec<SourceView>>,
    history_waiting: Option<HistoryWaiting>,
    exposed: Result<Vec<ExposedFile>, StoreError>,
    last_prune: Option<Timestamp>,
    last_revision: u64,
    kept_tree: tree::KeptTree,
    moves: tree::Moves,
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
        let from_scripts = secret_script_values(&loaded.locals, &loaded.secrets, finder);
        secrets_in_plain_text.extend(from_scripts);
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
    let fields = text_fields(document);
    let guessed = fields.iter().flat_map(|field| {
        finder
            .parts(field.hint.as_deref(), &field.text)
            .into_iter()
            .map(|part| SecretValue::new(&field.text[part]))
    });
    guessed.chain(typed_in(document).into_values()).collect()
}

#[derive(Clone)]
struct OpenDraft {
    draft: Draft,
    edited: SecretMap,
    without_a_place: SecretMap,
    left_with_auth: LeftWithAuth,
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
                scripts_wrote_last: BTreeSet::new(),
                document,
            },
            edited: SecretMap::new(),
            without_a_place: SecretMap::new(),
            left_with_auth: LeftWithAuth::default(),
            revision: 0,
            written: 0,
        })
    }

    fn for_the_disk(&self, privacy: &Privacy) -> (Draft, SecretMap) {
        let (document, mut secrets) = take_secrets_out(&self.draft.document, &self.edited, privacy);
        secrets.extend(self.without_a_place.clone());
        let mut without_secrets = |kind, names| take_names_out(kind, names, &mut secrets, privacy);
        let typed_over_scripts =
            without_secrets(NameList::TypedOverScripts, &self.draft.typed_over_scripts);
        let scripts_wrote_last =
            without_secrets(NameList::ScriptsWroteLast, &self.draft.scripts_wrote_last);
        let draft = Draft {
            document,
            typed_over_scripts,
            scripts_wrote_last,
            ..self.draft.clone()
        };
        (draft, secrets)
    }

    fn says_the_same_as(&self, other: &Self) -> bool {
        self.draft.base == other.draft.base
            && self.draft.document == other.draft.document
            && self.draft.typed_over_scripts == other.draft.typed_over_scripts
            && self.draft.scripts_wrote_last == other.draft.scripts_wrote_last
            && self.edited == other.edited
            && self.without_a_place == other.without_a_place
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
            &mut self.draft,
            &mut self.edited,
            ready.map(|ready| &ready.loaded),
            change,
        )
    }

    fn with_new_names_labelled(
        &mut self,
        ready: Option<&ReadyDocument>,
        secret_names: &SecretNames,
        change: impl FnOnce(&mut Self) -> Result<(), EditError>,
    ) -> Result<(), EditError> {
        let in_the_file = ready.map_or(&[][..], |ready| ready.loaded.document.variables());
        let plain_in_the_file = in_the_file.iter().filter(|variable| !variable.is_secret());
        let in_the_draft = self.draft.document.variables().iter();
        let standing: BTreeSet<VarName> = in_the_draft
            .chain(plain_in_the_file)
            .map(|variable| variable.name.clone())
            .collect();
        change(self)?;
        let variables = self.draft.document.variables().iter();
        let new = variables
            .filter(|variable| !variable.is_secret())
            .map(|variable| &variable.name)
            .filter(|name| !standing.contains(*name) && secret_names.has(name));
        for name in new.cloned().collect::<Vec<_>>() {
            self.edit_variable(ready, VariableEdit::LabelSecret(name))?;
        }
        Ok(())
    }

    fn edit_document(&mut self, ready: Option<&ReadyDocument>, change: impl FnOnce(&mut Document)) {
        let nothing = SecretMap::new();
        let stored = ready.map_or(&nothing, |ready| &ready.loaded.secrets);
        let (document, left) = (&mut self.draft.document, &mut self.left_with_auth);
        change_apart(document, &mut self.edited, stored, left, change);
    }

    fn sheet<'a>(&'a self, ready: Option<&'a ReadyDocument>) -> Sheet<'a> {
        Sheet {
            document: &self.draft.document,
            edited: &self.edited,
            stored: ready.map(|ready| &ready.loaded),
            typed_over_scripts: &self.draft.typed_over_scripts,
            scripts_wrote_last: &self.draft.scripts_wrote_last,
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

#[derive(Clone)]
struct KnownSecrets {
    values: Arc<Redactor>,
    names: Arc<SecretNames>,
}

struct PrivacySource {
    finder: Arc<SecretFinder>,
    known: Result<KnownSecrets, SecretSources>,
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
                .ok_or_else(|| self.secret_sources()),
            knows_every_secret: self.unread_secrets().is_none(),
            version: self.secrets_version,
        }
    }

    fn unread_secrets(&self) -> Option<&StoreError> {
        let private = self.values_without_a_document.values();
        let unread = private.filter_map(|read| read.as_ref().err());
        let unlisted = self.unlisted.as_ref().into_iter();
        let in_files = unlisted.chain(unread).next();
        in_files
            .or_else(|| self.unread_secrets_in_drafts())
            .or_else(|| self.unread_cookies())
            .or_else(|| self.unread_vault())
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

    fn drop_what_was_typed(&mut self, path: &DocPath) -> Option<OpenDraft> {
        let dropped = self.drop_draft(path)?;
        let key = (self.head.branch.clone(), path.clone());
        if self.left_with_auth.remove(&key).is_some() {
            self.secrets_changed();
        }
        Some(dropped)
    }

    fn forget_draft(&mut self, branch: BranchKey, path: &DocPath) {
        self.discard_where_it_was(&branch, path);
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
        turns: Arc<Turns>,
        root: &WorkspaceRoot,
        notify: NoticeSink,
    ) -> Result<Arc<Self>, SessionError> {
        let folder = app.workspaces.folder_without_links(root);
        let opened = {
            let _turn = turns.work_in(&folder);
            app.workspaces.open(root)?
        };
        let OpenWorkspace {
            root,
            documents,
            history,
            git,
            changes,
            watcher,
        } = opened;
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
            turns,
            folder,
            notify,
            disk_work: Mutex::new(()),
            pressed: pressed::Pressed::default(),
            logins: Logins::default(),
            schemas: Schemas::default(),
            search_index: search::SearchIndex::default(),
            git_writes: Mutex::new(()),
            dev_log: dev_log::DevLog::default(),
            sends_under_way: under_way::SendsUnderWay::default(),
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
                left_with_auth: BTreeMap::new(),
                followed: Followed::default(),
                kept_drafts_told: BTreeSet::new(),
                labels: Labels::default(),
                workspace,
                workspace_is_changed: false,
                workspace_stays_in_memory: false,
                cookies: Ok(Cookies::default()),
                cookies_seen: CookieValues::default(),
                vault: Ok(VaultValues::new()),
                vault_seen: VaultSeen::default(),
                cookies_deleted: Vec::new(),
                finder,
                known_secrets: None,
                secrets_version: 0,
                sources: BTreeMap::new(),
                history_waiting: None,
                exposed: Ok(Vec::new()),
                last_prune: None,
                last_revision: 0,
                kept_tree: tree::KeptTree::default(),
                moves: tree::Moves::default(),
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
            session.read_cookies(notices);
            session.read_the_vault(notices);
            session.load_first_time(head, notices);
            session.prune_when_due(notices);
        });
        Ok(session)
    }

    pub fn root(&self) -> &WorkspaceRoot {
        &self.root
    }

    fn work<T>(&self, task: impl FnOnce(&mut Vec<Notice>) -> T) -> T {
        let turn = self.turns.work_in(&self.folder);
        self.work_in_turn(turn, |notices| self.alone_on_the_disk(|| task(notices)))
    }

    fn work_in_turn<T>(&self, turn: Taken<'_>, task: impl FnOnce(&mut Vec<Notice>) -> T) -> T {
        let mut notices = Vec::new();
        let result = task(&mut notices);
        drop(turn);
        self.tell_all(notices);
        result
    }

    fn work_on_private_files<T>(&self, task: impl FnOnce(&mut Vec<Notice>) -> T) -> T {
        let mut notices = Vec::new();
        let result = self.alone_on_the_disk(|| task(&mut notices));
        self.tell_all(notices);
        result
    }

    fn alone_on_the_disk<T>(&self, task: impl FnOnce() -> T) -> T {
        let _one_at_a_time = lock(&self.disk_work);
        task()
    }

    fn work_on_this_branch<T, E: From<SessionError>>(
        &self,
        task: impl FnOnce(&mut Vec<Notice>) -> Result<T, E>,
    ) -> Result<T, E> {
        let asked_on = self.branch_of_the_press();
        self.work(|notices| {
            if self.is_still_on(&asked_on) {
                task(notices)
            } else {
                Err(SessionError::BranchMoved.into())
            }
        })
    }

    pub fn is_still_on(&self, asked_on: &BranchKey) -> bool {
        let state = self.state();
        state.head.branch == state.followed.now(asked_on)
    }

    fn work_while_git_switches<T>(&self, task: impl FnOnce(&mut Vec<Notice>) -> T) -> T {
        let worktree = self.changes.worktree();
        let worktree = worktree.as_deref().unwrap_or(&self.folder);
        self.work_in_turn(self.turns.switch_files_of(worktree), task)
    }

    fn tell_all(&self, notices: Vec<Notice>) {
        for notice in notices {
            (self.notify)(notice);
        }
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
            let known = KnownSecrets {
                values: Arc::new(Redactor::new(&holders.secrets(&finder))),
                names: Arc::new(holders.names()),
            };
            let mut state = self.state();
            if state.secrets_version == source.version {
                state.known_secrets = Some(known.clone());
            }
            known
        });
        Privacy {
            finder,
            known: known.values,
            secret_names: known.names,
            knows_every_secret: source.knows_every_secret,
        }
    }

    fn secret_names(&self) -> SecretNames {
        let sources = self.state().secret_sources();
        sources.names()
    }

    fn secret_names_for(&self, change: &VariableEdit) -> SecretNames {
        if change.can_bring_a_name() {
            self.secret_names()
        } else {
            SecretNames::default()
        }
    }

    fn tell(&self, notice: Notice) {
        (self.notify)(notice);
    }

    pub fn edit_variable(&self, path: &DocPath, change: VariableEdit) -> Result<(), SessionError> {
        let secret_names = self.secret_names_for(&change);
        self.edit_draft(path, |open, ready| {
            open.with_new_names_labelled(ready, &secret_names, |open| {
                open.edit_variable(ready, change)
            })
        })?;
        self.tell(Notice::DraftChanged(path.clone()));
        Ok(())
    }

    pub fn edit_document(
        &self,
        path: &DocPath,
        change: impl FnOnce(&mut Document),
    ) -> Result<(), SessionError> {
        self.edit_draft(path, |open, ready| {
            open.edit_document(ready, change);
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
        self.change_tabs(|workspace| {
            tabs::open_for_good(workspace, menu, path);
            workspace.was_opened(path);
        });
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
        self.work_on_private_files(|notices| self.write_what_waits(notices))
    }

    pub fn is_at_rest(&self) -> bool {
        let is_working = matches!(self.disk_work.try_lock(), Err(TryLockError::WouldBlock));
        !is_working && self.turns.is_free(&self.folder) && !self.has_unwritten_drafts()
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
        let (draft, secrets) = open.for_the_disk(privacy);
        let kept = self.documents.save_draft(&draft, &secrets)?;
        let key = (draft.branch, draft.path);
        let mut state = self.state();
        state.drafts_on_disk.insert(key.clone(), draft.changed_at);
        state.draft_was_written(&key.0, &key.1, secrets);
        state.discard_where_it_was(&key.0, &key.1);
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
                    let mut hidden = |kind| take_names_back(kind, &mut loaded.secrets);
                    let typed_over = hidden(NameList::TypedOverScripts);
                    let wrote_last = hidden(NameList::ScriptsWroteLast);
                    loaded.draft.typed_over_scripts.extend(typed_over);
                    loaded.draft.scripts_wrote_last.extend(wrote_last);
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
                        left_with_auth: LeftWithAuth::default(),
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
    fn edit_here<E: Into<SessionError>>(
        &mut self,
        path: &DocPath,
        now: Timestamp,
        change: impl FnOnce(&mut OpenDraft, Option<&ReadyDocument>) -> Result<(), E>,
    ) -> Result<(), SessionError> {
        let ready = self.ready(path).cloned();
        let key = (self.head.branch.clone(), path.clone());
        let mut open = match self.drafts.get(path) {
            Some(open) => open.clone(),
            None => {
                if let Some(Entry::Broken(error)) = self.documents.get(path) {
                    return Err(error.clone().into());
                }
                let new = OpenDraft::new(&self.head.branch, path, ready.as_deref(), now)?;
                let left = self.left_with_auth.get(&key).cloned();
                OpenDraft {
                    left_with_auth: left.unwrap_or_default(),
                    ..new
                }
            }
        };
        change(&mut open, ready.as_deref()).map_err(Into::into)?;
        self.left_with_auth.remove(&key);
        if self.is_the_file(&open, ready.as_deref()) {
            self.drop_draft(path);
            if !open.left_with_auth.is_empty() {
                self.left_with_auth.insert(key, open.left_with_auth);
            }
        } else {
            open.draft.changed_at = now;
            self.put_draft(open);
            self.change_workspace(|workspace| tabs::keep_everywhere(workspace, path));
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
