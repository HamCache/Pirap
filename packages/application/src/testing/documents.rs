use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Mutex;

use pirap_domain::{
    BranchKey, ContentHash, Cookies, DocPath, Document, Draft, FormatVersion, LabelsOfBranches,
    LocalMap, SecretMap, WorkspaceState,
};

use super::lock;
use crate::ports::{
    DiscardedDraft, DocumentStore, DraftSecrets, DraftSummary, ExposedFile, KeptDraft, Listing,
    LoadedDocument, LoadedDraft, LocalChanges, PrivateFiles, PrivateValues, SaveRequest,
    SecretChanges, StoreError,
};

#[derive(Default)]
pub struct MemoryDocuments {
    inner: Mutex<Inner>,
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
    format_of_state: Option<FormatVersion>,
    kept: BTreeMap<DocPath, (SecretMap, LocalMap)>,
    broken: BTreeMap<DocPath, StoreError>,
    broken_private: BTreeMap<DocPath, StoreError>,
    exposed: Option<Result<Vec<ExposedFile>, StoreError>>,
    fail_next: Option<StoreError>,
    refuses_drafts: Option<StoreError>,
    refuses_local_changes: Option<StoreError>,
    another_draft: Option<KeptDraft>,
    kept_beside: Vec<LoadedDraft>,
    before_next_write: Option<Interruption>,
    draft_writes: usize,
}

type Interruption = Box<dyn FnOnce() + Send>;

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

    pub fn draft_writes(&self) -> usize {
        lock(&self.inner).draft_writes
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

impl Inner {
    fn take_failure(&mut self) -> Result<(), StoreError> {
        self.fail_next.take().map_or(Ok(()), Err)
    }

    fn check_drafts(&mut self) -> Result<(), StoreError> {
        self.take_failure()?;
        self.refuses_drafts.clone().map_or(Ok(()), Err)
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

    fn delete(
        &self,
        path: &DocPath,
        base: &ContentHash,
        private: PrivateFiles,
    ) -> Result<(), StoreError> {
        let mut inner = lock(&self.inner);
        inner.take_failure()?;
        inner.check_base(path, Some(base))?;
        if let Some(deleted) = inner.documents.remove(path)
            && private == PrivateFiles::Keep
        {
            let private = (deleted.secrets, deleted.locals);
            inner.kept.insert(path.clone(), private);
        }
        Ok(())
    }

    fn change_secrets(&self, path: &DocPath, changes: SecretChanges) -> Result<(), StoreError> {
        let mut inner = lock(&self.inner);
        inner.take_failure()?;
        change_secrets(&mut inner.existing(path)?.secrets, changes);
        Ok(())
    }

    fn change_locals(&self, path: &DocPath, changes: LocalChanges) -> Result<(), StoreError> {
        let mut inner = lock(&self.inner);
        inner.take_failure()?;
        if let Some(error) = &inner.refuses_local_changes {
            return Err(error.clone());
        }
        let locals = &mut inner.existing(path)?.locals;
        locals.extend(changes.set);
        locals.retain(|name, _| !changes.remove.contains(name));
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
}
