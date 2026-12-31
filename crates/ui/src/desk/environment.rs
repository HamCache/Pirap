use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use gpui_kit::{ClipboardItem, Context, SharedString, Window};
use pirap_application::ports::FoundFile;
use pirap_application::save_guard::{Answer, Answers, Finding, Remedy};
use pirap_application::session::{
    Conflict, Deletion, DocumentSummary, DocumentView, EditPlace, Landed, NewName, SaveOutcome,
    SessionError, SourceState, SourceView, WorkspaceSession,
};
use pirap_application::{self as application, FieldPlace, RowValue};
use pirap_domain::env_file::{ExportFormat, ExportRow as ExportedRow, Sensitivity};
use pirap_domain::{
    Actor, DocPath, ImportKind, Origin, SecretValue, TabMenu, VarName, WorkspaceRoot,
};

use super::import::Importing;
use super::sight::{Exported, Question, Sight};
use super::trouble::NewerDraft;
use super::{Desk, trouble};
use crate::model::{
    Access, Change, Deleting, Edit, EnvironmentItem, EnvironmentModel, EnvironmentNotice,
    ExportModel, ExportProblem, ExportRow, ExportedAs, GuardModel, GuardedValue, Kept, Leak,
    NewVariable, Original, Saved, Shown, Source, VariableEdit, VariableKind, VariableRow,
    as_written, document_name,
};
use crate::parts::Toast;
use crate::screens::branch_name;
use crate::text::Msg;

pub(super) struct EnvironmentDesk {
    shown: Option<DocPath>,
    pub notice: Option<EnvironmentNotice>,
    later: BTreeSet<(DocPath, String, usize)>,
    pub import: Option<Importing>,
    guard: Option<Guarding>,
    export: Option<Exporting>,
    leak: Option<Leak>,
    deleting: Option<Deleting>,
    newer_drafts: BTreeSet<(String, DocPath)>,
    sight: Sight,
    looks: u64,
    last_look: u64,
    pub found: Vec<(ImportKind, PathBuf, SharedString)>,
    pub asked: u64,
}

struct Guarding {
    document: DocPath,
    findings: Vec<Finding>,
    answers: Answers,
}

struct Exporting {
    what: Exported,
    problem: Option<ExportProblem>,
}

#[derive(Clone, Copy)]
enum Answered {
    NotAsked,
    AsTyped,
    AllNotSecret,
    Labelled,
}

pub(super) fn place_name(place: &FieldPlace) -> SharedString {
    match place {
        FieldPlace::Variable(name) => name.clone(),
        FieldPlace::Header { header, .. } => header.clone(),
        FieldPlace::Auth { field } | FieldPlace::Script { field } | FieldPlace::Other { field } => {
            field.clone()
        }
    }
    .into()
}

fn variable_row(row: &application::VariableRow, edited: &BTreeSet<String>) -> VariableRow {
    let (value, kind) = match &row.value {
        RowValue::Plain(text) => (Shown::Plain(text.into()), VariableKind::Normal),
        RowValue::FromScript(text) => (Shown::Plain(text.into()), VariableKind::ThisMacOnly),
        RowValue::Secret {
            is_on_this_computer: true,
        } => (Shown::Hidden, VariableKind::Secret),
        RowValue::Secret {
            is_on_this_computer: false,
        } => (Shown::Missing, VariableKind::Secret),
    };
    let source = match (&row.origin, kind) {
        _ if row.is_from_script => Source::Script,
        (_, VariableKind::ThisMacOnly) => Source::Script,
        (Origin::Typed, _) => Source::Typed,
        (Origin::Script, VariableKind::Secret) => Source::ScriptLabelled,
        (Origin::Script, VariableKind::Normal) => Source::ScriptSaved,
        (Origin::Imported(kind), _) => {
            let name = crate::screens::import_name(kind).into();
            Source::File(kind.clone(), name)
        }
    };
    VariableRow {
        is_edited: edited.contains(row.name.as_str()),
        name: row.name.clone(),
        value,
        kind,
        source,
        is_from_script: row.is_from_script,
        is_in_the_file: row.is_in_the_file,
        is_off: !row.enabled,
    }
}

