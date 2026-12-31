use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, Context, Window, div};
use pirap_components::{CodeLanguage, Mark, RowId};
use pirap_domain::request;
use pirap_text::Msg;

use super::{Shown, Tab, dot_when};
use crate::screens::request::RequestScreen;
use crate::screens::request::inputs::CodeBox;
use crate::screens::request::model::{Page, RequestChange};

pub(super) struct Body {
    raw: CodeBox,
}

impl Body {
    pub fn attach(&mut self, _row: RowId, _written: String, _cx: &mut Context<RequestScreen>) {}
}

impl Tab for Body {
    fn mark(page: &Page) -> Mark {
        dot_when(!matches!(page.request.body, request::Body::None { .. }))
    }

    fn new(page: &Page, window: &mut Window, cx: &mut Context<RequestScreen>) -> Self {
        Self {
            raw: CodeBox::of_variables(
                "body-raw",
                CodeLanguage::Json,
                |request| match &request.body {
                    request::Body::Raw { text, .. } => text,
                    _ => "",
                },
                |typed, request| {
                    let mut body = request.body.clone();
                    if let request::Body::Raw { text, .. } = &mut body {
                        *text = typed;
                    } else {
                        body = request::Body::raw(request::RawLanguage::Json, typed);
                    }
                    RequestChange::Body(body)
                },
                page,
                window,
                cx,
            ),
        }
    }

    fn follow(&mut self, page: &Page, window: &mut Window, cx: &mut Context<RequestScreen>) {
        self.raw.follow(page, window, cx);
    }

    fn draw(
        &mut self,
        shown: Shown<'_>,
        _: &mut Window,
        cx: &mut Context<RequestScreen>,
    ) -> AnyElement {
        div()
            .size_full()
            .child(self.raw.editor(Msg::BodyTab.text(cx), shown.names))
            .into_any_element()
    }
}
