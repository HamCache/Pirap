use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use pirap_domain::{
    BranchKey, ContentHash, Cookies, DocPath, Document, Draft, FormatVersion, LabelsOfBranches,
    LocalMap, LocalValue, PackageLock, Reach, ScriptValue, SecretMap, SecretSlot, SecretValue,
    VarName, WorkspaceState,
};

use super::lock;
use crate::ports::{
    CertificatePaths, DiscardedDraft, DocumentStore, DraftSecrets, DraftSummary, ExposedFile,
    FilesBefore, FilesOfADocument, KeptDraft, Listing, LoadedDocument, LoadedDraft, LocalChanges,
    ManyChanges, NewText, PrivateFiles, PrivateValues, SaveRequest, SecretChanges,
    SharedFilesBefore, StoreError, UndoableSave, VaultValues,
};
use crate::save_guard::Cleared;

#[derive(Default)]
pub struct MemoryDocuments {
    inner: Arc<Mutex<Inner>>,
}

#[derive(Default)]
struct Inner {
    documents: BTreeMap<DocPath, LoadedDocument>,
    drafts: BTreeMap<(BranchKey, DocPath), LoadedDraft>,
    state: WorkspaceState,
    labels: LabelsOfBranches,
    refuses_labels: Option<StoreError>,
    cookies: Cookies,
    refuses_cookies: Option<StoreError>,
    vault: VaultValues,
    refuses_vault: Option<StoreError>,
    certificates: BTreeMap<DocPath, CertificatePaths>,
    package_lock: PackageLock,
    refuses_package_lock: Option<StoreError>,
    format_of_state: Option<FormatVersion>,
    kept: BTreeMap<DocPath, (SecretMap, LocalMap)>,
    broken: BTreeMap<DocPath, StoreError>,
    broken_private: BTreeMap<DocPath, StoreError>,
    exposed: Option<Result<Vec<ExposedFile>, StoreError>>,
    fail_next: Option<StoreError>,
    refuses_drafts: Option<StoreError>,
    refuses_new_drafts: Option<StoreError>,
    refuses_local_changes: Option<StoreError>,
    another_draft: Option<KeptDraft>,
    kept_beside: Vec<LoadedDraft>,
    before_next_write: Option<Interruption>,
    before_each_lock: Option<Watch>,
    draft_writes: usize,
}

type Interruption = Box<dyn FnOnce() + Send>;
type Watch = Arc<dyn Fn() + Send + Sync>;

impl MemoryDocuments {
    pub fn with(documents: impl IntoIterator<Item = (DocPath, Document)>) -> Self {
        let store = Self::default();
        for (path, document) in documents {
            store.edit_outside(path, document);
        }
        store
    }

    pub fn edit_outside(&self, path: DocPath, document: Document) {
        put(&mut lock(&self.inner), path, document);
    }

    pub fn delete_outside(&self, path: &DocPath) {
        let mut inner = lock(&self.inner);
        if let Some(deleted) = inner.documents.remove(path) {
            let private = (deleted.secrets, deleted.locals);
            inner.kept.insert(path.clone(), private);
        }
    }

    pub fn leave_only_private_values(&self, path: &DocPath) {
        let mut inner = lock(&self.inner);
        if let Some(left) = inner.documents.remove(path) {
            let private = (left.secrets, left.locals);
            inner.kept.insert(path.clone(), private);
        }
    }

    pub fn break_document(&self, path: &DocPath, error: Option<StoreError>) {
        set_error(&mut lock(&self.inner).broken, path, error);
    }

    pub fn break_private_values(&self, path: &DocPath, error: Option<StoreError>) {
        set_error(&mut lock(&self.inner).broken_private, path, error);
    }

    pub fn kept_secrets(&self, path: &DocPath) -> Option<SecretMap> {
        let inner = lock(&self.inner);
        inner.kept.get(path).map(|(secrets, _)| secrets.clone())
    }

    pub fn fail_next(&self, error: StoreError) {
        lock(&self.inner).fail_next = Some(error);
    }

    pub fn refuse_local_changes(&self, error: Option<StoreError>) {
        lock(&self.inner).refuses_local_changes = error;
    }

    pub fn refuse_labels(&self, error: Option<StoreError>) {
        lock(&self.inner).refuses_labels = error;
    }