fn export_row(row: &ExportedRow) -> ExportRow {
    let text = || {
        let value = row.value.as_ref();
        SharedString::from(value.map_or_else(String::new, |value| value.expose().to_owned()))
    };
    ExportRow {
        name: row.name.clone(),
        value: match row.sensitivity {
            Sensitivity::Secret => ExportedAs::Secret {
                has_value: row.value.is_some(),
            },
            Sensitivity::LooksSecret => ExportedAs::LikelyCredential,
            Sensitivity::Plain if row.is_local => ExportedAs::ThisMacOnly(text()),
            Sensitivity::Plain => ExportedAs::Normal(text()),
        },
    }
}

impl EnvironmentDesk {
    pub fn new(sight: Sight, found: Vec<FoundFile>, root: &WorkspaceRoot) -> Self {
        Self {
            shown: sight.shown.clone(),
            sight,
            looks: 0,
            last_look: 0,
            notice: None,
            later: BTreeSet::new(),
            import: None,
            guard: None,
            export: None,
            leak: None,
            deleting: None,
            newer_drafts: BTreeSet::new(),
            found: found
                .into_iter()
                .filter_map(|found| match found {
                    FoundFile::OpenApi(_) => None,
                    FoundFile::Variables { kind, path } => {
                        let inside = path.strip_prefix(root.as_path()).unwrap_or(&path);
                        let shown = inside.display().to_string().into();
                        Some((kind, path, shown))
                    }
                })
                .collect(),
            asked: 0,
        }
    }

    fn ask_to_delete(&mut self, document: &DocPath, files: Deletion) {
        let mut known = self.sight.overview.environments.iter();
        self.deleting = known
            .find(|summary| summary.path == *document)
            .map(|summary| Deleting {
                document: document.clone(),
                title: summary.title.clone().into(),
                edits: summary.draft.as_ref().map_or(0, |draft| draft.changes),
                files,
            });
    }

    pub fn drafts(&self) -> impl Iterator<Item = DocPath> {
        let all = self.sight.overview.environments.iter();
        all.filter(|summary| summary.draft.is_some())
            .map(|summary| summary.path.clone())
    }

    pub fn title(&self, document: &DocPath) -> SharedString {
        let mut known = self.sight.overview.environments.iter();
        known.find(|summary| summary.path == *document).map_or_else(
            || document_name(document),
            |summary| summary.title.clone().into(),
        )
    }

    pub fn newer_draft(&mut self, newer: NewerDraft) {
        self.newer_drafts
            .insert((newer.branch_folder, newer.document));
    }

    fn has_a_newer_draft(&self, document: &DocPath) -> bool {
        let folder = self.sight.overview.head.branch.directory_name();
        self.newer_drafts.contains(&(folder, document.clone()))
    }

    pub fn forget_what_was_done(&mut self) {
        self.notice = None;
    }

    fn look_at(&mut self, document: Option<DocPath>) {
        if self.shown != document {
            self.notice = None;
            let import = self.import.take();
            self.import = import.and_then(|import| import.moved_to(document.as_ref()));
            self.guard = None;
            self.export = None;
            self.leak = None;
            self.deleting = None;
        }
        self.shown = document;
    }

    fn question(&self) -> Question {
        Question {
            shown: self.shown.clone(),
            export: self.export.as_ref().map(|export| export.what.clone()),
        }
    }

    fn see(&mut self, sight: Sight) {
        let is_gone = |shown: &DocPath| {
            let mut known = sight.overview.environments.iter();
            !known.any(|summary| summary.path == *shown)
        };
        if self.shown.as_ref().is_none_or(is_gone) {
            self.look_at(sight.shown.clone());
        }
        self.sight = sight;
    }

    fn view(&self) -> Option<&DocumentView> {
        let view = self.sight.view.as_ref();
        view.filter(|view| Some(&view.summary.path) == self.shown.as_ref())
    }

