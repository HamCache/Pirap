use std::collections::{BTreeMap, BTreeSet};

use pirap_domain::tree_order::in_order;
use pirap_domain::{DocKind, DocPath, Document, NamedPath};

use super::super::{Entry, Notice, State, WorkspaceSession};
use crate::ports::StoreError;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TreeKind {
    Collection,
    Folder,
    Request { method: String },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TreeItem {
    pub path: DocPath,
    pub kind: TreeKind,
    pub name: String,
    pub depth: usize,
    pub is_open: bool,
    pub is_shown: bool,
    pub has_draft: bool,
    pub problem: Option<StoreError>,
}

pub(super) type Children = BTreeMap<Option<DocPath>, Vec<DocPath>>;

impl State {
    fn is_there(&self, path: &DocPath) -> bool {
        let is_below = || self.documents.keys().any(|known| path.holds(known));
        self.documents.contains_key(path) || (path.kind() != DocKind::Request && is_below())
    }

    pub(super) fn knows_in_the_tree(&self, path: &DocPath) -> bool {
        path.is_of_a_collection() && self.is_there(path)
    }

    fn items_by_group(&self) -> BTreeMap<Option<DocPath>, BTreeSet<DocPath>> {
        let mut groups: BTreeMap<Option<DocPath>, BTreeSet<DocPath>> = BTreeMap::new();
        let known = self.documents.keys();
        let mut of_a_folder: Vec<&DocPath> =
            known.filter(|path| path.is_of_a_collection()).collect();
        of_a_folder.sort_by_key(|path| (path.kind() == DocKind::Request, path.directory()));
        let beside = |one: &&DocPath, other: &&DocPath| {
            let are_requests = [one, other].map(|path| path.kind() == DocKind::Request);
            are_requests == [true, true] && one.directory() == other.directory()
        };
        for together in of_a_folder.chunk_by(beside) {
            let mut above = together[0].enclosing_group();
            let items = together.iter().map(|path| DocPath::clone(path));
            groups.entry(above.clone()).or_default().extend(items);
            while let Some(group) = above {
                above = group.enclosing_group();
                groups.entry(above.clone()).or_default().insert(group);
            }
        }
        groups
    }

    fn sorted(&self, group: Option<&DocPath>, items: BTreeSet<DocPath>) -> Vec<DocPath> {
        let named = items.into_iter().map(|path| NamedPath {
            name: self.title_in_the_file(&path),
            path,
        });
        in_order(named.collect(), &self.order_of(group))
    }

    pub(super) fn order_of(&self, group: Option<&DocPath>) -> Vec<String> {
        let workspace = DocPath::workspace();
        let ready = self.ready(group.unwrap_or(&workspace));
        match ready.map(|ready| &ready.loaded.document) {
            Some(Document::Workspace(workspace)) => workspace.order.clone(),
            Some(Document::Collection(group) | Document::Folder(group)) => group.order.clone(),
            Some(_) | None => Vec::new(),
        }
    }

    pub(super) fn children_of(&self, group: Option<&DocPath>) -> Vec<DocPath> {
        let is_child = |item: &DocPath| item.enclosing_group().as_ref() == group;
        let mut items = BTreeSet::new();
        for path in self
            .documents
            .keys()
            .filter(|path| path.is_of_a_collection())
        {
            if group.is_none_or(|group| group.holds(path)) {
                let chain = std::iter::once(path.clone()).chain(path.groups_around());
                items.extend(chain.filter(is_child));
            }
        }
        self.sorted(group, items)
    }

    pub(super) fn all_children(&self) -> Children {
        let groups = self.items_by_group().into_iter();
        groups
            .map(|(group, items)| {
                let sorted = self.sorted(group.as_ref(), items);
                (group, sorted)
            })
            .collect()
    }

    fn item(&self, path: &DocPath, depth: usize, is_open: bool, is_shown: bool) -> TreeItem {
        let sheet = self.sheet(path);
        let document = sheet.map(|sheet| sheet.document);
        TreeItem {
            path: path.clone(),
            kind: match (path.kind(), document) {
                (DocKind::Collection, _) => TreeKind::Collection,
                (DocKind::Request, Some(Document::Request(request))) => TreeKind::Request {
                    method: request.method.clone(),
                },
                (DocKind::Request, _) => TreeKind::Request {
                    method: String::new(),
                },
                _ => TreeKind::Folder,
            },
            name: document
                .map_or(path.file_stem(), |document| document.title(path))
                .to_owned(),
            depth,
            is_open,
            is_shown,
            has_draft: self.drafts.contains_key(path),
            problem: match self.documents.get(path) {
                Some(Entry::Broken(error)) => Some(error.clone()),
                Some(Entry::Ready(_)) | None => None,
            },
        }
    }

    fn add_items(
        &self,
        children: &Children,
        group: Option<&DocPath>,
        depth: usize,
        is_shown: bool,
        items: &mut Vec<TreeItem>,
    ) {
        for path in children.get(&group.cloned()).into_iter().flatten() {
            let is_open = self.workspace.open_folders.contains(path);
            items.push(self.item(path, depth, is_open, is_shown));
            if path.kind() != DocKind::Request {
                self.add_items(children, Some(path), depth + 1, is_shown && is_open, items);
            }
        }
    }
}

impl State {
    fn whole_tree(&self) -> Vec<TreeItem> {
        let mut items = Vec::new();
        self.add_items(&self.all_children(), None, 0, true, &mut items);
        items
    }

    pub(in crate::session) fn shown_tree(&self) -> Vec<TreeItem> {
        let mut items = self.whole_tree();
        items.retain(|item| item.is_shown);
        items
    }
}

impl WorkspaceSession {
    pub fn tree(&self) -> Vec<TreeItem> {
        self.state().whole_tree()
    }

    pub fn set_folder_open(&self, path: &DocPath, is_open: bool) {
        let is_changed = self.state().change_workspace(|workspace| {
            let folders = &mut workspace.open_folders;
            if !is_open {
                folders.retain(|folder| folder != path);
            } else if !folders.contains(path) {
                folders.push(path.clone());
            }
        });
        if is_changed {
            self.tell(Notice::TabsChanged);
        }
    }
}
