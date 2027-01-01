use gpui_kit::{Context, Window};
use pirap_application::session::{
    CookieForm, CookieFormError, CookieList, CookiePlace, CookieScope, SessionError,
    WorkspaceSession,
};

use crate::desk::Desk;
use crate::screens::cookies::model::{CookieModel, CookieView, FormId};

type Listed = Result<CookieList, SessionError>;

impl Desk {
    pub(crate) fn load_cookies(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.show_cookies(CookieView::Loading, cx);
        self.list_cookies_after(window, cx, |_| Ok(()));
    }

    pub(crate) fn delete_cookies(
        &mut self,
        scope: CookieScope,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.list_cookies_after(window, cx, move |session| session.delete_cookies(&scope));
    }

    pub(crate) fn undo_cookie_delete(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.list_cookies_after(window, cx, WorkspaceSession::undo_cookie_delete);
    }

    pub(crate) fn forget_deleted_cookies(&mut self) {
        if let Some(open) = &self.open {
            open.session.forget_deleted_cookies();
        }
    }

    pub(crate) fn save_cookie(
        &mut self,
        asked_by: FormId,
        before: Option<CookiePlace>,
        form: CookieForm,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.in_background(
            window,
            cx,
            move |session| {
                let place = session.save_cookie(before.as_ref(), &form)?;
                Ok::<_, CookieFormError>((place, session.cookie_list()))
            },
            move |desk, saved, window, cx| {
                let screen = desk.shell.read(cx).cookies.clone();
                match saved {
                    Ok((place, listed)) => {
                        desk.show_listed(listed, cx);
                        screen.update(cx, |screen, cx| screen.saved(asked_by, place, window, cx));
                    }
                    Err(refusal) => {
                        screen.update(cx, |screen, cx| screen.refused(asked_by, refusal, cx));
                    }
                }
            },
        );
    }

    fn list_cookies_after(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        work: impl FnOnce(&WorkspaceSession) -> Result<(), SessionError> + Send + 'static,
    ) {
        self.in_background(
            window,
            cx,
            move |session| {
                work(session)?;
                session.cookie_list()
            },
            |desk, listed, _, cx| desk.show_listed(listed, cx),
        );
    }

    fn show_listed(&mut self, listed: Listed, cx: &mut Context<Self>) {
        let view = match listed {
            Ok(list) => CookieView::Ready(list),
            Err(error) => CookieView::Unreadable(error.to_string().into()),
        };
        self.show_cookies(view, cx);
    }

    fn show_cookies(&mut self, view: CookieView, cx: &mut Context<Self>) {
        let Some(open) = &self.open else {
            return;
        };
        let model = CookieModel {
            workspace: open.session.root().folder_name().into(),
            view,
        };
        let screen = self.shell.read(cx).cookies.clone();
        screen.update(cx, |screen, cx| screen.set(model, cx));
    }
}
