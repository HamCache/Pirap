use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, Context, SharedString, Window, div, px};
use pirap_components::{Mark, rich, words};
use pirap_domain::request::AuthKind;
use pirap_text::Msg;
use pirap_themes::tokens;

use super::{Shown, Tab, dot_when};
use crate::screens::request::RequestScreen;
use crate::screens::request::model::Page;

pub(super) struct Auth;

impl Tab for Auth {
    fn mark(page: &Page) -> Mark {
        let kind = page.request.auth.as_ref().map(AuthKind::of);
        dot_when(kind.is_some_and(|kind| kind != Ok(AuthKind::None)))
    }

    fn new(_: &Page, _: &mut Window, _: &mut Context<RequestScreen>) -> Self {
        Self
    }

    fn follow(&mut self, _: &Page, _: &mut Window, _: &mut Context<RequestScreen>) {}

    fn draw(
        &mut self,
        shown: Shown<'_>,
        window: &mut Window,
        cx: &mut Context<RequestScreen>,
    ) -> AnyElement {
        let slots = shown.page.secrets.iter().map(|field| &field.slot);
        let mut fields = Vec::new();
        for slot in slots {
            let Some(name) = slot.as_str().strip_prefix("auth/") else {
                continue;
            };
            let label = SharedString::from(name.to_owned());
            let field = (shown.secrets).field(&label, slot, shown.page, shown.names, window, cx);
            fields.push(
                div()
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .child(words(label).w(px(140.)).flex_none())
                    .child(field),
            );
        }
        div()
            .id("auth")
            .size_full()
            .flex()
            .flex_col()
            .gap(px(12.))
            .p(px(16.))
            .overflow_y_scroll()
            .children(fields)
            .child(rich(&Msg::AuthSecretsAt, cx).text_color(tokens(cx).muted))
            .into_any_element()
    }
}
