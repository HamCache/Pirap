use std::collections::BTreeSet;

use pirap_domain::request::AuthKind;
use pirap_domain::{AuthData, DocPath, Document, HeaderSet, VarName};

use super::WorkspaceSession;
use crate::ports::{AddedHeader, AddedValue, Sender};
use crate::sending::{Sketch, host_of, names_with_a_value};

const CONTENT_LENGTH: &str = "Content-Length";

#[derive(Debug, Clone, PartialEq, Default)]
pub struct AroundRequest {
    pub names: BTreeSet<VarName>,
    pub auth_above: Option<AuthAbove>,
    pub scripts_above: Vec<String>,
    pub added_headers: Vec<AddedHeader>,
    pub header_sets: Vec<HeaderSet>,
    pub environment: Option<String>,
    pub host: Option<String>,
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
        let has_scripts = on_screen.groups.iter().rev().filter(|level| {
            let scripts = &level.scripts;
            !(scripts.before_request.trim().is_empty() && scripts.after_response.trim().is_empty())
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
            scripts_above: has_scripts.map(|level| level.title.clone()).collect(),
            added_headers,
            header_sets,
            environment: (on_screen.environment.as_ref()).map(|level| level.title.clone()),
            host: host_of(&on_screen),
        })
    }
}
