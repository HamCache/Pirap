use std::sync::{Arc, Weak};

use pirap_domain::{DocPath, Document};

use super::super::{Entry, ReadyDocument, State};
use super::view::TreeItem;
use crate::ports::StoreError;

#[derive(Default)]
pub(in crate::session) struct KeptTree {
    made_of: Option<MadeOf>,
    rows: Arc<Vec<TreeItem>>,
}

struct MadeOf {
    files: Vec<(DocPath, FileSeen)>,
    drafts: Vec<DraftSeen>,
    open_folders: Vec<DocPath>,
}

enum FileSeen {
    Ready(Weak<ReadyDocument>),
    Broken(StoreError),
}

struct DraftSeen {
    path: DocPath,
    title: String,
    method: Option<String>,
}

fn method_of(document: &Document) -> Option<&str> {
    match document {
        Document::Request(request) => Some(&request.method),
        _ => None,
    }
}

impl FileSeen {
    fn of(entry: &Entry) -> Self {
        match entry {
            Entry::Ready(ready) => Self::Ready(Arc::downgrade(ready)),
            Entry::Broken(error) => Self::Broken(error.clone()),
        }
    }

    fn is_still(&self, entry: &Entry) -> bool {
        match (self, entry) {
            (Self::Ready(seen), Entry::Ready(ready)) => {
                std::ptr::eq(seen.as_ptr(), Arc::as_ptr(ready))
            }
            (Self::Broken(seen), Entry::Broken(error)) => seen == error,
            (Self::Ready(_), Entry::Broken(_)) | (Self::Broken(_), Entry::Ready(_)) => false,
        }
    }
}

impl DraftSeen {
    fn of(path: &DocPath, document: &Document) -> Self {
        Self {
            path: path.clone(),
            title: document.title(path).to_owned(),
            method: method_of(document).map(str::to_owned),
        }
    }

    fn is_still(&self, path: &DocPath, document: &Document) -> bool {
        self.path == *path
            && self.title == document.title(path)
            && self.method.as_deref() == method_of(document)
    }
}

impl MadeOf {
    fn now(state: &State) -> Self {
        let files = state.documents.iter();
        Self {
            files: files
                .map(|(path, entry)| (path.clone(), FileSeen::of(entry)))
                .collect(),
            drafts: state
                .drafts_in_the_tree()
                .map(|(path, document)| DraftSeen::of(path, document))
                .collect(),
            open_folders: state.workspace.open_folders.clone(),
        }
    }

    fn is_still(&self, state: &State) -> bool {
        let seen = self.files.iter();
        self.open_folders == state.workspace.open_folders
            && self.files.len() == state.documents.len()
            && self.drafts.len() == state.drafts_in_the_tree().count()
            && (self.drafts.iter().zip(state.drafts_in_the_tree()))
                .all(|(seen, (path, document))| seen.is_still(path, document))
            && seen
                .zip(&state.documents)
                .all(|((path, seen), (now, entry))| path == now && seen.is_still(entry))
    }
}

impl State {
    fn drafts_in_the_tree(&self) -> impl Iterator<Item = (&DocPath, &Document)> {
        let drafts = self.drafts.iter();
        drafts
            .filter(|(path, _)| path.is_of_a_collection())
            .map(|(path, open)| (path, &open.draft.document))
    }

    pub(in crate::session) fn shown_tree(&mut self) -> Arc<Vec<TreeItem>> {
        let made_of = self.kept_tree.made_of.as_ref();
        if !made_of.is_some_and(|made_of| made_of.is_still(self)) {
            let mut rows = self.whole_tree();
            rows.retain(|row| row.is_shown);
            self.kept_tree = KeptTree {
                made_of: Some(MadeOf::now(self)),
                rows: Arc::new(rows),
            };
        }
        self.kept_tree.rows.clone()
    }
}