    fn model(&self, root: &WorkspaceRoot) -> EnvironmentModel {
        let view = self.view();
        let draft = view.and_then(|view| view.summary.draft.as_ref());
        let overview = &self.sight.overview;
        let item = |summary: &DocumentSummary| EnvironmentItem {
            path: summary.path.clone(),
            title: summary.title.clone().into(),
            variables: summary.variables,
            needs_a_look: summary.problem.is_some()
                || summary.changed_sources > 0
                || summary.unconfirmed_sources > 0
                || self.sight.strays.contains_key(&summary.path)
                || self.has_a_newer_draft(&summary.path)
                || (summary.draft.as_ref()).is_some_and(|draft| draft.conflict.is_some()),
            access: if summary.problem.is_some() {
                Access::Unreadable
            } else if self.has_a_newer_draft(&summary.path) {
                Access::NewerDraft
            } else {
                Access::Free
            },
        };
        let strays = view.and_then(|view| self.sight.strays.get(&view.summary.path));
        let has_only_strays = strays.is_some() && self.sight.edited.is_empty();
        EnvironmentModel {
            is_loading: self.shown.is_some() && view.is_none(),
            items: overview.environments.iter().map(item).collect(),
            active: overview.active_environment.clone(),
            shown: self.shown.clone(),
            place: view.map(|view| view.place.clone()),
            edits: draft.map_or(0, |draft| if has_only_strays { 0 } else { draft.changes }),
            strays: strays.cloned().unwrap_or_default(),
            deleting: self.deleting.clone(),
            broken: view
                .filter(|_| draft.is_none())
                .and_then(|view| view.summary.problem.as_ref())
                .map(trouble::of_a_file),
            notice: view.and_then(|view| self.notice_of(view)),
            leak: self.leak.clone().filter(|_| draft.is_some()),
            rows: view
                .map(|view| view.rows.as_slice())
                .unwrap_or_default()
                .iter()
                .map(|row| variable_row(row, &self.sight.edited))
                .collect(),
            import: self.import.as_ref().map(|import| import.model(root)),
            guard: self.guard_model(),
            export: self.export_model(),
            found: self.found.clone(),
        }
    }

    fn take_refused_export(&mut self) -> Option<SessionError> {
        let (_, preview) = self.sight.export.as_ref()?;
        let Err(error @ SessionError::SecretsUnread(_)) = preview else {
            return None;
        };
        let error = error.clone();
        self.export.take().map(|_| error)
    }

    fn export_model(&self) -> Option<ExportModel> {
        let export = self.export.as_ref()?;
        let (what, preview) = self.sight.export.as_ref()?;
        let preview = preview.as_ref().ok()?;
        if what.document != export.what.document {
            return None;
        }
        let left_out: BTreeSet<&VarName> = preview.left_out.iter().map(|left| &left.name).collect();
        let is_written = |row: &&ExportedRow| !left_out.contains(&row.name);
        Some(ExportModel {
            format: what.format,
            with_secrets: what.with_secrets,
            rows: (preview.rows.iter())
                .filter(is_written)
                .map(export_row)
                .collect(),
            left_out: preview.left_out.clone(),
            problem: export.problem.clone(),
        })
    }

