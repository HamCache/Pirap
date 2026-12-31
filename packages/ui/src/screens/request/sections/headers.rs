use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, Context, Window, div};
use pirap_components::Mark;
use pirap_text::Msg;

use super::{Shown, Tab, count_of};
use crate::screens::request::RequestScreen;
use crate::screens::request::inputs::{EntryTable, head};
use crate::screens::request::model::{Page, RequestChange};

pub(super) struct Headers {
    own: EntryTable,
}

impl Tab for Headers {
    fn mark(page: &Page) -> Mark {
        count_of(&page.request.headers)
    }

    fn new(page: &Page, _: &mut Window, cx: &mut Context<RequestScreen>) -> Self {
        Self {
            own: EntryTable::new(
                "own-headers",
                Msg::HeadersTab,
                |request| &request.headers,
                |headers, _| RequestChange::Headers(headers),
                page,
                cx,
            ),
        }
    }

    fn follow(&mut self, page: &Page, window: &mut Window, cx: &mut Context<RequestScreen>) {
        self.own.follow(page, window, cx);
    }

    fn draw(
        &mut self,
        shown: Shown<'_>,
        _: &mut Window,
        cx: &mut Context<RequestScreen>,
    ) -> AnyElement {
        let own = self.own.element(Msg::HeadersTab, shown.names, cx);
        div()
            .id("headers")
            .size_full()
            .flex()
            .flex_col()
            .overflow_y_scroll()
            .child(head(Msg::HeadersTab.text(cx), self.own.switch(cx)))
            .child(div().flex_none().child(own))
            .into_any_element()
    }
}
