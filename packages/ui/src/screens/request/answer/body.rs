use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, Context, Entity, Window, div};
use pirap_components::{CodeEditor, CodeLanguage, CodeText, Mark, words};
use pirap_text::Msg;

use super::{Part, centred};
use crate::screens::request::RequestScreen;
use crate::screens::request::outcome::Got;

pub(super) struct Body {
    code: Entity<CodeText>,
}

impl Part for Body {
    fn mark(_: &Got) -> Mark {
        Mark::Nothing
    }

    fn new(got: &Got, window: &mut Window, cx: &mut Context<RequestScreen>) -> Self {
        let text = String::from_utf8_lossy(&got.answer.body).into_owned();
        Self {
            code: cx.new(|cx| CodeText::without_variables(CodeLanguage::Json, text, window, cx)),
        }
    }

    fn draw(&mut self, got: &Got, _: &mut Window, cx: &mut Context<RequestScreen>) -> AnyElement {
        if got.answer.body.is_empty() {
            return centred(cx)
                .child(words(Msg::RequestNoBody.text(cx)))
                .into_any_element();
        }
        let label = Msg::RequestAnswerBody.text(cx);
        div()
            .flex_1()
            .min_h_0()
            .child(CodeEditor::new("answer-body", label, &self.code).read_only(true))
            .into_any_element()
    }
}
