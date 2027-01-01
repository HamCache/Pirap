use std::collections::{BTreeMap, BTreeSet};

use pirap_domain::request::Request;
use pirap_domain::{Actor, DocKind, DocPath, Document, Event, FileStem, Group, SecretMap};

use super::super::request_menu::open_groups_around;
use super::super::saving::Job;
use super::super::{NewName, Notice, SessionError, State, WorkspaceSession};
use super::plan::{Groups, Regrouped, Relocation, Task, as_read, with_removals};
use super::{MovePreview, Moved, Place, TreeDeletion, TreeError, check_is_in_the_tree};
use crate::ports::ManyChanges;
use crate::save_guard::Answers;
use crate::tabs;

struct PlannedDeletion {
    documents: Vec<DocPath>,
    changes: ManyChanges,
    groups: BTreeMap<DocPath, Regrouped>,
}

impl WorkspaceSession {
    pub fn create_collection(&self, name: &NewName, actor: &Actor) -> Result<DocPath, TreeError> {
        self.create_in_tree(DocKind::Collection, None, name, actor)
    }

    pub fn create_folder(
        &self,
        into: &DocPath,
        name: &NewName,
        actor: &Actor,
    ) -> Result<DocPath, TreeError> {
        self.create_in_tree(DocKind::Folder, Some(into), name, actor)
    }

    pub fn create_request(
        &self,
        into: &DocPath,
        name: &NewName,
        actor: &Actor,
    ) -> Result<DocPath, TreeError> {
        self.create_in_tree(DocKind::Request, Some(into), name, actor)
    }

    fn create_in_tree(
        &self,
        kind: DocKind,
        into: Option<&DocPath>,
        name: &NewName,
        actor: &Actor,
    ) -> Result<DocPath, TreeError> {
        self.work_on_this_branch(|notices| {
            if self.follow_git(notices) {
                return Err(SessionError::BranchMoved.into());
            }
            let path = {
                let state = self.state();
                if let Some(into) = into {
                    check_is_in_the_tree(into)?;
                    if into.kind() == DocKind::Request {
                        return Err(TreeError::OutsideACollection);
                    }
                    if !state.knows_in_the_tree(into) {
                        return Err(SessionError::NotOpen(into.clone()).into());
                    }
                }
                state.check_name_is_free(kind, into, name.as_str(), None)?;
                state.free_path(kind, into, FileStem::numbered(name.as_str())?)?
            };
            let document = self.state().with_presets(named(kind, name), &path);
            self.put_unasked(new_file(&path, document), None, notices)?;
            self.record_save(&path, None, actor, notices);
            self.state().change_workspace(|workspace| {
                open_groups_around(workspace, &path);
                if kind != DocKind::Request {
                    workspace.open_folders.push(path.clone());
                }
            });
            notices.push(Notice::TabsChanged);
            self.write_what_waits(notices)?;
            Ok(path)
        })
    }

    pub fn rename_in_tree(
        &self,
        path: &DocPath,
        name: &NewName,
        actor: &Actor,
    ) -> Result<(), TreeError> {
        self.work_on_this_branch(|notices| {
            if self.follow_git(notices) {
                return Err(SessionError::BranchMoved.into());
            }
            check_is_in_the_tree(path)?;
            let has_a_file = {
                let state = self.state();
                if !state.knows_in_the_tree(path) {
                    return Err(SessionError::NotOpen(path.clone()).into());
                }
                let into = path.enclosing_group();
                state.check_name_is_free(path.kind(), into.as_ref(), name.as_str(), Some(path))?;
                state.documents.contains_key(path)
            };
            if has_a_file {
                self.rename_document(path, name, actor, notices)?;
            } else {
                let job = new_file(path, named(path.kind(), name));
                self.put_unasked(job, None, notices)?;
                self.record_save(path, None, actor, notices);
            }
            Ok(())
        })
    }

    pub fn preview_duplicate(
        &self,
        item: &DocPath,
        name: &NewName,
        place: Option<&Place>,
    ) -> Result<MovePreview, TreeError> {
        let plan = self.state().plan(Task::Copy(name), item, place)?;
        Ok(plan.map(|plan| plan.told).unwrap_or_default())
    }

    pub fn duplicate_in_tree(
        &self,
        item: &DocPath,
        name: &NewName,
        place: Option<&Place>,
        actor: &Actor,
    ) -> Result<Moved, TreeError> {
        self.work_on_this_branch(|notices| {
            if self.follow_git(notices) {
                return Err(SessionError::BranchMoved.into());
            }
            self.check_name_is_no_secret(name, notices)?;
            let plan = self.state().plan(Task::Copy(name), item, place)?;
            let plan = plan.ok_or_else(|| SessionError::NotOpen(item.clone()))?;
            self.change_many(plan.changes, notices)?;
            let relocation = plan.relocation;
            let path = relocation.to.clone();
            let groups = Relocation {
                item: path.clone(),
                ..relocation
            };
            let documents = plan.documents.iter();
            let new = documents.filter_map(|old| old.moved_with(item, &path));
            self.follow_relocation(&groups, &new.collect::<Vec<_>>(), notices);
            self.record_new_variables(&groups, actor, notices);
            self.record_save(&path, None, actor, notices);
            Ok(Moved {
                path,
                told: plan.told,
                undo: None,
            })
        })
    }

    fn check_name_is_no_secret(
        &self,
        name: &NewName,
        notices: &mut Vec<Notice>,
    ) -> Result<(), SessionError> {
        self.reload_unread_secrets(notices);
        if let Some(error) = self.state().unread_secrets() {
            return Err(SessionError::SecretsUnread(error.clone()));
        }
        if self.privacy().finds_a_secret_in(None, name.as_str()) {
            Err(SessionError::NameLooksSecret)
        } else {
            Ok(())
        }
    }

