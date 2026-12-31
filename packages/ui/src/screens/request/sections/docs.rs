use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, Context, Window, div, px};
use pirap_components::{Mark, MarkdownView, words};
use pirap_text::Msg;
use pirap_themes::tokens;

use super::{Shown, Tab, dot_when};
use crate::screens::request::RequestScreen;
use crate::screens::request::inputs::head;
use crate::screens::request::model::{Page, RequestCommand};

pub(super) struct Docs;

impl Tab for Docs {
    fn mark(page: &Page) -> Mark {
        dot_when(!page.request.docs.trim().is_empty())
    }

    fn new(_: &Page, _: &mut Window, _: &mut Context<RequestScreen>) -> Self {
        Self
    }

    fn follow(&mut self, _: &Page, _: &mut Window, _: &mut Context<RequestScreen>) {}

    fn draw(
        &mut self,
        shown: Shown<'_>,
        _: &mut Window,
        cx: &mut Context<RequestScreen>,
    ) -> AnyElement {
        let title = Msg::DocsTitle.text(cx);
        let docs = &shown.page.request.docs;
        let text = if docs.trim().is_empty() {
            words(Msg::DocsNone.text(cx))
                .text_color(tokens(cx).muted)
                .into_any_element()
        } else {
            let screen = cx.entity().downgrade();
            MarkdownView::new("docs", title.clone(), docs.clone(), move |link, _, cx| {
                let command = RequestCommand::OpenLink(link.to_owned());
                let _ = screen.update(cx, |screen, cx| screen.send(command, cx));
            })
            .into_any_element()
        };
        div()
            .id("docs-page")
            .size_full()
            .overflow_y_scroll()
            .child(head(title, []))
            .child(div().px(px(16.)).pb(px(16.)).child(text))
            .into_any_element()
    }
}