    pub fn refuse_cookies(&self, error: Option<StoreError>) {
        lock(&self.inner).refuses_cookies = error;
    }

    pub fn refuse_package_lock(&self, error: Option<StoreError>) {
        lock(&self.inner).refuses_package_lock = error;
    }

    pub fn refuse_vault(&self, error: Option<StoreError>) {
        lock(&self.inner).refuses_vault = error;
    }

    pub fn refuse_new_drafts(&self, error: Option<StoreError>) {
        lock(&self.inner).refuses_new_drafts = error;
    }

    pub fn refuse_drafts(&self, error: Option<StoreError>) {
        lock(&self.inner).refuses_drafts = error;
    }

    pub fn put_state_of_a_newer_app(&self, needed: FormatVersion) {
        lock(&self.inner).format_of_state = Some(needed);
    }

    pub fn find_another_draft(&self, file: &str) {
        let file = file.to_owned();
        lock(&self.inner).another_draft = Some(KeptDraft { file });
    }

    pub fn drafts_kept_beside(&self) -> Vec<Draft> {
        let inner = lock(&self.inner);
        let kept = inner.kept_beside.iter();
        kept.map(|loaded| loaded.draft.clone()).collect()
    }

    pub fn expose(&self, files: Result<Vec<ExposedFile>, StoreError>) {
        lock(&self.inner).exposed = Some(files);
    }

    pub fn before_next_write(&self, interruption: impl FnOnce() + Send + 'static) {
        lock(&self.inner).before_next_write = Some(Box::new(interruption));
    }

    pub fn before_each_lock(&self, watch: impl Fn() + Send + Sync + 'static) {
        lock(&self.inner).before_each_lock = Some(Arc::new(watch));
    }

    pub fn draft_writes(&self) -> usize {
        lock(&self.inner).draft_writes
    }

    fn tell_of_a_lock(&self) {
        let watch = lock(&self.inner).before_each_lock.clone();
        if let Some(watch) = watch {
            watch();
        }
    }

    fn interrupt(&self) {
        let interruption = lock(&self.inner).before_next_write.take();
        if let Some(interruption) = interruption {
            interruption();
        }
    }
}

fn set_error(
    errors: &mut BTreeMap<DocPath, StoreError>,
    path: &DocPath,
    error: Option<StoreError>,
) {
    match error {
        Some(error) => errors.insert(path.clone(), error),
        None => errors.remove(path),
    };
}

fn hash_of(document: &Document) -> ContentHash {
    ContentHash::of(format!("{document:?}").as_bytes())
}

fn put(inner: &mut Inner, path: DocPath, document: Document) -> ContentHash {
    let hash = hash_of(&document);
    let (secrets, locals) = inner
        .documents
        .remove(&path)
        .map(|old| (old.secrets, old.locals))
        .or_else(|| inner.kept.remove(&path))
        .unwrap_or_default();
    inner.documents.insert(
        path,
        LoadedDocument {
            document,
            hash,
            secrets,
            locals,
        },
    );
    hash
}

fn change_secrets(secrets: &mut SecretMap, changes: SecretChanges) {
    secrets.extend(changes.set);
    secrets.retain(|slot, _| !changes.remove.contains(slot));
}

fn change_locals(locals: &mut LocalMap, changes: LocalChanges) {
    locals.extend(changes.set);
    locals.retain(|name, _| !changes.remove.contains(name));
}

type Texts = BTreeMap<String, String>;

const PRIVATE: &str = "private:";
const HARMLESS: &str = "harmless:";
const FROM: &str = "from:";

fn mark_of(reach: &Reach) -> String {
    match reach {
        Reach::Private => PRIVATE.to_owned(),
        Reach::NothingPrivate => HARMLESS.to_owned(),
        Reach::Unknown => String::new(),
        Reach::From(origins) => {
            let origins: Vec<_> = origins.iter().map(ToString::to_string).collect();
            format!("{FROM}{};", origins.join(","))
        }
    }
}

fn split_the_mark(text: &str) -> Option<(Reach, &str)> {
    if let Some(value) = text.strip_prefix(PRIVATE) {
        return Some((Reach::Private, value));
    }
    if let Some(value) = text.strip_prefix(HARMLESS) {
        return Some((Reach::NothingPrivate, value));
    }
    let Some(marked) = text.strip_prefix(FROM) else {
        return Some((Reach::Unknown, text));
    };
    let (origins, value) = marked.split_once(';')?;
    let origins = origins.split(',').map(str::parse).collect::<Result<_, _>>();
    Some((Reach::From(origins.ok()?), value))
}

