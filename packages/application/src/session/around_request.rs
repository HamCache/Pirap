use std::collections::{BTreeMap, BTreeSet};

use pirap_domain::request::{AuthKind, Body, FormValue};
use pirap_domain::{AuthData, DocPath, Document, HeaderSet, Scripts, VarName};

use super::{LoadedSchema, WorkspaceSession};
use crate::ports::{AddedHeader, AddedValue, Sender};
use crate::sending::{FileUse, Level, SendProblem, Sketch, host_of, names_with_a_value};

const CONTENT_LENGTH: &str = "Content-Length";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnreadyFile {
    NotChosen,
    Missing,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct AroundRequest {
    pub names: BTreeSet<VarName>,
    pub auth_above: Option<AuthAbove>,
    pub scripts_above: ScriptsAbove,
    pub added_headers: Vec<AddedHeader>,
    pub unready_files: BTreeMap<String, UnreadyFile>,
    pub header_sets: Vec<HeaderSet>,
    pub environment: Option<String>,
    pub host: Option<String>,
    pub schema: Option<LoadedSchema>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ScriptsAbove {
    pub before_request: Vec<String>,
    pub after_response: Vec<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct AuthAbove {
    pub path: DocPath,
    pub title: String,
    pub auth: AuthData,
}

impl WorkspaceSession {
    pub fn around_request(&self, sender: &dyn Sender, path: &DocPath) -> Option<AroundRequest> {
        let (on_screen, header_sets) = {
            let state = self.state();
            let sets = match state
                .sheet(&DocPath::workspace())
                .map(|sheet| sheet.document)
            {
                Some(Document::Workspace(workspace)) => workspace.header_sets.clone(),
                _ => Vec::new(),
            };
            (state.on_screen(path).ok()?, sets)
        };
        let Document::Request(request) = &on_screen.document else {
            return None;
        };
        let above = on_screen.groups.iter().find_map(|level| {
            Some(AuthAbove {
                path: level.path.clone(),
                title: level.title.clone(),
                auth: level.auth.clone()?,
            })
        });
        let auth = on_screen.auth().map(|(_, auth)| auth);
        let sketch = Sketch::of(request, auth);
        let mut added_headers = sender.added_headers(&sketch.order);
        for header in &mut added_headers {
            if header.name == CONTENT_LENGTH && !sketch.is_size_known {
                header.value = AddedValue::FoundWhenSent;
            }
        }
        Some(AroundRequest {
            names: names_with_a_value(&on_screen),
            auth_above: above.filter(|above| AuthKind::of(&above.auth) != Ok(AuthKind::None)),
            scripts_above: scripts_above(&on_screen.groups),
            added_headers,
            unready_files: self.unready_files(&request.body),
            header_sets,
            environment: (on_screen.environment.as_ref()).map(|level| level.title.clone()),
            host: host_of(&on_screen),
            schema: self.schema_of(&on_screen),
        })
    }
}

impl WorkspaceSession {
    fn unready_files(&self, body: &Body) -> BTreeMap<String, UnreadyFile> {
        attached_to(body)
            .filter(|file| !file.is_empty())
            .filter_map(|file| {
                let state = match self.chosen_file(FileUse::Body, file) {
                    Ok(_) => return None,
                    Err(SendProblem::FileNotChosen(..)) => UnreadyFile::NotChosen,
                    Err(_) => UnreadyFile::Missing,
                };
                Some((file.to_owned(), state))
            })
            .collect()
    }
}

fn scripts_above(groups: &[Level]) -> ScriptsAbove {
    let titles_with = |script: fn(&Scripts) -> &str| {
        let outside_in = groups.iter().rev();
        outside_in
            .filter(|level| !script(&level.scripts).trim().is_empty())
            .map(|level| level.title.clone())
            .collect()
    };
    ScriptsAbove {
        before_request: titles_with(|scripts| &scripts.before_request),
        after_response: titles_with(|scripts| &scripts.after_response),
    }
}

fn attached_to(body: &Body) -> impl Iterator<Item = &str> {
    let (whole, rows) = match body {
        Body::Binary { file, .. } => (Some(file.as_str()), [].as_slice()),
        Body::FormData { rows, .. } => (None, rows.as_slice()),
        _ => (None, [].as_slice()),
    };
    let of_rows = rows.iter().filter_map(|row| match &row.value {
        FormValue::Attached(file) => Some(file.as_str()),
        FormValue::Value(_) => None,
    });
    whole.into_iter().chain(of_rows)
}
