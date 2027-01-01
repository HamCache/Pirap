use gpui_kit::{Context, Window};
use pirap_application::session::{AroundRequest, WorkspaceSession};
use pirap_domain::request::{AuthKind, Request};

use super::RequestDesk;
use super::sending::{TabKey, Work};
use crate::desk::Desk;
use crate::screens::request::model::{StoppedBy, TokenCommand, TokenModel};
use crate::screens::request::outcome::Reply;

impl RequestDesk {
    pub(super) fn token(
        &self,
        session: &WorkspaceSession,
        key: &TabKey,
        request: &Request,
        around: &AroundRequest,
    ) -> Option<TokenModel> {
        let above = around.auth_above.as_ref().map(|above| &above.auth);
        let auth = request.auth.as_ref().or(above)?;
        let has_token = matches!(
            AuthKind::of(auth),
            Ok(AuthKind::OAuth2 | AuthKind::OpenIdConnect)
        );
        has_token.then(|| TokenModel {
            view: session.token(&key.1).ok(),
            getting: self.tokens.reply(key),
        })
    }
}

impl Desk {
    pub(super) fn obey_token(
        &mut self,
        command: TokenCommand,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match command {
            TokenCommand::Get(path) => self.get_token(path, window, cx),
            TokenCommand::Stop(path) => {
                self.stop_run(Work::GetToken, &path, StoppedBy::TheButton, window, cx);
            }
            TokenCommand::Forget(path) => {
                let Some(open) = &self.open else {
                    return;
                };
                let key = (open.branch.clone(), path.clone());
                self.in_background(
                    window,
                    cx,
                    move |session| session.forget_token(&path),
                    move |desk, forgotten, window, cx| {
                        if let (Err(problem), Some(open)) = (forgotten, &mut desk.open) {
                            let failed = Reply::Failed(problem);
                            open.request.tokens.answer(key, failed);
                        }
                        desk.show_requests(window, cx);
                    },
                );
            }
        }
    }
}