    fn notice_of(&self, view: &DocumentView) -> Option<EnvironmentNotice> {
        let conflict = view.summary.draft.as_ref().and_then(|draft| draft.conflict);
        let changed = || {
            view.sources.iter().find_map(|source| match source.state {
                SourceState::Changed { variables } => {
                    let key = (view.summary.path.clone(), source.path.clone(), variables);
                    (!self.later.contains(&key)).then(|| EnvironmentNotice::SourceChanged {
                        file: source.path.clone().into(),
                        variables,
                    })
                }
                SourceState::UpToDate
                | SourceState::Unconfirmed
                | SourceState::Missing
                | SourceState::Unreadable(_) => None,
            })
        };
        let asks = || {
            let mut sources = view.sources.iter();
            let waits = |source: &&SourceView| source.state == SourceState::Unconfirmed;
            sources
                .find(waits)
                .map(|source| EnvironmentNotice::SourceAsks {
                    key: source.key.clone(),
                    path: as_written(&source.path),
                })
        };
        let is_newer = self.has_a_newer_draft(&view.summary.path);
        match conflict {
            None if is_newer => Some(if view.summary.draft.is_some() {
                EnvironmentNotice::DraftNotKept
            } else {
                EnvironmentNotice::DraftIsNewer
            }),
            Some(Conflict::ChangedElsewhere) => Some(EnvironmentNotice::ChangedOutside),
            Some(Conflict::DeletedElsewhere) => Some(EnvironmentNotice::DeletedOutside),
            None if view.summary.draft.is_some() && view.summary.problem.is_some() => {
                Some(EnvironmentNotice::BrokenOutside)
            }
            None => self.notice.clone().or_else(asks).or_else(changed),
        }
    }

    fn guard_model(&self) -> Option<GuardModel> {
        let guard = self.guard.as_ref()?;
        let value = |finding: &Finding| GuardedValue {
            copy_of: finding.copy_of.as_ref().map(|holder| Original {
                variable: holder.variable.to_string().into(),
                environment: self.title(&holder.document),
            }),
            place: place_name(&finding.place),
            value: finding.text(),
            can_be_labelled: finding.remedy != Remedy::EditByHand,
        };
        Some(GuardModel {
            values: guard.findings.iter().map(value).collect(),
        })
    }
}

impl Desk {
    pub(super) fn refresh_environment(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.show_environments(window, cx);
        let Some(open) = &mut self.open else {
            return;
        };
        let desk = &mut open.environment;
        desk.looks += 1;
        let look = desk.looks;
        let question = desk.question();
        self.in_background(
            window,
            cx,
            move |session| Sight::of(session, question),
            move |desk, sight, window, cx| {
                let Some(environments) = desk.at_the_environments() else {
                    return;
                };
                if environments.last_look < look {
                    environments.last_look = look;
                    environments.see(sight);
                    if let Some(error) = environments.take_refused_export() {
                        desk.complain(&error, cx);
                    }
                    desk.show_environments(window, cx);
                }
            },
        );
    }

    pub(super) fn show_environments(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(open) = &self.open else {
            return;
        };
        let model = open.environment.model(open.session.root());
        let screen = self.shell.read(cx).environment.clone();
        screen.update(cx, |screen, cx| screen.set(model, window, cx));
        self.show_git(window, cx);
    }

    fn view_of(&self, document: &DocPath) -> Option<&DocumentView> {
        let view = self.open.as_ref()?.environment.view();
        view.filter(|view| view.summary.path == *document)
    }

    pub(super) fn at_the_environments(&mut self) -> Option<&mut EnvironmentDesk> {
        self.open.as_mut().map(|open| &mut open.environment)
    }

    pub(super) fn rename_environment(
        &mut self,
        document: DocPath,
        name: NewName,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.in_background(
            window,
            cx,
            move |session| session.rename_environment(&document, &name, &Actor::User),
            |desk, renamed, window, cx| {
                desk.name_was_used(renamed.is_ok(), window, cx);
                if let Err(error) = renamed {
                    desk.complain(&error, cx);
                }
                desk.refresh_environment(window, cx);
            },
        );
    }

    fn name_was_used(&self, is_kept: bool, window: &mut Window, cx: &mut Context<Self>) {
        let screen = self.shell.read(cx).environment.clone();
        screen.update(cx, |screen, cx| {
            if is_kept {
                screen.name_is_kept();
            } else {
                screen.name_is_refused(window, cx);
            }
        });
    }

    pub(super) fn duplicate_environment(
        &mut self,
        document: DocPath,
        name: NewName,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.in_background(
            window,
            cx,
            move |session| session.duplicate_environment(&document, &name, &Actor::User),
            |desk, copied, window, cx| {
                desk.name_was_used(copied.is_ok(), window, cx);
                match copied {
                    Ok(document) => desk.show_environment(document, window, cx),
                    Err(error) => desk.complain(&error, cx),
                }
            },
        );
    }