const TEXT: &str = "text:";
const JSON: &str = "json:";

fn to_json(values: Texts) -> Option<Vec<u8>> {
    (!values.is_empty()).then(|| serde_json::json!(values).to_string().into_bytes())
}

fn from_json(bytes: Option<&Vec<u8>>) -> Texts {
    let read = bytes.map(|bytes| serde_json::from_slice(bytes).expect("the fake wrote these"));
    read.unwrap_or_default()
}

fn texts_of_secrets(secrets: &SecretMap) -> Texts {
    let secrets = secrets.iter();
    secrets
        .map(|(slot, value)| (slot.to_string(), value.expose().to_owned()))
        .collect()
}

fn texts_of_locals(locals: &LocalMap) -> Texts {
    let locals = locals.iter();
    locals
        .map(|(name, value)| {
            let kind = match value.value {
                ScriptValue::Text(_) => TEXT,
                ScriptValue::Json(_) => JSON,
            };
            let reach = mark_of(&value.reach);
            (name.to_string(), format!("{reach}{kind}{}", value.text()))
        })
        .collect()
}

fn private_values_in(files: &FilesOfADocument) -> (SecretMap, LocalMap) {
    let secrets = from_json(files.secret.as_ref()).into_iter();
    let locals = from_json(files.local.as_ref()).into_iter();
    (
        secrets
            .filter_map(|(slot, value)| {
                Some((SecretSlot::parse(&slot).ok()?, SecretValue::new(value)))
            })
            .collect(),
        locals
            .filter_map(|(name, value)| {
                let (reach, value) = split_the_mark(&value)?;
                let json = value.strip_prefix(JSON);
                let json = json.map(|text| ScriptValue::Json(text.to_owned()));
                let text = || Some(ScriptValue::from(value.strip_prefix(TEXT)?));
                let value = json.or_else(text)?;
                Some((VarName::parse(&name).ok()?, LocalValue { value, reach }))
            })
            .collect(),
    )
}

impl Inner {
    fn files_of(&self, path: &DocPath) -> FilesOfADocument {
        let loaded = self.documents.get(path);
        let private = loaded.map(|loaded| (&loaded.secrets, &loaded.locals));
        let private = private.or_else(|| {
            let (secrets, locals) = self.kept.get(path)?;
            Some((secrets, locals))
        });
        FilesOfADocument {
            yaml: loaded.map(|loaded| serde_json::json!(loaded.document).to_string().into_bytes()),
            secret: private.and_then(|(secrets, _)| to_json(texts_of_secrets(secrets))),
            local: private.and_then(|(_, locals)| to_json(texts_of_locals(locals))),
        }
    }

    fn take_failure(&mut self) -> Result<(), StoreError> {
        self.fail_next.take().map_or(Ok(()), Err)
    }

    fn check_drafts(&mut self) -> Result<(), StoreError> {
        self.take_failure()?;
        self.refuses_drafts.clone().map_or(Ok(()), Err)
    }

    fn private_values(&mut self, path: &DocPath) -> (&mut SecretMap, &mut LocalMap) {
        match self.documents.get_mut(path) {
            Some(loaded) => (&mut loaded.secrets, &mut loaded.locals),
            None => {
                let (secrets, locals) = self.kept.entry(path.clone()).or_default();
                (secrets, locals)
            }
        }
    }

    fn existing(&mut self, path: &DocPath) -> Result<&mut LoadedDocument, StoreError> {
        self.documents
            .get_mut(path)
            .ok_or_else(|| StoreError::NotFound(PathBuf::from(path.as_str())))
    }

    fn check_base(&self, path: &DocPath, base: Option<&ContentHash>) -> Result<(), StoreError> {
        let on_disk = self.documents.get(path).map(|loaded| loaded.hash);
        if on_disk.as_ref() == base {
            Ok(())
        } else {
            Err(StoreError::Conflict {
                path: path.clone(),
                on_disk,
            })
        }
    }
}

#[derive(Clone, PartialEq)]
struct Kept {
    document: Option<LoadedDocument>,
    private: Option<(SecretMap, LocalMap)>,
    certificates: Option<CertificatePaths>,
}

