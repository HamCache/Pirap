use gpui_kit::{Context, Window};
use pirap_application::session::SchemaProblem;
use pirap_domain::{Actor, DocPath};

use super::sending::{Work, why_not};
use crate::desk::Desk;
use crate::screens::request::outcome::Reply;

impl Desk {
    pub(super) fn load_schema(
        &mut self,
        path: DocPath,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.run(
            Work::LoadSchema,
            path,
            |session, ports, path, consent, stop| {
                session.load_schema(ports, path, &Actor::User, consent, stop)
            },
            |loaded| match loaded {
                Ok(_) => Reply::NotSent,
                Err(SchemaProblem::NotSent(problem)) => why_not(problem),
                Err(problem) => Reply::NoSchema(problem),
            },
            window,
            cx,
        );
    }
}