    pub(super) fn forget_script_value(
        &mut self,
        document: DocPath,
        name: VarName,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.change_environments(
            move |session| session.forget_script_value(&document, &name, &Actor::User),
            window,
            cx,
        );
    }

    fn change_environments(
        &mut self,
        change: impl FnOnce(&WorkspaceSession) -> Result<(), SessionError> + Send + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.in_background(window, cx, change, |desk, changed, window, cx| {
            if let Err(error) = changed {
                desk.complain(&error, cx);
            }
            desk.refresh_environment(window, cx);
        });
    }

    pub(super) fn ask_to_delete(
        &mut self,
        document: DocPath,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let asked = document.clone();
        self.in_background(
            window,
            cx,
            move |session| session.preview_deletion(&asked),
            move |desk, files, window, cx| match files {
                Ok(files) => {
                    if let Some(open) = &mut desk.open {
                        open.environment.ask_to_delete(&document, files);
                    }
                    desk.show_environments(window, cx);
                }
                Err(error) => desk.complain(&error, cx),
            },
        );
    }

    pub(super) fn leave_deletion(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(open) = &mut self.open {
            open.environment.deleting = None;
        }
        self.show_environments(window, cx);
    }

    pub(super) fn delete_environment(
        &mut self,
        document: DocPath,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let asked = (self.open.as_mut()).and_then(|open| open.environment.deleting.take());
        self.show_environments(window, cx);
        let name = asked.map_or_else(|| document_name(&document), |asked| asked.title);
        self.in_background(
            window,
            cx,
            move |session| session.delete_environment(&document, &Actor::User),
            move |desk, deleted, window, cx| {
                match deleted {
                    Ok(()) => {
                        let name = name.to_string();
                        desk.toast(Toast::Done(Msg::ToastEnvironmentDeleted { name }), cx);
                    }
                    Err(error) => desk.complain(&error, cx),
                }
                desk.refresh_environment(window, cx);
            },
        );
    }

    pub(super) fn use_environment(
        &mut self,
        document: Option<DocPath>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.in_background(
            window,
            cx,
            move |session| session.switch_environment(document.as_ref(), &Actor::User),
            |desk, switched, window, cx| {
                if let Err(error) = switched {
                    desk.complain(&error, cx);
                }
                desk.refresh_environment(window, cx);
            },
        );
    }

    pub(super) fn show_environment(
        &mut self,
        document: DocPath,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(open) = &mut self.open else {
            return;
        };
        open.session.open_tab(TabMenu::Environment, &document);
        open.environment.look_at(Some(document));
        self.refresh_environment(window, cx);
        self.flush(window, cx);
    }

    pub(super) fn create_environment(
        &mut self,
        name: NewName,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.in_background(
            window,
            cx,
            move |session| session.create_environment(&name, &Actor::User),
            |desk, created, window, cx| {
                desk.name_was_used(created.is_ok(), window, cx);
                match created {
                    Ok(document) => desk.show_environment(document, window, cx),
                    Err(error) => desk.complain(&error, cx),
                }
            },
        );
    }

    fn edit(
        &mut self,
        document: &DocPath,
        place: Option<&EditPlace>,
        edit: application::VariableEdit,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(open) = &mut self.open else {
            return true;
        };
        open.environment.notice = None;
        let edited = match place {
            Some(place) => open.session.edit_variable_at(place, edit),
            None => {
                let edited = open.session.edit_variable(document, edit);
                edited.map(|()| Landed::OnTheShownBranch)
            }
        };
        match edited {
            Ok(Landed::OnTheShownBranch) => true,
            Ok(Landed::OnTheBranchItCameFrom) => {
                let branch = place.map(|place| branch_name(place.branch(), cx).to_string());
                let message = Msg::ToastTypedElsewhere {
                    name: open.environment.title(document).to_string(),
                    branch: branch.unwrap_or_default(),
                };
                self.toast(Toast::Done(message), cx);
                true
            }
            Err(error) => {
                self.complain(&error, cx);
                false
            }
        }
    }

