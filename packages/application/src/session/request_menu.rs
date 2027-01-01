use std::collections::BTreeSet;
use std::sync::Arc;

use pirap_domain::request::Request;
use pirap_domain::{
    Actor, BranchKey, DocKind, DocPath, Document, Draft, FileStem, SecretMap, TabMenu, TabSet,
    WorkspaceState,
};

use super::saving::{Job, Stopped};
use super::{
    Conflict, DraftView, Entry, NewName, Notice, OpenDraft, SaveOutcome, SessionError, State,
    TreeItem, TreeKind, WorkspaceSession,
};
use crate::ports::StoreError;
use crate::save_guard::Answers;
use crate::secret_fields::LeftWithAuth;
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

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RequestMenu {
    pub drafts: Vec<RequestItem>,
    pub tree: Arc<Vec<TreeItem>>,
    pub tabs: Vec<RequestItem>,
    pub active: Option<DocPath>,
    pub preview: Option<DocPath>,
}

impl RequestItem {
    pub fn is_in_conflict(&self) -> Option<Conflict> {
        self.draft.as_ref().and_then(|draft| draft.conflict)
    }
}

pub(super) fn open_groups_around(workspace: &mut WorkspaceState, path: &DocPath) {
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
            Some(_) | None => (self.title_of(path), String::new()),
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

    pub(super) fn title_of(&self, path: &DocPath) -> String {
        let sheet = self.sheet(path);
        let title = sheet.map_or(path.file_stem(), |sheet| sheet.document.title(path));
        title.to_owned()
    }
}

impl WorkspaceSession {
    pub fn request_menu(&self) -> RequestMenu {
        let mut state = self.state();
        let tree = state.shown_tree();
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
            tree,
            tabs: tabs.tabs.iter().map(item).collect(),
            active: tabs.active.clone(),
            preview: tabs.preview.clone(),
        }
    }

    pub fn request_groups(&self) -> Vec<TreeItem> {
        let mut groups = self.tree();
        groups.retain(|item| !matches!(item.kind, TreeKind::Request { .. }));
        groups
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
        self.change_tabs(|workspace| {
            tabs::open_as_a_preview(workspace, menu, path);
            workspace.was_opened(path);
        });
    }

    pub fn keep_tab(&self, menu: TabMenu, path: &DocPath) {
        self.change_tabs(|workspace| tabs::keep(workspace, menu, path));
    }

    pub fn show_groups_around(&self, path: &DocPath) {
        self.change_tabs(|workspace| open_groups_around(workspace, path));
    }

    pub fn start_request(&self) -> DocPath {
        self.start_with(Request::default())
    }

    pub(super) fn start_with(&self, request: Request) -> DocPath {
        let now = self.app.clock.now();
        let path = {
            let mut state = self.state();
            let mut stems = FileStem::numbered(FIRST_STEM).expect("a word is a usable name");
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
                scripts_wrote_last: BTreeSet::new(),
                document: Document::Request(Box::new(request)),
            };
            state.put_draft(OpenDraft {
                draft,
                edited: SecretMap::new(),
                without_a_place: SecretMap::new(),
                left_with_auth: LeftWithAuth::default(),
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

    pub fn save_new_request(
        &self,
        path: &DocPath,
        group: &DocPath,
        name: &NewName,
        answers: &Answers,
        actor: &Actor,
    ) -> Result<(SaveOutcome, Option<DocPath>), SessionError> {
        self.save_new_request_on(&self.current_branch(), path, group, name, answers, actor)
    }

    pub fn save_new_request_on(
        &self,
        asked_on: &BranchKey,
        path: &DocPath,
        group: &DocPath,
        name: &NewName,
        answers: &Answers,
        actor: &Actor,
    ) -> Result<(SaveOutcome, Option<DocPath>), SessionError> {
        self.work_on(asked_on, |notices| {
            if self.follow_git(notices) {
                return Err(SessionError::BranchMoved);
            }
            let (open, target) = {
                let state = self.state();
                let Some(open) = state.drafts.get(path).cloned() else {
                    return Ok((SaveOutcome::NothingToSave, None));
                };
                state.expect_ready(group)?;
                let stems = FileStem::numbered(name.as_str())?;
                let target = state
                    .free_path(DocKind::Request, Some(group), stems)
                    .map_err(|_| SessionError::NotOpen(group.clone()))?;
                (open, target)
            };
            let mut document = open.draft.document.clone();
            super::environments::set_title(&mut document, name)?;
            let job = Job {
                path: target.clone(),
                document,
                edited: open.edited.clone(),
                typed_over_scripts: BTreeSet::new(),
                scripts_wrote_last: BTreeSet::new(),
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
        state.follow_to(from, Some(target));
        state.change_workspace(|workspace| {
            tabs::rename(workspace, from, target);
            open_groups_around(workspace, target);
        });
    }
}
