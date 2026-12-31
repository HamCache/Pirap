use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, Context, Window, div, px};
use pirap_components::{Button, Mark, words};
use pirap_domain::request::RequestSettings;
use pirap_text::Msg;

use super::{Shown, Tab, dot_when};
use crate::screens::request::RequestScreen;
use crate::screens::request::inputs::{TextBox, head};
use crate::screens::request::model::{Page, RequestChange};

pub(super) struct Settings {
    timeout: TextBox,
}

impl Tab for Settings {
    fn mark(page: &Page) -> Mark {
        dot_when(!page.request.settings.is_default())
    }

    fn new(page: &Page, window: &mut Window, cx: &mut Context<RequestScreen>) -> Self {
        Self {
            timeout: TextBox::new(
                "timeout",
                |request| request.settings.timeout_ms.to_string(),
                |typed, request| {
                    let timeout_ms = typed.trim().parse().ok()?;
                    let settings = RequestSettings {
                        timeout_ms,
                        ..request.settings.clone()
                    };
                    Some(RequestChange::Settings(Box::new(settings)))
                },
                page,
                window,
                cx,
            ),
        }
    }

    fn follow(&mut self, page: &Page, window: &mut Window, cx: &mut Context<RequestScreen>) {
        self.timeout.follow(page, window, cx);
    }

    fn draw(
        &mut self,
        shown: Shown<'_>,
        _: &mut Window,
        cx: &mut Context<RequestScreen>,
    ) -> AnyElement {
        let reset = Button::new("reset-settings", Msg::ConfigReset.text(cx))
            .disabled(shown.page.request.settings.is_default())
            .on_click(cx.listener(|screen, _, _, cx| {
                let usual = Box::new(RequestSettings::default());
                screen.change(RequestChange::Settings(usual), cx);
            }));
        let timeout = self
            .timeout
            .field(Msg::ConfigTimeout.text(cx), shown.names)
            .wrong(self.timeout.is_wrong(shown.page, cx));
        div()
            .id("request-settings")
            .size_full()
            .overflow_y_scroll()
            .child(head(
                Msg::ConfigConnection.text(cx),
                [reset.into_any_element()],
            ))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .px(px(16.))
                    .child(words(Msg::ConfigTimeout.text(cx)).flex_1())
                    .child(div().w(px(90.)).child(timeout)),
            )
            .into_any_element()
    }
}