    pub(super) fn keep_the_last_edit(&mut self, cx: &mut Context<Self>) {
        let screen = self.shell.read(cx).environment.clone();
        if let Some(edit) = screen.update(cx, |screen, cx| screen.last_edit(cx)) {
            let is_kept = self.keep_the_edit(edit, cx);
            screen.update(cx, |screen, _| {
                if is_kept {
                    screen.edit_is_kept();
                } else {
                    screen.edit_waits();
                }
            });
        }
    }

    pub(super) fn keep_the_edit(&mut self, edit: Edit, cx: &mut Context<Self>) -> bool {
        let Edit {
            document,
            place,
            change,
        } = edit;
        let place = place.as_ref();
        match change {
            Change::Variable { name, edit } => {
                let edit = match edit {
                    VariableEdit::Rename(to) => {
                        application::VariableEdit::Rename { from: name, to }
                    }
                    VariableEdit::Value(value) => {
                        application::VariableEdit::SetValue { name, value }
                    }
                    VariableEdit::Enabled(enabled) => {
                        application::VariableEdit::SetEnabled { name, enabled }
                    }
                    VariableEdit::Secret(true) => application::VariableEdit::LabelSecret(name),
                    VariableEdit::Secret(false) => {
                        application::VariableEdit::RemoveSecretLabel(name)
                    }
                    VariableEdit::Remove => application::VariableEdit::Remove(name),
                };
                self.edit(&document, place, edit, cx)
            }
            Change::Add(NewVariable { name, value }) => {
                let edit = application::VariableEdit::Add { name, value };
                self.edit(&document, place, edit, cx)
            }
            Change::Restore {
                removed,
                variable: NewVariable { name, value },
                is_secret,
            } => {
                let label = application::VariableEdit::LabelSecret(name.clone());
                let has_lost_its_value = is_secret && value.expose().is_empty();
                let (from, to) = (removed.to_string(), name.to_string());
                let message = if removed == name {
                    Msg::ToastRowRemoved { name: to }
                } else if has_lost_its_value {
                    Msg::ToastRenamedSecretRemoved { from, to }
                } else {
                    Msg::ToastRenamedRowRemoved { from, to }
                };
                let edit = application::VariableEdit::Add { name, value };
                let is_kept = self.edit(&document, place, edit, cx)
                    && (!is_secret || self.edit(&document, place, label, cx));
                if is_kept {
                    self.toast(Toast::Done(message), cx);
                }
                is_kept
            }
        }
    }

    pub(super) fn save_local_value(
        &mut self,
        document: DocPath,
        name: VarName,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let has_draft = self
            .view_of(&document)
            .is_some_and(|view| view.summary.draft.is_some());
        let edit = application::VariableEdit::KeepScriptValue(name);
        let is_kept = self.edit(&document, None, edit, cx);
        self.refresh_environment(window, cx);
        self.flush(window, cx);
        if is_kept && !has_draft {
            self.save_environment(document, window, cx);
        }
    }

    pub(super) fn reveal_secret(
        &mut self,
        document: DocPath,
        name: VarName,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let visit = self.shell.read(cx).environment.read(cx).visit();
        let (asked, wanted) = (document.clone(), name.clone());
        self.in_background(
            window,
            cx,
            move |session| session.reveal_secret(&asked, &wanted),
            move |desk, value, _, cx| match value {
                Ok(value) => {
                    let screen = desk.shell.read(cx).environment.clone();
                    screen.update(cx, |screen, cx| {
                        screen.reveal(&document, &name, value, visit, cx)
                    });
                }
                Err(error) => desk.complain(&error, cx),
            },
        );
    }

