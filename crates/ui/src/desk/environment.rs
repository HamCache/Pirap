use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use gpui_kit::{ClipboardItem, Context, SharedString, Window};
use pirap_application::ports::{ExternalFileError, FoundFile};
use pirap_application::save_guard::{Answer, Answers, Finding, Remedy};
use pirap_application::session::{
    ChosenRow, Conflict, DocumentView, ImportPreview, NewName, Overview, SaveOutcome, SessionError,
    SourceState,
};
use pirap_application::{self as application, FieldPlace, RowValue};
use pirap_domain::env_file::{
    Change, ExportFormat, ExportRow as Exported, SecretsInExport, Sensitivity,
};
use pirap_domain::{Actor, DocPath, ImportKind, Origin, TabMenu, VarName, WorkspaceRoot};

use super::{Desk, trouble};
use crate::model::{
    Compared, EnvironmentItem, EnvironmentModel, EnvironmentNotice, ExportModel, ExportProblem,
    ExportRow, ExportedAs, GuardModel, GuardedValue, ImportModel, ImportRow, Imported, Kept,
    NewVariable, Saved, Shown, Source, VariableEdit, VariableKind, VariableRow, home_path,
};
use crate::parts::Toast;

const FIRST_ENVIRONMENT: &str = "dev";

pub(super) struct EnvironmentDesk {
    shown: Option<DocPath>,
    notice: Option<EnvironmentNotice>,
    later: BTreeSet<(DocPath, String, usize)>,
    import: Option<Importing>,
    guard: Option<Guarding>,
    export: Option<Exporting>,
    found: Vec<(ImportKind, PathBuf, SharedString)>,
    asked: u64,
}

struct Importing {
    into: Option<DocPath>,
    kind: ImportKind,
    file: PathBuf,
    is_a_guess: bool,
    service: Option<String>,
    step: Step,
}

enum Step {
    Reading,
    NoFile,
    Ready {
        preview: Arc<ImportPreview>,
        rows: Vec<ImportRow>,
    },
    Failed(SessionError),
}

struct Guarding {
    document: DocPath,
    findings: Vec<Finding>,
    answers: Answers,
}

struct Exporting {
    document: DocPath,
    format: ExportFormat,
    with_secrets: bool,
    problem: Option<ExportProblem>,
}

#[derive(Clone, Copy)]
enum Answered {
    NotAsked,
    AsTyped,
    AllNotSecret,
    Labelled,
}

fn usual_file(root: &Path, kind: &ImportKind) -> Option<PathBuf> {
    let name = match kind {
        ImportKind::Dotenv => ".env",
        ImportKind::Envrc => ".envrc",
        ImportKind::Cargo => ".cargo/config.toml",
        ImportKind::Compose => "compose.yaml",
        ImportKind::Json
        | ImportKind::Yaml
        | ImportKind::Postman
        | ImportKind::Insomnia
        | ImportKind::Bruno
        | ImportKind::Other(_) => return None,
    };
    Some(root.join(name))
}

fn shown_file(root: &WorkspaceRoot, file: &Path) -> SharedString {
    match file.strip_prefix(root.as_path()) {
        Ok(inside) => format!("{}/{}", root.folder_name(), inside.display()).into(),
        Err(_) => home_path(file),
    }
}

fn import_rows(preview: &ImportPreview) -> Vec<ImportRow> {
    let row = |row: &pirap_domain::env_file::ImportRow| ImportRow {
        name: row.variable.name.clone(),
        value: row.variable.value.clone(),
        compared: match row.change {
            Change::Added => Compared::New,
            Change::Changed => Compared::Changed,
            Change::Same => Compared::Same,
        },
        is_chosen: row.change != Change::Same,
        is_secret: row.is_secret,
    };
    preview.rows.iter().map(row).collect()
}

