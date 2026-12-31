use std::rc::Rc;

use gpui_kit::prelude::*;
use gpui_kit::{Context, Entity, SharedString, Subscription, Window};
use pirap_components::{KnownNames, VariableEvent, VariableField, VariableText};
use pirap_domain::request::Request;

use crate::screens::request::RequestScreen;
use crate::screens::request::model::{Page, RequestChange};

type Read = dyn Fn(&Request) -> String;
type Write = dyn Fn(&str, &Request) -> Option<RequestChange>;

pub(in crate::screens::request) struct TextBox {
    id: SharedString,
    text: Entity<VariableText>,
    read: Rc<Read>,
    said: String,
    _typing: Subscription,
}

impl TextBox {
    pub fn new(
        id: impl Into<SharedString>,
        read: impl Fn(&Request) -> String + 'static,
        write: impl Fn(&str, &Request) -> Option<RequestChange> + 'static,
        page: &Page,
        window: &mut Window,
        cx: &mut Context<RequestScreen>,
    ) -> Self {
        let read: Rc<Read> = Rc::new(read);
        let write: Box<Write> = Box::new(write);
        let said = read(&page.request);
        let text = cx.new(|cx| VariableText::new(said.clone(), window, cx));
        let reads = read.clone();
        let typing = cx.subscribe(&text, move |screen, text, event, cx| match event {
            VariableEvent::Changed => {
                let typed = text.read(cx).text(cx);
                let request = screen.model.page.as_ref().map(|page| &page.request);
                let change = request
                    .filter(|request| reads(request) != typed.as_ref())
                    .and_then(|request| write(&typed, request));
                if let Some(change) = change {
                    screen.change(change, cx);
                }
                cx.notify();
            }
            VariableEvent::EnterPressed { with_command: true } => screen.send_now(cx),
            _ => {}
        });
        Self {
            id: id.into(),
            text,
            read,
            said,
            _typing: typing,
        }
    }

    pub fn follow(&mut self, page: &Page, window: &mut Window, cx: &mut Context<RequestScreen>) {
        let says = (self.read)(&page.request);
        if says != self.said {
            self.said.clone_from(&says);
            self.text
                .update(cx, |text, cx| text.set_text(says, window, cx));
        }
    }

    pub fn is_wrong(&self, page: &Page, cx: &gpui_kit::App) -> bool {
        self.text.read(cx).text(cx).as_ref() != (self.read)(&page.request)
    }

    pub fn field(&self, label: impl Into<SharedString>, names: &KnownNames) -> VariableField {
        VariableField::new(self.id.clone(), label, &self.text).names(names)
    }
}