impl Kept {
    fn put_back(self, before: &Self, after: &Self) -> Option<Self> {
        let (Some(was), Some(became)) = (&before.document, &after.document) else {
            return (self == *after).then(|| before.clone());
        };
        let now = self.document?;
        let is_untouched = now.hash == became.hash
            && (was.secrets == became.secrets || now.secrets == became.secrets)
            && (was.locals == became.locals || now.locals == became.locals);
        is_untouched.then(|| {
            let secrets = if was.secrets == became.secrets {
                now.secrets
            } else {
                was.secrets.clone()
            };
            let locals = if was.locals == became.locals {
                now.locals
            } else {
                was.locals.clone()
            };
            Self {
                document: Some(LoadedDocument {
                    secrets,
                    locals,
                    ..was.clone()
                }),
                private: self.private,
                certificates: self.certificates,
            }
        })
    }
}

struct MemoryBefore {
    inner: Arc<Mutex<Inner>>,
    files: Vec<(DocPath, Kept, Kept)>,
}

impl FilesBefore for MemoryBefore {
    fn put_back(&self) -> Result<(), StoreError> {
        let mut inner = lock(&self.inner);
        inner.take_failure()?;
        let mut back = Vec::new();
        for (path, before, after) in &self.files {
            let now = inner.kept_of(path);
            let restored = now.put_back(before, after);
            let restored = restored.ok_or_else(|| inner.conflict(path))?;
            back.push((path, restored));
        }
        for (path, restored) in back {
            inner.keep(path, restored);
        }
        Ok(())
    }
}

impl Inner {
    fn kept_of(&self, path: &DocPath) -> Kept {
        Kept {
            document: self.documents.get(path).cloned(),
            private: self.kept.get(path).cloned(),
            certificates: self.certificates.get(path).cloned(),
        }
    }

    fn keep(&mut self, path: &DocPath, kept: Kept) {
        self.documents.remove(path);
        self.kept.remove(path);
        if let Some(document) = kept.document {
            self.documents.insert(path.clone(), document);
        }
        if let Some(private) = kept.private {
            self.kept.insert(path.clone(), private);
        }
        self.certificates.remove(path);
        if let Some(certificates) = kept.certificates {
            self.certificates.insert(path.clone(), certificates);
        }
    }

    fn conflict(&self, path: &DocPath) -> StoreError {
        StoreError::Conflict {
            path: path.clone(),
            on_disk: self.documents.get(path).map(|loaded| loaded.hash),
        }
    }

    fn check_many(&self, changes: &ManyChanges) -> Result<(), StoreError> {
        for read in &changes.as_read {
            let is_the_same = self.documents.get(&read.path).is_some_and(|loaded| {
                loaded.hash == read.hash
                    && loaded.secrets == read.private.secrets
                    && loaded.locals == read.private.locals
            });
            if !is_the_same {
                return Err(self.conflict(&read.path));
            }
        }
        for new in &changes.writes {
            let was_read = changes.as_read.iter().any(|read| read.path == new.path);
            let left = self.kept.get(&new.path).cloned().unwrap_or_default();
            let is_there = self.documents.contains_key(&new.path)
                || left != (new.beside.secrets.clone(), new.beside.locals.clone());
            if is_there && !was_read {
                return Err(self.conflict(&new.path));
            }
        }
        Ok(())
    }

    fn write_many(&mut self, changes: ManyChanges) -> Result<(), StoreError> {
        for new in changes.writes {
            let document = match new.text {
                NewText::Written(document) => document.into_inner(),
                NewText::CopyOf(source) => self.existing(&source)?.document.clone(),
            };
            put(self, new.path.clone(), document);
            let written = self.existing(&new.path)?;
            written.secrets.extend(new.secrets);
            written.locals.extend(new.locals);
            let source = new.as_open_as.filter(|source| *source != new.path);
            let taken = source.and_then(|source| self.certificates.get(&source).cloned());
            if let Some(taken) = taken {
                self.certificates.entry(new.path).or_default().extend(taken);
            }
        }
        for (path, private) in changes.removals {
            if private == PrivateFiles::Remove {
                self.certificates.remove(&path);
            }
            if let Some(removed) = self.documents.remove(&path)
                && private == PrivateFiles::Keep
                && !(removed.secrets.is_empty() && removed.locals.is_empty())
            {
                self.kept.insert(path, (removed.secrets, removed.locals));
            }
        }
        Ok(())
    }
}