fn place_name(place: &FieldPlace) -> SharedString {
    match place {
        FieldPlace::Variable(name) => name.clone(),
        FieldPlace::Header { header, .. } => header.clone(),
        FieldPlace::Auth { field } | FieldPlace::Script { field } | FieldPlace::Other { field } => {
            field.clone()
        }
    }
    .into()
}

fn variable_row(row: application::VariableRow, edited: &BTreeSet<String>) -> VariableRow {
    let (value, kind) = match row.value {
        RowValue::Plain(text) => (Shown::Plain(text.into()), VariableKind::Normal),
        RowValue::FromScript(text) => (Shown::Plain(text.into()), VariableKind::ThisMacOnly),
        RowValue::Secret {
            is_on_this_computer: true,
        } => (Shown::Hidden, VariableKind::Secret),
        RowValue::Secret {
            is_on_this_computer: false,
        } => (Shown::Missing, VariableKind::Secret),
    };
    let source = match (row.origin, kind) {
        (_, VariableKind::ThisMacOnly) => Source::Script,
        (Origin::Typed, _) => Source::Typed,
        (Origin::Script, VariableKind::Secret) => Source::ScriptLabelled,
        (Origin::Script, VariableKind::Normal) => Source::ScriptSaved,
        (Origin::Imported(kind), _) => {
            let name = crate::screens::import_name(&kind).into();
            Source::File(kind, name)
        }
    };
    VariableRow {
        is_edited: edited.contains(row.name.as_str()),
        name: row.name,
        value,
        kind,
        source,
        is_off: !row.enabled,
    }
}