    pub fn preview_tree_deletion(&self, item: &DocPath) -> Result<TreeDeletion, TreeError> {
        check_is_in_the_tree(item)?;
        let (documents, mut deletion) = {
            let state = self.state();
            if !state.knows_in_the_tree(item) {
                return Err(SessionError::NotOpen(item.clone()).into());
            }
            let documents = state.documents_of(item);
            let mut deletion = TreeDeletion::default();
            let groups = documents.iter().flat_map(|path| path.groups_around());
            let all: BTreeSet<DocPath> = documents.iter().cloned().chain(groups).collect();
            for path in all.iter().filter(|path| item.holds(path)) {
                match path.kind() {
                    DocKind::Request => deletion.requests += 1,
                    _ => deletion.folders += 1,
                }
            }
            for ready in documents.iter().filter_map(|path| state.ready(path)) {
                let secrets = ready.loaded.secrets.keys();
                deletion.secrets += secrets.filter(|slot| slot.holds_a_secret()).count();
                deletion.script_values += ready.loaded.locals.len();
            }
            let drafts = state.drafts.keys();
            deletion.drafts = drafts
                .filter(|path| *path == item || item.holds(path))
                .count();
            (documents, deletion)
        };
        let elsewhere = self.git.on_other_branches(&documents);
        deletion.keeps_private_files = !elsewhere.is_ok_and(|there| there.is_empty());
        Ok(deletion)
    }

    pub fn delete_in_tree(&self, item: &DocPath, actor: &Actor) -> Result<(), TreeError> {
        self.work_on_this_branch(|notices| {
            if self.follow_git(notices) {
                return Err(SessionError::BranchMoved.into());
            }
            check_is_in_the_tree(item)?;
            let PlannedDeletion {
                documents,
                changes,
                groups,
            } = self.plan_deletion(item)?;
            let elsewhere = self.git.on_other_branches(&documents);
            let elsewhere = elsewhere.unwrap_or_else(|_| documents.iter().cloned().collect());
            let changes = with_removals(changes, &documents, &elsewhere);
            self.change_many(changes, notices)?;
            self.forget_what_was_deleted(item, &documents, groups, notices);
            let document = item.clone();
            self.record_now(actor, |_| Event::Deleted { document }, notices);
            let _ = self.write_what_waits(notices);
            Ok(())
        })
    }

    fn plan_deletion(&self, item: &DocPath) -> Result<PlannedDeletion, TreeError> {
        let state = self.state();
        let documents = state.documents_of(item);
        if documents.is_empty() {
            return Err(SessionError::NotOpen(item.clone()).into());
        }
        let mut changes = ManyChanges::default();
        for path in &documents {
            let ready = state.expect_ready(path)?;
            changes.as_read.push(as_read(path, &ready));
        }
        let mut groups = Groups::default();
        groups.take_out(&state, item.enclosing_group().as_ref(), item)?;
        let groups = groups.write_into(&mut changes, &state.finder)?;
        Ok(PlannedDeletion {
            documents,
            changes,
            groups,
        })
    }

    fn forget_what_was_deleted(
        &self,
        item: &DocPath,
        documents: &[DocPath],
        groups: BTreeMap<DocPath, Regrouped>,
        notices: &mut Vec<Notice>,
    ) {
        let is_gone = |path: &DocPath| path == item || item.holds(path);
        let drafts: Vec<DocPath> = {
            let mut state = self.state();
            let drafts = state.drafts.keys();
            let drafts: Vec<DocPath> = drafts.filter(|path| is_gone(path)).cloned().collect();
            for path in &drafts {
                state.drop_draft(path);
            }
            state.change_workspace(|workspace| {
                tabs::close_missing(workspace, |tab| !is_gone(tab));
                workspace.open_folders.retain(|path| !is_gone(path));
                workspace.opened_last_first.retain(|path| !is_gone(path));
            });
            drafts
        };
        let only_the_groups = Relocation {
            item: item.clone(),
            to: item.clone(),
            renames: BTreeMap::new(),
            groups,
        };
        self.follow_relocation(&only_the_groups, documents, notices);
        self.forbid_the_vault_to_a_deleted(item, notices);
        notices.extend(drafts.into_iter().map(Notice::DraftChanged));
        notices.push(Notice::TabsChanged);
    }
}

impl State {
    fn with_presets(&self, mut document: Document, path: &DocPath) -> Document {
        let Document::Request(request) = &mut document else {
            return document;
        };
        let (mut method, mut url) = (None, None);
        for path in path.groups_around() {
            let saved = self
                .ready(&path)
                .and_then(|ready| ready.loaded.document.group());
            if let Some(group) = saved {
                let named = group.presets.method.as_ref();
                let named = named.filter(|method| !method.trim().is_empty());
                method = method.or(named);
                url = url.or(group.presets.url.as_ref());
            }
        }
        if let Some(method) = method {
            request.method.clone_from(method);
        }
        if let Some(url) = url {
            request.url.clone_from(url);
        }
        document
    }
}

fn named(kind: DocKind, name: &NewName) -> Document {
    let name = name.as_str().to_owned();
    let group = |name| Group {
        name,
        ..Group::default()
    };
    match kind {
        DocKind::Collection => Document::Collection(group(name)),
        DocKind::Request => Document::Request(Box::new(Request {
            name,
            ..Request::default()
        })),
        _ => Document::Folder(group(name)),
    }
}

fn new_file(path: &DocPath, document: Document) -> Job {
    Job {
        path: path.clone(),
        document,
        edited: SecretMap::new(),
        typed_over_scripts: BTreeSet::new(),
        scripts_wrote_last: BTreeSet::new(),
        base: None,
        answers: Answers::default(),
    }
}