impl DocumentStore for MemoryDocuments {
    fn list(&self) -> Result<Listing, StoreError> {
        let mut inner = lock(&self.inner);
        inner.take_failure()?;
        Ok(Listing {
            documents: inner.documents.keys().cloned().collect(),
            without_yaml: (inner.kept.keys())
                .filter(|path| !inner.documents.contains_key(path))
                .cloned()
                .collect(),
            skipped: Vec::new(),
        })
    }

    fn load(&self, path: &DocPath) -> Result<LoadedDocument, StoreError> {
        let mut inner = lock(&self.inner);
        inner.take_failure()?;
        let loaded = inner.existing(path)?.clone();
        let error = inner.broken.get(path).or(inner.broken_private.get(path));
        error.cloned().map_or(Ok(loaded), Err)
    }

    fn load_private_values(&self, path: &DocPath) -> Result<PrivateValues, StoreError> {
        let inner = lock(&self.inner);
        if let Some(error) = inner.broken_private.get(path) {
            return Err(error.clone());
        }
        let of_a_document = |loaded: &LoadedDocument| PrivateValues {
            secrets: loaded.secrets.clone(),
            locals: loaded.locals.clone(),
        };
        let kept = || {
            let (secrets, locals) = inner.kept.get(path)?.clone();
            Some(PrivateValues { secrets, locals })
        };
        let found = inner.documents.get(path).map(of_a_document).or_else(kept);
        Ok(found.unwrap_or_default())
    }

    fn check_writable(
        &self,
        _: &DocPath,
        _: &Cleared<Document>,
        _: Option<&ContentHash>,
    ) -> Result<(), StoreError> {
        Ok(())
    }

    fn save(&self, request: SaveRequest) -> Result<ContentHash, StoreError> {
        self.interrupt();
        let mut inner = lock(&self.inner);
        inner.take_failure()?;
        inner.check_base(&request.path, request.base.as_ref())?;
        let document = request.document.into_inner();
        let hash = put(&mut inner, request.path.clone(), document);
        change_secrets(&mut inner.existing(&request.path)?.secrets, request.secrets);
        Ok(hash)
    }

    fn save_undoable(
        &self,
        request: SaveRequest,
        locals: LocalChanges,
    ) -> Result<UndoableSave, StoreError> {
        self.interrupt();
        let mut inner = lock(&self.inner);
        inner.take_failure()?;
        inner.check_base(&request.path, request.base.as_ref())?;
        if locals != LocalChanges::default()
            && let Some(error) = &inner.refuses_local_changes
        {
            return Err(error.clone());
        }
        let path = request.path;
        let before = inner.files_of(&path);
        put(&mut inner, path.clone(), request.document.into_inner());
        let loaded = inner.existing(&path)?;
        change_secrets(&mut loaded.secrets, request.secrets);
        change_locals(&mut loaded.locals, locals);
        let after = inner.files_of(&path);
        Ok(UndoableSave {
            path,
            before,
            after,
        })
    }

    fn undo(&self, saved: &UndoableSave) -> Result<(), StoreError> {
        self.interrupt();
        let mut inner = lock(&self.inner);
        inner.take_failure()?;
        if inner.files_of(&saved.path) != saved.after {
            return Err(StoreError::Conflict {
                path: saved.path.clone(),
                on_disk: inner.documents.get(&saved.path).map(|loaded| loaded.hash),
            });
        }
        inner.documents.remove(&saved.path);
        inner.kept.remove(&saved.path);
        let private = private_values_in(&saved.before);
        if private != Default::default() {
            inner.kept.insert(saved.path.clone(), private);
        }
        if let Some(yaml) = &saved.before.yaml {
            let document = serde_json::from_slice(yaml).expect("the fake wrote this document");
            put(&mut inner, saved.path.clone(), document);
        }
        Ok(())
    }

    fn delete(
        &self,
        path: &DocPath,
        base: &ContentHash,
        private: PrivateFiles,
    ) -> Result<(), StoreError> {
        let mut inner = lock(&self.inner);
        inner.take_failure()?;
        inner.check_base(path, Some(base))?;
        if private == PrivateFiles::Remove {
            inner.certificates.remove(path);
        }
        if let Some(deleted) = inner.documents.remove(path)
            && private == PrivateFiles::Keep
        {
            let private = (deleted.secrets, deleted.locals);
            inner.kept.insert(path.clone(), private);
        }
        Ok(())
    }