fn export_row(row: &Exported) -> ExportRow {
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

fn secrets_in(with_secrets: bool) -> SecretsInExport {
    if with_secrets {
        SecretsInExport::Write
    } else {
        SecretsInExport::LeaveEmpty
    }
}

impl EnvironmentDesk {
    pub fn new(overview: &Overview, found: Vec<FoundFile>, root: &WorkspaceRoot) -> Self {
        let tabs = overview.tabs.get(&TabMenu::Environment);
        let shown = tabs
            .and_then(|tabs| tabs.active.clone())
            .or_else(|| overview.active_environment.clone());
        Self {
            shown,
            notice: None,
            later: BTreeSet::new(),
            import: None,
            guard: None,
            export: None,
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

    pub fn forget_what_was_done(&mut self) {
        self.notice = None;
    }

    fn look_at(&mut self, document: Option<DocPath>) {
        if self.shown != document {
            self.notice = None;
            self.import = None;
            self.guard = None;
            self.export = None;
        }
        self.shown = document;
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
                SourceState::UpToDate | SourceState::Missing | SourceState::Unreadable(_) => None,
            })
        };
        match conflict {
            Some(Conflict::ChangedElsewhere) => Some(EnvironmentNotice::ChangedOutside),
            Some(Conflict::DeletedElsewhere) => Some(EnvironmentNotice::DeletedOutside),
            None if view.summary.draft.is_some() && view.summary.problem.is_some() => {
                Some(EnvironmentNotice::BrokenOutside)
            }
            None => self.notice.clone().or_else(changed),
        }
    }

    fn import_model(&self, root: &WorkspaceRoot) -> Option<ImportModel> {
        let import = self.import.as_ref()?;
        let (result, services, service) = match &import.step {
            Step::Reading => (Imported::Reading, Vec::new(), import.service.clone()),
            Step::NoFile => (Imported::NoFile, Vec::new(), None),
            Step::Ready { preview, rows } => (
                Imported::Rows {
                    rows: rows.clone(),
                    warnings: preview.warnings.clone(),
                    gone: preview.gone.clone(),
                },
                preview.groups.clone(),
                preview.source.group.clone(),
            ),
            Step::Failed(error) => (
                Imported::Problem(trouble::of_an_import(error)),
                Vec::new(),
                None,
            ),
        };
        Some(ImportModel {
            kind: import.kind.clone(),
            shown_as: if matches!(import.step, Step::NoFile) {
                SharedString::default()
            } else {
                shown_file(root, &import.file)
            },
            file: import.file.clone(),
            services,
            service,
            result,
        })
    }

    fn guard_model(&self) -> Option<GuardModel> {
        let guard = self.guard.as_ref()?;
        let value = |finding: &Finding| GuardedValue {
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
        let Some(open) = &mut self.open else {
            return;
        };
        let session = open.session.clone();
        let overview = session.overview();
        let desk = &mut open.environment;
        let is_there = |path: &DocPath| {
            let mut known = overview.environments.iter();
            known.any(|summary| summary.path == *path)
        };
        if !desk.shown.as_ref().is_some_and(is_there) {
            let active = overview.active_environment.clone();
            let first = || {
                overview
                    .environments
                    .first()
                    .map(|first| first.path.clone())
            };
            desk.look_at(active.or_else(first));
        }
        let view = desk.shown.as_ref().and_then(|path| session.document(path));
        let edited: BTreeSet<String> = desk
            .shown
            .as_ref()
            .filter(|_| {
                view.as_ref()
                    .is_some_and(|view| view.summary.draft.is_some())
            })
            .map(|path| {
                let differences = session.draft_differences(path).into_iter();
                differences.map(|change| change.field.to_string()).collect()
            })
            .unwrap_or_default();
        let model = EnvironmentModel {
            is_loading: false,
            items: overview
                .environments
                .iter()
                .map(|summary| EnvironmentItem {
                    path: summary.path.clone(),
                    title: summary.title.clone().into(),
                    variables: summary.variables,
                    needs_a_look: summary.problem.is_some()
                        || summary.changed_sources > 0
                        || (summary.draft.as_ref()).is_some_and(|draft| draft.conflict.is_some()),
                })
                .collect(),
            active: overview.active_environment.clone(),
            shown: desk.shown.clone(),
            edits: view
                .as_ref()
                .and_then(|view| view.summary.draft.as_ref())
                .map_or(0, |draft| draft.changes),
            broken: view
                .as_ref()
                .filter(|view| view.summary.draft.is_none())
                .and_then(|view| view.summary.problem.as_ref())
                .map(trouble::of_a_file),
            notice: view.as_ref().and_then(|view| desk.notice_of(view)),
            rows: view
                .map(|view| view.rows)
                .unwrap_or_default()
                .into_iter()
                .map(|row| variable_row(row, &edited))
                .collect(),
            import: desk.import_model(session.root()),
            guard: desk.guard_model(),
            export: export_model(&session, desk.export.as_ref()),
            found: desk.found.clone(),
        };
        let screen = self.shell.read(cx).environment.clone();
        screen.update(cx, |screen, cx| screen.set(model, window, cx));
    }

    fn at_the_environments(&mut self) -> Option<&mut EnvironmentDesk> {
        self.open.as_mut().map(|open| &mut open.environment)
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
            |desk, created, window, cx| match created {
                Ok(document) => desk.show_environment(document, window, cx),
                Err(error) => desk.complain(&error, cx),
            },
        );
    }

    fn edit(
        &mut self,
        document: &DocPath,
        edit: application::VariableEdit,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(open) = &mut self.open else {
            return false;
        };
        open.environment.notice = None;
        let edited = open.session.edit_variable(document, edit);
        if let Err(error) = &edited {
            self.complain(error, cx);
        }
        self.refresh_environment(window, cx);
        self.flush(window, cx);
        edited.is_ok()
    }

    pub(super) fn edit_variable(
        &mut self,
        document: &DocPath,
        name: VarName,
        edit: VariableEdit,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let edit = match edit {
            VariableEdit::Rename(to) => application::VariableEdit::Rename { from: name, to },
            VariableEdit::Value(value) => application::VariableEdit::SetValue { name, value },
        };
        self.edit(document, edit, window, cx);
    }

    pub(super) fn add_variable(
        &mut self,
        document: &DocPath,
        variable: NewVariable,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let NewVariable { name, value } = variable;
        let edit = application::VariableEdit::Add { name, value };
        self.edit(document, edit, window, cx);
    }

    pub(super) fn save_local_value(
        &mut self,
        document: DocPath,
        name: VarName,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let has_draft = self.open.as_ref().is_some_and(|open| {
            let view = open.session.document(&document);
            view.is_some_and(|view| view.summary.draft.is_some())
        });
        let edit = application::VariableEdit::KeepScriptValue(name);
        if self.edit(&document, edit, window, cx) && !has_draft {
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
        let (asked, wanted) = (document.clone(), name.clone());
        self.in_background(
            window,
            cx,
            move |session| session.reveal_secret(&asked, &wanted),
            move |desk, value, _, cx| match value {
                Ok(value) => {
                    let screen = desk.shell.read(cx).environment.clone();
                    screen.update(cx, |screen, cx| screen.reveal(&document, &name, value, cx));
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
        let Some(view) = self
            .open
            .as_ref()
            .and_then(|open| open.session.document(&document))
        else {
            return;
        };
        let value = view.rows.into_iter().find(|row| row.name == name);
        match value.map(|row| row.value) {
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
                        let is_done = value.is_ok();
                        if let Ok(value) = value {
                            let text = value.expose().to_owned();
                            cx.write_to_clipboard(ClipboardItem::new_string(text));
                        }
                        desk.copied(name, is_done, cx);
                    },
                );
            }
            None => self.copied(name, false, cx),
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
        self.refresh_environment(window, cx);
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
        let view = (desk.shown.as_ref()).and_then(|path| open.session.document(path));
        if let Some(view) = view {
            for source in view.sources {
                if let SourceState::Changed { variables } = source.state {
                    let key = (view.summary.path.clone(), source.path, variables);
                    desk.later.insert(key);
                }
            }
        }
        self.refresh_environment(window, cx);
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
        let view = open.session.document(document);
        let sources = view.map(|view| view.sources).unwrap_or_default();
        let changed = sources
            .into_iter()
            .find(|source| matches!(source.state, SourceState::Changed { .. }));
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

    pub(super) fn read_import(
        &mut self,
        document: Option<DocPath>,
        kind: ImportKind,
        file: Option<PathBuf>,
        service: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(open) = &mut self.open else {
            return;
        };
        let root = open.session.root().as_path().to_owned();
        let desk = &mut open.environment;
        desk.asked += 1;
        desk.notice = None;
        let asked = desk.asked;
        let is_a_guess = file.is_none();
        let known = || {
            let mut found = desk.found.iter();
            found.find(|(found, ..)| *found == kind)
        };
        let file = file
            .or_else(|| known().map(|(_, file, _)| file.clone()))
            .or_else(|| usual_file(&root, &kind));
        let step = if file.is_some() {
            Step::Reading
        } else {
            Step::NoFile
        };
        desk.import = Some(Importing {
            into: document.clone(),
            kind: kind.clone(),
            file: file.clone().unwrap_or_default(),
            is_a_guess,
            service: service.clone(),
            step,
        });
        self.refresh_environment(window, cx);
        let Some(file) = file else {
            return;
        };
        self.in_background(
            window,
            cx,
            move |session| match &document {
                Some(into) => session.preview_import(into, &kind, &file, service.as_deref()),
                None => session.preview_first_import(&kind, &file, service.as_deref()),
            },
            move |desk, preview, window, cx| {
                let Some(desk_of_environments) = desk.at_the_environments() else {
                    return;
                };
                let import = desk_of_environments.import.as_mut();
                let Some(import) = import.filter(|_| desk_of_environments.asked == asked) else {
                    return;
                };
                import.step = match preview {
                    Ok(preview) => Step::Ready {
                        rows: import_rows(&preview),
                        preview: Arc::new(preview),
                    },
                    Err(SessionError::ExternalFile(ExternalFileError::NotFound(_)))
                        if import.is_a_guess =>
                    {
                        Step::NoFile
                    }
                    Err(error) => Step::Failed(error),
                };
                desk.refresh_environment(window, cx);
            },
        );
    }

    pub(super) fn read_import_again(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let failed = self
            .at_the_environments()
            .and_then(|desk| desk.import.as_ref())
            .filter(|import| matches!(import.step, Step::Failed(_)))
            .map(|import| {
                let (into, kind) = (import.into.clone(), import.kind.clone());
                (into, kind, import.file.clone(), import.service.clone())
            });
        if let Some((into, kind, file, service)) = failed {
            self.read_import(into, kind, Some(file), service, window, cx);
        }
    }

    pub(super) fn change_imported(
        &mut self,
        name: &VarName,
        change: impl FnOnce(&mut ImportRow),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let import = self
            .at_the_environments()
            .and_then(|desk| desk.import.as_mut());
        if let Some(Importing {
            step: Step::Ready { rows, .. },
            ..
        }) = import
            && let Some(row) = rows.iter_mut().find(|row| row.name == *name)
        {
            change(row);
            self.refresh_environment(window, cx);
        }
    }

    pub(super) fn import(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let import = self
            .at_the_environments()
            .and_then(|desk| desk.import.as_ref());
        let Some(Importing {
            into,
            step: Step::Ready { preview, rows },
            ..
        }) = import
        else {
            return;
        };
        let (into, preview) = (into.clone(), preview.clone());
        let chosen: Vec<ChosenRow> = rows
            .iter()
            .filter(|row| row.is_chosen)
            .map(|row| ChosenRow {
                name: row.name.clone(),
                is_secret: row.is_secret,
            })
            .collect();
        self.in_background(
            window,
            cx,
            move |session| {
                let into = match into {
                    Some(into) => into,
                    None => {
                        let name = NewName::parse(FIRST_ENVIRONMENT)?;
                        session.create_environment(&name, &Actor::User)?
                    }
                };
                session.import(&into, &preview, &chosen, &Actor::User)?;
                Ok(into)
            },
            |desk, imported: Result<DocPath, SessionError>, window, cx| match imported {
                Ok(document) => {
                    if let Some(desk) = desk.at_the_environments() {
                        desk.import = None;
                    }
                    desk.show_environment(document, window, cx);
                }
                Err(error) => {
                    desk.complain(&error, cx);
                    desk.refresh_environment(window, cx);
                }
            },
        );
    }

    pub(super) fn leave_import(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(desk) = self.at_the_environments() {
            desk.import = None;
            desk.asked += 1;
        }
        self.refresh_environment(window, cx);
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
                document: document.clone(),
                format,
                with_secrets,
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
        self.in_background(
            window,
            cx,
            move |session| {
                let secrets = secrets_in(with_secrets);
                session.export(&document, format, secrets, &to, &Actor::User)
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
        self.refresh_environment(window, cx);
    }
}

fn export_model(
    session: &application::session::WorkspaceSession,
    export: Option<&Exporting>,
) -> Option<ExportModel> {
    let export = export?;
    let secrets = secrets_in(export.with_secrets);
    let preview = session
        .preview_export(&export.document, export.format, secrets)
        .ok()?;
    let left_out: BTreeSet<&VarName> = preview.left_out.iter().map(|left| &left.name).collect();
    let is_written = |row: &&Exported| !left_out.contains(&row.name);
    Some(ExportModel {
        format: export.format,
        with_secrets: export.with_secrets,
        rows: preview
            .rows
            .iter()
            .filter(is_written)
            .map(export_row)
            .collect(),
        left_out: preview.left_out.clone(),
        problem: export.problem.clone(),
    })
}
