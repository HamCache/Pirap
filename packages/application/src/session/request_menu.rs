use std::collections::{BTreeMap, BTreeSet};

use pirap_domain::request::Request;
use pirap_domain::{
    Actor, DocKind, DocPath, Document, Draft, FileStem, Group, SecretMap, TabMenu, TabSet,
    WorkspaceState, clash_key,
};

use super::saving::{Job, Stopped};
use super::{
    Conflict, DraftView, Entry, NewName, Notice, OpenDraft, SaveOutcome, SessionError, State,
    WorkspaceSession,
};
use crate::ports::StoreError;
use crate::save_guard::Answers;
use crate::tabs;

const FIRST_STEM: &str = "request";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RequestItem {
    pub path: DocPath,
    pub name: String,
    pub method: String,
    pub draft: Option<DraftView>,
    pub problem: Option<StoreError>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TreeKind {
    Collection,
    Folder,
    Request { method: String },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TreeItem {
    pub path: DocPath,
    pub title: String,
    pub kind: TreeKind,
    pub depth: usize,
    pub is_open: bool,
    pub is_broken: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RequestMenu {
    pub drafts: Vec<RequestItem>,
    pub tree: Vec<TreeItem>,
    pub tabs: Vec<RequestItem>,
    pub active: Option<DocPath>,
    pub preview: Option<DocPath>,
}

impl RequestItem {
    pub fn is_in_conflict(&self) -> Option<Conflict> {
        self.draft.as_ref().and_then(|draft| draft.conflict)
    }
}

type Children<'a> = BTreeMap<Option<DocPath>, BTreeSet<DocPath>>;

fn is_in_the_tree(path: &DocPath) -> bool {
    match path.kind() {
        DocKind::Collection | DocKind::Folder => true,
        DocKind::Request => !path.is_unsaved() && path.enclosing_group().is_some(),
        DocKind::Workspace
        | DocKind::Globals
        | DocKind::Environment
        | DocKind::Flow
        | DocKind::Layout
        | DocKind::Nft
        | DocKind::LoadTest => false,
    }
}

fn name_in_the_order(path: &DocPath) -> String {
    match path.kind() {
        DocKind::Collection => format!("collections/{}", path.file_stem()),
        DocKind::Request => format!("{}.yaml", path.file_stem()),
        _ => path.file_stem().to_owned(),
    }
}

fn open_groups_around(workspace: &mut WorkspaceState, path: &DocPath) {
    let mut above = path.enclosing_group();
    while let Some(group) = above {
        above = group.enclosing_group();
        if !workspace.open_folders.contains(&group) {
            workspace.open_folders.push(group);
        }
    }
}

impl State {
    fn request_item(&self, path: &DocPath) -> RequestItem {
        let document = self.sheet(path).map(|sheet| sheet.document);
        let (name, method) = match document {
            Some(Document::Request(request)) => {
                let has_a_name = !request.name.is_empty() || path.is_unsaved();
                let name = if has_a_name {
                    request.name.clone()
                } else {
                    path.file_stem().to_owned()
                };
                (name, request.method.clone())
            }
            Some(_) | None => (path.file_stem().to_owned(), String::new()),
        };
        RequestItem {
            path: path.clone(),
            name,
            method,
            draft: self.draft_view(path),
            problem: match self.documents.get(path) {
                Some(Entry::Broken(error)) => Some(error.clone()),
                Some(Entry::Ready(_)) | None => None,
            },
        }
    }

    fn order_in(&self, group: Option<&DocPath>) -> Vec<String> {
        let workspace = DocPath::workspace();
        let ready = self.ready(group.unwrap_or(&workspace));
        match ready.map(|ready| &ready.loaded.document) {
            Some(Document::Workspace(workspace)) => workspace.order.clone(),
            Some(Document::Collection(group) | Document::Folder(group)) => group.order.clone(),
            Some(_) | None => Vec::new(),
        }
    }

    fn title_of(&self, path: &DocPath) -> String {
        let sheet = self.sheet(path);
        let title = sheet.map_or(path.file_stem(), |sheet| sheet.document.title(path));
        title.to_owned()
    }

    fn add_rows_of(
        &self,
        group: Option<&DocPath>,
        depth: usize,
        shows_all: bool,
        children: &Children<'_>,
        rows: &mut Vec<TreeItem>,
    ) {
        let Some(inside) = children.get(&group.cloned()) else {
            return;
        };
        let order = self.order_in(group);
        let mut sorted: Vec<(usize, String, &DocPath)> = inside
            .iter()
            .map(|path| {
                let name = name_in_the_order(path);
                let place = order.iter().position(|known| *known == name);
                (place.unwrap_or(usize::MAX), self.title_of(path), path)
            })
            .collect();
        sorted.sort_by_cached_key(|(place, title, path)| {
            (*place, title.to_lowercase(), (*path).clone())
        });
        for (_, title, path) in sorted {
            let kind = match path.kind() {
                DocKind::Collection => TreeKind::Collection,
                DocKind::Folder => TreeKind::Folder,
                _ => TreeKind::Request {
                    method: self.request_item(path).method,
                },
            };
            let is_open = self.workspace.open_folders.contains(path);
            rows.push(TreeItem {
                path: path.clone(),
                title,
                kind,
                depth,
                is_open,
                is_broken: matches!(self.documents.get(path), Some(Entry::Broken(_))),
            });
            if is_open || shows_all {
                self.add_rows_of(Some(path), depth + 1, shows_all, children, rows);
            }
        }
    }

    fn tree(&self, shows_all: bool) -> Vec<TreeItem> {
        let mut children = Children::new();
        for path in self.documents.keys().filter(|path| is_in_the_tree(path)) {
            let mut path = path.clone();
            loop {
                let above = path.enclosing_group();
                let is_new = children.entry(above.clone()).or_default().insert(path);
                match above {
                    Some(above) if is_new => path = above,
                    Some(_) | None => break,
                }
            }
        }
        let mut rows = Vec::new();
        self.add_rows_of(None, 0, shows_all, &children, &mut rows);
        rows
    }

    fn free_collection(&self, stem: &FileStem) -> Option<DocPath> {
        let wanted = DocPath::collection(stem);
        let folder = clash_key(&format!("collections/{stem}/"));
        let known = self.documents.keys();
        let mut known = known.chain(self.values_without_a_document.keys());
        let is_taken = known.any(|path| clash_key(path.as_str()).starts_with(&folder));
        (!is_taken).then_some(wanted)
    }

    fn free_path(
        &self,
        first: &str,
        path_of: impl Fn(&FileStem) -> Option<DocPath>,
    ) -> Result<DocPath, SessionError> {
        let taken = self.taken_files();
        let first = FileStem::from_name(first)?;
        let path = super::environments::numbered(&first)
            .filter_map(|stem| path_of(&stem))
            .find(|path| !taken.contains(&clash_key(path.as_str())));
        Ok(path.expect("numbers never run out before file names do"))
    }
}

impl WorkspaceSession {
    pub fn request_menu(&self) -> RequestMenu {
        let state = self.state();
        let nothing_open = TabSet::default();
        let tabs = state.workspace.open_tabs.get(&TabMenu::Request);
        let tabs = tabs.unwrap_or(&nothing_open);
        let drafts = state.drafts.keys();
        let item = |path: &DocPath| state.request_item(path);
        RequestMenu {
            drafts: drafts
                .filter(|path| path.kind() == DocKind::Request)
                .map(item)
                .collect(),
            tree: state.tree(false),
            tabs: tabs.tabs.iter().map(item).collect(),
            active: tabs.active.clone(),
            preview: tabs.preview.clone(),
        }
    }

    pub fn request_groups(&self) -> Vec<TreeItem> {
        let rows = self.state().tree(true).into_iter();
        rows.filter(|row| !matches!(row.kind, TreeKind::Request { .. }))
            .collect()
    }

    pub fn title_of(&self, path: &DocPath) -> String {
        self.state().title_of(path)
    }

    pub fn titles_above(&self, path: &DocPath) -> Vec<String> {
        let state = self.state();
        let mut titles = Vec::new();
        let mut above = path.enclosing_group();
        while let Some(group) = above {
            titles.push(state.title_of(&group));
            above = group.enclosing_group();
        }
        titles.reverse();
        titles
    }

    pub fn request_item(&self, path: &DocPath) -> Option<RequestItem> {
        let state = self.state();
        state.knows(path).then(|| state.request_item(path))
    }

    pub fn preview_tab(&self, menu: TabMenu, path: &DocPath) {
        self.change_tabs(|workspace| tabs::open_as_a_preview(workspace, menu, path));
    }

    pub fn keep_tab(&self, menu: TabMenu, path: &DocPath) {
        self.change_tabs(|workspace| tabs::keep(workspace, menu, path));
    }

    pub fn show_groups_around(&self, path: &DocPath) {
        self.change_tabs(|workspace| open_groups_around(workspace, path));
    }

    pub fn open_group(&self, path: &DocPath, is_open: bool) {
        self.change_tabs(|workspace| {
            workspace.open_folders.retain(|open| open != path);
            if is_open {
                workspace.open_folders.push(path.clone());
            }
        });
    }

    pub fn create_request(&self) -> DocPath {
        let now = self.app.clock.now();
        let path = {
            let mut state = self.state();
            let stem = FileStem::parse(FIRST_STEM).expect("a word is a usable name");
            let mut stems = super::environments::numbered(&stem);
            let path = stems
                .find_map(|stem| {
                    let path = DocPath::unsaved_request(&stem);
                    (!state.drafts.contains_key(&path)).then_some(path)
                })
                .expect("numbers never run out before file names do");
            let draft = Draft {
                path: path.clone(),
                branch: state.head.branch.clone(),
                base: None,
                changed_at: now,
                typed_over_scripts: BTreeSet::new(),
                document: Document::Request(Box::<Request>::default()),
            };
            state.put_draft(OpenDraft {
                draft,
                edited: SecretMap::new(),
                without_a_place: SecretMap::new(),
                revision: 0,
                written: 0,
            });
            state.change_workspace(|workspace| {
                tabs::open(workspace, TabMenu::Request, &path);
            });
            path
        };
        self.tell(Notice::DraftChanged(path.clone()));
        self.tell(Notice::TabsChanged);
        path
    }

    pub fn create_collection(
        &self,
        name: &NewName,
        actor: &Actor,
    ) -> Result<DocPath, SessionError> {
        let collection = Group {
            name: name.as_str().to_owned(),
            ..Group::default()
        };
        self.work_on_this_branch(|notices| {
            if self.follow_git(notices) {
                return Err(SessionError::BranchMoved);
            }
            self.check_title_is_free(DocKind::Collection, name, None)?;
            let path = {
                let state = self.state();
                state.free_path(name.as_str(), |stem| state.free_collection(stem))?
            };
            let job = Job {
                path: path.clone(),
                document: Document::Collection(collection),
                edited: SecretMap::new(),
                typed_over_scripts: BTreeSet::new(),
                base: None,
                answers: Answers::default(),
            };
            self.put_unasked(job, None, notices)?;
            self.record_save(&path, None, actor, notices);
            self.state()
                .change_workspace(|workspace| workspace.open_folders.push(path.clone()));
            let _ = self.write_what_waits(notices);
            Ok(path)
        })
    }

    pub fn save_new_request(
        &self,
        path: &DocPath,
        group: &DocPath,
        name: &NewName,
        answers: &Answers,
        actor: &Actor,
    ) -> Result<(SaveOutcome, Option<DocPath>), SessionError> {
        self.work_on_this_branch(|notices| {
            if self.follow_git(notices) {
                return Err(SessionError::BranchMoved);
            }
            let (open, target) = {
                let state = self.state();
                let Some(open) = state.drafts.get(path).cloned() else {
                    return Ok((SaveOutcome::NothingToSave, None));
                };
                state.expect_ready(group)?;
                let target = state.free_path(name.as_str(), |stem| group.request_in(stem).ok())?;
                (open, target)
            };
            let mut document = open.draft.document.clone();
            super::environments::set_title(&mut document, name)?;
            let job = Job {
                path: target.clone(),
                document,
                edited: open.edited.clone(),
                typed_over_scripts: BTreeSet::new(),
                base: None,
                answers: answers.clone(),
            };
            match self.put(job, notices) {
                Ok(written) => {
                    self.move_the_draft(&open, &target);
                    self.record_save(&target, None, actor, notices);
                    notices.push(Notice::DraftChanged(path.clone()));
                    notices.push(Notice::TabsChanged);
                    let _ = self.write_what_waits(notices);
                    let saved = SaveOutcome::Saved {
                        labelled: written.passed.labelled,
                        moved_to: written.passed.moved_to,
                    };
                    Ok((saved, Some(target)))
                }
                Err(Stopped::Outcome(outcome)) => Ok((outcome, None)),
                Err(Stopped::Failed(error)) => Err(error),
            }
        })
    }

    fn move_the_draft(&self, saved: &OpenDraft, target: &DocPath) {
        let from = &saved.draft.path;
        let mut state = self.state();
        let base = state.ready(target).map(|ready| ready.loaded.hash);
        let name = state.title_of(target);
        let typed_since = state
            .drop_draft(from)
            .filter(|now| now.revision != saved.revision);
        if let Some(mut now) = typed_since {
            now.draft.path.clone_from(target);
            now.draft.base = base;
            if let Document::Request(request) = &mut now.draft.document {
                request.name = name;
            }
            state.put_draft(now);
        }
        state.change_workspace(|workspace| {
            tabs::rename(workspace, from, target);
            open_groups_around(workspace, target);
        });
    }
}