    fn change_many(&self, changes: ManyChanges) -> Result<SharedFilesBefore, StoreError> {
        self.interrupt();
        let mut inner = lock(&self.inner);
        inner.take_failure()?;
        inner.check_many(&changes)?;
        let written = changes.writes.iter().map(|new| new.path.clone());
        let removed = changes.removals.iter().map(|(path, _)| path.clone());
        let touched: Vec<DocPath> = written.chain(removed).collect();
        let before: Vec<Kept> = touched.iter().map(|path| inner.kept_of(path)).collect();
        inner.write_many(changes)?;
        let files = touched.into_iter().zip(before).map(|(path, before)| {
            let after = inner.kept_of(&path);
            (path, before, after)
        });
        Ok(Arc::new(MemoryBefore {
            files: files.collect(),
            inner: self.inner.clone(),
        }))
    }

    fn change_secrets(&self, path: &DocPath, changes: SecretChanges) -> Result<(), StoreError> {
        let mut inner = lock(&self.inner);
        inner.take_failure()?;
        change_secrets(inner.private_values(path).0, changes);
        Ok(())
    }

    fn change_locals(&self, path: &DocPath, changes: LocalChanges) -> Result<(), StoreError> {
        let mut inner = lock(&self.inner);
        inner.take_failure()?;
        if let Some(error) = &inner.refuses_local_changes {
            return Err(error.clone());
        }
        change_locals(inner.private_values(path).1, changes);
        Ok(())
    }

    fn list_drafts(&self) -> Result<Vec<DraftSummary>, StoreError> {
        let mut inner = lock(&self.inner);
        inner.take_failure()?;
        Ok(inner
            .drafts
            .values()
            .map(|loaded| DraftSummary {
                path: loaded.draft.path.clone(),
                branch: loaded.draft.branch.clone(),
                changed_at: loaded.draft.changed_at,
            })
            .collect())
    }

    fn list_draft_secrets(&self) -> Result<Vec<DraftSecrets>, StoreError> {
        let inner = lock(&self.inner);
        let with_secrets = (inner.drafts.values()).filter(|loaded| !loaded.secrets.is_empty());
        let of_drafts = with_secrets.map(|loaded| DraftSecrets {
            document: Some(loaded.draft.path.clone()),
            branch: Some(loaded.draft.branch.clone()),
            secrets: Ok(loaded.secrets.clone()),
        });
        let of_copies = inner.kept_beside.iter().map(|loaded| DraftSecrets {
            document: Some(loaded.draft.path.clone()),
            branch: None,
            secrets: Ok(loaded.secrets.clone()),
        });
        Ok(of_drafts.chain(of_copies).collect())
    }

    fn load_draft(
        &self,
        branch: &BranchKey,
        path: &DocPath,
    ) -> Result<Option<LoadedDraft>, StoreError> {
        let mut inner = lock(&self.inner);
        inner.check_drafts()?;
        Ok(inner.drafts.get(&(branch.clone(), path.clone())).cloned())
    }

    fn save_draft(
        &self,
        draft: &Draft,
        secrets: &SecretMap,
    ) -> Result<Option<KeptDraft>, StoreError> {
        self.interrupt();
        let mut inner = lock(&self.inner);
        inner.draft_writes += 1;
        inner.check_drafts()?;
        inner.refuses_new_drafts.clone().map_or(Ok(()), Err)?;
        inner.drafts.insert(
            (draft.branch.clone(), draft.path.clone()),
            LoadedDraft {
                draft: draft.clone(),
                secrets: secrets.clone(),
            },
        );
        Ok(inner.another_draft.take())
    }

    fn discard_draft(
        &self,
        branch: &BranchKey,
        path: &DocPath,
    ) -> Result<DiscardedDraft, StoreError> {
        let mut inner = lock(&self.inner);
        inner.check_drafts()?;
        inner.drafts.remove(&(branch.clone(), path.clone()));
        Ok(DiscardedDraft::Removed)
    }