    pub(super) fn copy_variable(
        &mut self,
        document: DocPath,
        name: VarName,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(view) = self.view_of(&document) else {
            return;
        };
        let value = view.rows.iter().find(|row| row.name == name);
        match value.map(|row| row.value.clone()) {
            Some(RowValue::Plain(text) | RowValue::FromScript(text)) => {
                cx.write_to_clipboard(ClipboardItem::new_string(text));
                self.copied(name, true, cx);
            }
            Some(RowValue::Secret { .. }) => {
                let wanted = name.clone();
                self.in_background(
                    window,
                    cx,
                    move |session| session.copy_secret(&document, &wanted),
                    move |desk, value, _, cx| {
                        let is_done = value.is_ok_and(|value| desk.backend.clipboard.put(&value));
                        desk.copied(name, is_done, cx);
                    },
                );
            }
            None => self.copied(name, false, cx),
        }
    }

    pub(super) fn copy_stray(&mut self, index: usize, text: &SecretValue, cx: &mut Context<Self>) {
        if self.backend.clipboard.put(text) {
            let screen = self.shell.read(cx).environment.clone();
            screen.update(cx, |screen, cx| screen.copied_stray(index, cx));
        }
    }

    fn copied(&self, name: VarName, is_done: bool, cx: &mut Context<Self>) {
        let screen = self.shell.read(cx).environment.clone();
        screen.update(cx, |screen, cx| screen.copied(name, is_done, cx));
    }

    pub(super) fn save_environment(
        &mut self,
        document: DocPath,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.save_with(document, Answers::default(), Answered::NotAsked, window, cx);
    }

    fn save_with(
        &mut self,
        document: DocPath,
        answers: Answers,
        answered: Answered,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (saved, given) = (document.clone(), answers.clone());
        self.in_background(
            window,
            cx,
            move |session| session.save(&saved, &given, &Actor::User),
            move |desk, outcome, window, cx| {
                let Some(environments) = desk.at_the_environments() else {
                    return;
                };
                environments.guard = None;
                environments.leak = outcome.as_ref().err().and_then(trouble::leak_of_a_save);
                match outcome {
                    Ok(SaveOutcome::Saved { labelled, moved_to }) => {
                        let labelled: Vec<VarName> = labelled.into_iter().chain(moved_to).collect();
                        let saved = match answered {
                            _ if !labelled.is_empty() => Saved::Labelled(labelled),
                            Answered::AsTyped => Saved::AsTyped,
                            Answered::AllNotSecret => Saved::NotSecret,
                            Answered::NotAsked | Answered::Labelled => Saved::Plainly,
                        };
                        environments.notice = Some(EnvironmentNotice::Saved(saved));
                    }
                    Ok(SaveOutcome::NothingToSave | SaveOutcome::Conflict) => {}
                    Ok(SaveOutcome::NeedsAnswer(findings) | SaveOutcome::EditByHand(findings)) => {
                        environments.guard = Some(Guarding {
                            document,
                            findings,
                            answers,
                        });
                    }
                    Err(_) if environments.leak.is_some() => {}
                    Err(error) => {
                        let message = trouble::words(&error, Some(&document));
                        desk.toast(Toast::Problem(message), cx);
                    }
                }
                desk.refresh_environment(window, cx);
            },
        );
    }

    pub(super) fn answer_guard(
        &mut self,
        document: DocPath,
        kept: Kept,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let guard = self
            .at_the_environments()
            .and_then(|desk| desk.guard.as_ref())
            .filter(|guard| guard.document == document);
        let Some(guard) = guard else {
            return;
        };
        let total = guard.findings.len();
        let (answers, answered) = match kept {
            Kept::AsTyped => (
                (guard.findings.iter()).fold(guard.answers.clone(), |answers, finding| {
                    answers.with(finding, Answer::SaveAsItIs)
                }),
                Answered::AsTyped,
            ),
            Kept::Decided { not_secret } => {
                let findings = guard.findings.iter().enumerate();
                let answers = findings.fold(guard.answers.clone(), |answers, (index, finding)| {
                    let answer = if not_secret.contains(&index) {
                        Answer::NotASecret
                    } else {
                        Answer::KeepSecret
                    };
                    answers.with(finding, answer)
                });
                let answered = if not_secret.len() == total {
                    Answered::AllNotSecret
                } else {
                    Answered::Labelled
                };
                (answers, answered)
            }
        };
        self.save_with(document, answers, answered, window, cx);
    }

