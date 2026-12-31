use std::path::{Path, PathBuf};
use std::sync::Arc;

use gpui_kit::{Context, SharedString, Window};
use pirap_application::ports::ExternalFileError;
use pirap_application::session::{ChosenRow, ImportPreview, NewName, SessionError};
use pirap_domain::env_file::Change;
use pirap_domain::{Actor, DocPath, ImportKind, VarName, WorkspaceRoot};

use crate::desk::{Desk, trouble};
use crate::screens::environment::model::{Compared, ImportModel, ImportRow, Imported};
use crate::shared::home_path;

const FIRST_ENVIRONMENT: &str = "dev";

pub(crate) struct Importing {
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

impl Importing {
    pub fn moved_to(mut self, first: Option<&DocPath>) -> Option<Self> {
        if self.into.is_some() {
            return None;
        }
        self.into = Some(first?.clone());
        Some(self)
    }

    pub fn model(&self, root: &WorkspaceRoot) -> ImportModel {
        let (result, services, service) = match &self.step {
            Step::Reading => (Imported::Reading, Vec::new(), self.service.clone()),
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
        ImportModel {
            kind: self.kind.clone(),
            shown_as: if matches!(self.step, Step::NoFile) {
                SharedString::default()
            } else {
                shown_file(root, &self.file)
            },
            file: self.file.clone(),
            services,
            service,
            result,
        }
    }
}

impl Desk {
    pub(crate) fn read_import(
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

    pub(crate) fn read_import_again(&mut self, window: &mut Window, cx: &mut Context<Self>) {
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

    pub(crate) fn change_imported(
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
            self.show_environments(window, cx);
        }
    }

    pub(crate) fn import(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let asked = self.open.as_ref().map(|open| open.environment.asked);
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
            move |desk, imported: Result<DocPath, SessionError>, window, cx| match imported {
                Ok(document) => {
                    let is_open = desk.at_the_environments().is_some_and(|desk| {
                        let is_same = Some(desk.asked) == asked;
                        desk.import.take_if(|_| is_same).is_some()
                    });
                    if is_open {
                        desk.show_environment(document, window, cx);
                    } else {
                        desk.refresh_environment(window, cx);
                    }
                }
                Err(error) => {
                    desk.complain(&error, cx);
                    desk.refresh_environment(window, cx);
                }
            },
        );
    }

    pub(crate) fn leave_import(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(desk) = self.at_the_environments() {
            desk.import = None;
            desk.asked += 1;
        }
        self.show_environments(window, cx);
    }
}
