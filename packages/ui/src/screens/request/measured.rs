use gpui_kit::{App, Context, Entity, UniformListScrollHandle, Window};
use pirap_components::CodeText;

use super::RequestScreen;
use super::outcome::Reply;
use super::sections::Section;

impl RequestScreen {
    pub(crate) fn list(&self) -> UniformListScrollHandle {
        self.side_scroll.clone()
    }

    fn body_code(&self) -> Option<&Entity<CodeText>> {
        self.editor.as_ref()?.sections.body_code()
    }

    pub(crate) fn focus_the_address(&self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(editor) = &self.editor {
            editor
                .address
                .update(cx, |address, cx| address.focus(window, cx));
        }
    }

    pub(crate) fn show_the_body(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.show_section(Section::Body, window, cx);
    }

    pub(crate) fn focus_the_body(&self, line: usize, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(code) = self.body_code() {
            code.update(cx, |code, cx| {
                code.focus(window, cx);
                code.jump_to(line, window, cx);
            });
        }
    }

    pub(crate) fn typed_address(&self, cx: &App) -> String {
        self.editor.as_ref().map_or_else(String::new, |editor| {
            editor.address.read(cx).text(cx).to_string()
        })
    }

    pub(crate) fn typed_body(&self, cx: &App) -> String {
        self.body_code()
            .map_or_else(String::new, |code| code.read(cx).text(cx).to_string())
    }

    pub(crate) fn has_drawn_the_answer(&self, cx: &App) -> bool {
        let Some(page) = &self.model.page else {
            return false;
        };
        let Reply::Answered(got) = &page.reply else {
            return false;
        };
        let parts = self.answer_parts.get(&page.item.path);
        parts.is_some_and(|parts| parts.has_drawn_the_lines_of(got, cx))
    }
}