    pub(super) fn leave_guard(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(desk) = self.at_the_environments() {
            desk.guard = None;
        }
        self.show_environments(window, cx);
    }

    pub(super) fn keep_draft(
        &mut self,
        document: &DocPath,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(open) = &self.open {
            open.session.keep_mine(document);
        }
        self.refresh_environment(window, cx);
        self.flush(window, cx);
    }

    pub(super) fn take_file(
        &mut self,
        document: DocPath,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.in_background(
            window,
            cx,
            move |session| session.discard_draft(&document, &Actor::User),
            |desk, taken, window, cx| {
                if let Err(error) = taken {
                    desk.complain(&error, cx);
                }
                desk.refresh_environment(window, cx);
            },
        );
    }

    pub(super) fn leave_notice(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(open) = &mut self.open else {
            return;
        };
        let desk = &mut open.environment;
        desk.notice = None;
        if let Some(view) = desk.view().cloned() {
            for source in view.sources {
                if let SourceState::Changed { variables } = source.state {
                    let key = (view.summary.path.clone(), source.path, variables);
                    desk.later.insert(key);
                }
            }
        }
        self.show_environments(window, cx);
    }

    pub(super) fn confirm_source(
        &mut self,
        document: DocPath,
        key: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.in_background(
            window,
            cx,
            move |session| session.confirm_source(&document, &key),
            |desk, confirmed, window, cx| {
                if let Err(error) = confirmed {
                    desk.complain(&error, cx);
                }
                desk.refresh_environment(window, cx);
            },
        );
    }

    pub(super) fn review_source(
        &mut self,
        document: &DocPath,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(open) = &self.open else {
            return;
        };
        let changed = self.view_of(document).and_then(|view| {
            let mut sources = view.sources.iter();
            let is_changed =
                |source: &&SourceView| matches!(source.state, SourceState::Changed { .. });
            sources.find(is_changed).cloned()
        });
        if let Some(source) = changed {
            let file = open.session.root().as_path().join(&source.path);
            self.read_import(
                Some(document.clone()),
                source.kind,
                Some(file),
                source.group,
                window,
                cx,
            );
        }
    }

    pub(super) fn prepare_export(
        &mut self,
        document: &DocPath,
        format: ExportFormat,
        with_secrets: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(desk) = self.at_the_environments() {
            desk.export = Some(Exporting {
                what: Exported {
                    document: document.clone(),
                    format,
                    with_secrets,
                },
                problem: None,
            });
        }
        self.refresh_environment(window, cx);
    }

    pub(super) fn export(
        &mut self,
        document: DocPath,
        format: ExportFormat,
        with_secrets: bool,
        file: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let to = file.clone();
        let what = Exported {
            document,
            format,
            with_secrets,
        };
        self.in_background(
            window,
            cx,
            move |session| {
                let secrets = what.secrets();
                session.export(&what.document, format, secrets, &to, &Actor::User)
            },
            move |desk, exported, window, cx| {
                let Some(environments) = desk.at_the_environments() else {
                    return;
                };
                match exported {
                    Ok(preview) => {
                        environments.export = None;
                        environments.notice = Some(EnvironmentNotice::Exported {
                            file,
                            secrets: preview.secrets(),
                            with_secrets,
                        });
                    }
                    Err(error @ SessionError::SecretsUnread(_)) => {
                        environments.export = None;
                        desk.complain(&error, cx);
                    }
                    Err(error) => {
                        if let Some(export) = &mut environments.export {
                            export.problem = Some(ExportProblem {
                                folder: file.parent().map(Path::to_owned).unwrap_or_default(),
                                failure: trouble::of_an_export(&error),
                            });
                        }
                    }
                }
                desk.refresh_environment(window, cx);
            },
        );
    }

    pub(super) fn leave_export(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(desk) = self.at_the_environments() {
            desk.export = None;
        }
        self.show_environments(window, cx);
    }
}
