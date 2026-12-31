use std::collections::{BTreeMap, BTreeSet};

use pirap_application::session::{
    DocumentView, ExportPreview, Overview, SessionError, WorkspaceSession,
};
use pirap_domain::env_file::{ExportFormat, SecretsInExport};
use pirap_domain::{DocPath, SecretValue, TabMenu};

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Exported {
    pub document: DocPath,
    pub format: ExportFormat,
    pub with_secrets: bool,
}

impl Exported {
    pub fn secrets(&self) -> SecretsInExport {
        if self.with_secrets {
            SecretsInExport::Write
        } else {
            SecretsInExport::LeaveEmpty
        }
    }
}

#[derive(Debug, Clone, Default)]
pub(super) struct Question {
    pub shown: Option<DocPath>,
    pub export: Option<Exported>,
}

#[derive(Debug)]
pub(super) struct Sight {
    pub overview: Overview,
    pub shown: Option<DocPath>,
    pub view: Option<DocumentView>,
    pub edited: BTreeSet<String>,
    pub strays: BTreeMap<DocPath, Vec<SecretValue>>,
    pub export: Option<(Exported, Result<ExportPreview, SessionError>)>,
}

impl Sight {
    pub fn first(session: &WorkspaceSession) -> Self {
        let overview = session.overview();
        let tabs = overview.tabs.get(&TabMenu::Environment);
        let shown = tabs.and_then(|tabs| tabs.active.clone());
        Self::with(
            overview,
            session,
            Question {
                shown,
                export: None,
            },
        )
    }

    pub fn of(session: &WorkspaceSession, question: Question) -> Self {
        Self::with(session.overview(), session, question)
    }

    fn with(overview: Overview, session: &WorkspaceSession, question: Question) -> Self {
        let is_there = |path: &DocPath| {
            let mut known = overview.environments.iter();
            known.any(|summary| summary.path == *path)
        };
        let first = || {
            overview
                .environments
                .first()
                .map(|first| first.path.clone())
        };
        let shown = (question.shown.filter(is_there))
            .or_else(|| overview.active_environment.clone())
            .or_else(first);
        let view = shown.as_ref().and_then(|path| session.document(path));
        let has_draft = |view: &DocumentView| view.summary.draft.is_some();
        let edited = view
            .as_ref()
            .filter(|view| has_draft(view))
            .map(|view| {
                let differences = session.draft_differences(&view.summary.path).into_iter();
                differences.map(|change| change.field.to_string()).collect()
            })
            .unwrap_or_default();
        let export = question.export.map(|export| {
            let preview = session.preview_export(&export.document, export.format, export.secrets());
            (export, preview)
        });
        let drafts = (overview.environments.iter()).filter(|summary| summary.draft.is_some());
        let strays = drafts
            .map(|summary| {
                let texts = session.texts_without_a_place(&summary.path);
                (summary.path.clone(), texts)
            })
            .filter(|(_, texts)| !texts.is_empty())
            .collect();
        Self {
            strays,
            overview,
            shown,
            view,
            edited,
            export,
        }
    }
}