    fn keep_draft_beside(
        &self,
        draft: &Draft,
        secrets: &SecretMap,
    ) -> Result<KeptDraft, StoreError> {
        let mut inner = lock(&self.inner);
        inner.check_drafts()?;
        inner.kept_beside.push(LoadedDraft {
            draft: draft.clone(),
            secrets: secrets.clone(),
        });
        let (folder, path) = (draft.branch.directory_name(), &draft.path);
        let number = inner.kept_beside.len();
        Ok(KeptDraft {
            file: format!("pirap/drafts/{folder}/{path}.kept-{number}"),
        })
    }

    fn exposed_files(&self) -> Result<Vec<ExposedFile>, StoreError> {
        lock(&self.inner).exposed.clone().unwrap_or(Ok(Vec::new()))
    }

    fn load_state(&self) -> Result<WorkspaceState, StoreError> {
        let mut inner = lock(&self.inner);
        inner.take_failure()?;
        Ok(inner.state.clone())
    }

    fn save_state(&self, state: &WorkspaceState) -> Result<(), StoreError> {
        let mut inner = lock(&self.inner);
        inner.take_failure()?;
        if let Some(needed) = inner.format_of_state {
            return Err(StoreError::NewerFormat {
                file: ".state/state.yaml".to_owned(),
                needed,
            });
        }
        inner.state = state.clone();
        Ok(())
    }

    fn load_labels(&self) -> Result<LabelsOfBranches, StoreError> {
        let inner = lock(&self.inner);
        match &inner.refuses_labels {
            Some(error @ StoreError::NewerFormat { .. }) => Err(error.clone()),
            Some(_) | None => Ok(inner.labels.clone()),
        }
    }

    fn change_labels(
        &self,
        change: &dyn Fn(&mut LabelsOfBranches),
    ) -> Result<LabelsOfBranches, StoreError> {
        let mut inner = lock(&self.inner);
        if let Some(error) = &inner.refuses_labels {
            return Err(error.clone());
        }
        change(&mut inner.labels);
        Ok(inner.labels.clone())
    }

    fn load_cookies(&self) -> Result<Cookies, StoreError> {
        let inner = lock(&self.inner);
        (inner.refuses_cookies.clone()).map_or_else(|| Ok(inner.cookies.clone()), Err)
    }

    fn change_cookies(&self, change: &dyn Fn(&mut Cookies)) -> Result<Cookies, StoreError> {
        let mut inner = lock(&self.inner);
        if let Some(error) = &inner.refuses_cookies {
            return Err(error.clone());
        }
        change(&mut inner.cookies);
        Ok(inner.cookies.clone())
    }

    fn load_vault(&self) -> Result<VaultValues, StoreError> {
        let inner = lock(&self.inner);
        (inner.refuses_vault.clone()).map_or_else(|| Ok(inner.vault.clone()), Err)
    }

    fn change_vault(&self, change: &dyn Fn(&mut VaultValues)) -> Result<VaultValues, StoreError> {
        let mut inner = lock(&self.inner);
        if let Some(error) = &inner.refuses_vault {
            return Err(error.clone());
        }
        change(&mut inner.vault);
        Ok(inner.vault.clone())
    }

    fn load_certificates(&self, collection: &DocPath) -> Result<CertificatePaths, StoreError> {
        self.tell_of_a_lock();
        let inner = lock(&self.inner);
        let paths = inner.certificates.get(collection).cloned();
        Ok(paths.unwrap_or_default())
    }

    fn change_certificates(
        &self,
        collection: &DocPath,
        change: &dyn Fn(&mut CertificatePaths),
    ) -> Result<CertificatePaths, StoreError> {
        self.tell_of_a_lock();
        let mut inner = lock(&self.inner);
        let paths = inner.certificates.entry(collection.clone()).or_default();
        change(paths);
        Ok(paths.clone())
    }

    fn load_package_lock(&self) -> Result<PackageLock, StoreError> {
        self.tell_of_a_lock();
        let inner = lock(&self.inner);
        (inner.refuses_package_lock.clone()).map_or_else(|| Ok(inner.package_lock.clone()), Err)
    }

    fn change_package_lock(
        &self,
        change: &dyn Fn(&mut PackageLock),
    ) -> Result<PackageLock, StoreError> {
        let mut inner = lock(&self.inner);
        if let Some(error) = &inner.refuses_package_lock {
            return Err(error.clone());
        }
        change(&mut inner.package_lock);
        Ok(inner.package_lock.clone())
    }
}
