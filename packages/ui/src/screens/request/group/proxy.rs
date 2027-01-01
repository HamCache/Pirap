use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, Context, Window};
use pirap_components::Mark;
use pirap_domain::request::ProxyChoice;

use crate::screens::request::RequestScreen;
use crate::screens::request::model::Page;
use crate::screens::request::sections::{
    Followed, ProxyFields, ProxyOf, Shown, Tab, dot_when, proxy_row,
};

pub(super) struct Proxy {
    pub(super) fields: ProxyFields,
    followed: Followed,
}

impl Tab for Proxy {
    fn mark(page: &Page) -> Mark {
        dot_when(page.request.settings.proxy != ProxyChoice::Inherit)
    }

    fn new(page: &Page, window: &mut Window, cx: &mut Context<RequestScreen>) -> Self {
        Self {
            fields: ProxyFields::new(page, window, cx),
            followed: Followed::default(),
        }
    }

    fn follow(&mut self, page: &Page, window: &mut Window, cx: &mut Context<RequestScreen>) {
        self.fields.follow(page, window, cx);
    }

    fn revert(&mut self) {
        self.fields.revert();
    }

    fn draw(
        &mut self,
        mut shown: Shown<'_>,
        window: &mut Window,
        cx: &mut Context<RequestScreen>,
    ) -> AnyElement {
        let settings = &shown.page.request.settings;
        let mut rows = vec![proxy_row(settings, ProxyOf::ACollection, cx)];
        rows.extend(self.fields.rows(&mut shown, window, cx));
        self.followed.around(rows, window, cx).into_any_element()
    }
}
