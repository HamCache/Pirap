use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, Context, Window, div};
use pirap_components::Mark;
use pirap_text::Msg;

use super::{Shown, Tab, dot_when};
use crate::screens::request::RequestScreen;
use crate::screens::request::inputs::CodeBox;
use crate::screens::request::model::{Page, RequestChange};

pub(super) struct Script {
    after: CodeBox,
}

impl Tab for Script {
    fn mark(page: &Page) -> Mark {
        dot_when(!page.request.scripts.is_empty())
    }

    fn new(page: &Page, window: &mut Window, cx: &mut Context<RequestScreen>) -> Self {
        Self {
            after: CodeBox::of_a_script(
                "script-after",
                |request| &request.scripts.after_response,
                |script, _| RequestChange::AfterResponse(script),
                page,
                window,
                cx,
            ),
        }
    }

    fn follow(&mut self, page: &Page, window: &mut Window, cx: &mut Context<RequestScreen>) {
        self.after.follow(page, window, cx);
    }

    fn draw(
        &mut self,
        shown: Shown<'_>,
        _: &mut Window,
        cx: &mut Context<RequestScreen>,
    ) -> AnyElement {
        div()
            .size_full()
            .child(self.after.editor(Msg::ScriptAfter.text(cx), shown.names))
            .into_any_element()
    }
}
