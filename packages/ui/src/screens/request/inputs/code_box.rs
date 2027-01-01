use std::rc::Rc;

use gpui_kit::prelude::*;
use gpui_kit::{Context, Entity, SharedString, Subscription, Window};
use pirap_components::{CodeEditor, CodeEvent, CodeLanguage, CodeText, KnownNames};
use pirap_domain::request::Request;

use crate::screens::request::RequestScreen;
use crate::screens::request::model::{Page, RequestChange};

type Read = dyn Fn(&Request) -> &str;

pub(in crate::screens::request) struct CodeBox {
    id: SharedString,
    code: Entity<CodeText>,
    read: Rc<Read>,
    _typing: Subscription,
}

impl CodeBox {
    pub fn new(
        id: impl Into<SharedString>,
        code: Entity<CodeText>,
        read: impl Fn(&Request) -> &str + 'static,
        write: impl Fn(String, &Request) -> RequestChange + 'static,
        cx: &mut Context<RequestScreen>,
    ) -> Self {
        let read: Rc<Read> = Rc::new(read);
        let reads = read.clone();
        let typing = cx.subscribe(&code, move |screen, code, event, cx| match event {
            CodeEvent::Changed => {
                let typed = code.read(cx).text(cx);
                let request = screen.model.page.as_ref().map(|page| &page.request);
                let change = request
                    .filter(|request| reads(request) != typed.as_ref())
                    .map(|request| write(typed.to_string(), request));
                if let Some(change) = change {
                    screen.change(change, cx);
                }
            }
            CodeEvent::CommandEnterPressed => screen.send_now(cx),
            CodeEvent::Focused | CodeEvent::Blurred => {}
        });
        Self {
            id: id.into(),
            code,
            read,
            _typing: typing,
        }
    }

    pub fn of_variables(
        id: impl Into<SharedString>,
        language: CodeLanguage,
        read: impl Fn(&Request) -> &str + 'static,
        write: impl Fn(String, &Request) -> RequestChange + 'static,
        page: &Page,
        window: &mut Window,
        cx: &mut Context<RequestScreen>,
    ) -> Self {
        let text = read(&page.request).to_owned();
        let code = cx.new(|cx| CodeText::new(language, text, window, cx));
        Self::new(id, code, read, write, cx)
    }

    pub fn of_a_script(
        id: impl Into<SharedString>,
        read: impl Fn(&Request) -> &str + 'static,
        write: impl Fn(String, &Request) -> RequestChange + 'static,
        page: &Page,
        window: &mut Window,
        cx: &mut Context<RequestScreen>,
    ) -> Self {
        let text = read(&page.request).to_owned();
        let code =
            cx.new(|cx| CodeText::without_variables(CodeLanguage::JavaScript, text, window, cx));
        Self::new(id, code, read, write, cx)
    }

    pub fn follow(&mut self, page: &Page, window: &mut Window, cx: &mut Context<RequestScreen>) {
        let says = (self.read)(&page.request);
        if self.code.read(cx).text(cx).as_ref() != says {
            let says = says.to_owned();
            self.code
                .update(cx, |code, cx| code.set_text(says, window, cx));
        }
    }

    pub fn code(&self) -> &Entity<CodeText> {
        &self.code
    }

    pub fn editor(&self, label: impl Into<SharedString>, names: &KnownNames) -> CodeEditor {
        CodeEditor::new(self.id.clone(), label, &self.code).names(names)
    }
}
