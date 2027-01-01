use std::cell::RefCell;
use std::rc::Rc;

use gpui_kit::prelude::*;
use gpui_kit::{App, Context, Entity, Subscription, Window};
use pirap_components::{KnownNames, VariableEvent, VariableField, VariableText};
use pirap_domain::request::RequestSettings;
use pirap_text::Msg;

use super::alter;
use crate::screens::request::RequestScreen;
use crate::screens::request::model::Page;

type Read = fn(&RequestSettings) -> String;
type Parse = fn(&str, &mut RequestSettings) -> Result<(), Msg>;

pub(super) struct TypedBox {
    pub id: &'static str,
    text: Entity<VariableText>,
    read: Read,
    parse: Parse,
    said: Rc<RefCell<Option<String>>>,
    _typing: Subscription,
}

impl TypedBox {
    pub fn new(
        id: &'static str,
        read: Read,
        parse: Parse,
        page: &Page,
        window: &mut Window,
        cx: &mut Context<RequestScreen>,
    ) -> Self {
        let first = read(&page.request.settings);
        let said = Rc::new(RefCell::new(Some(first.clone())));
        let text = cx.new(|cx| VariableText::new(first, window, cx));
        let heard = said.clone();
        let typing = cx.subscribe(&text, move |screen, text, event, cx| match event {
            VariableEvent::Changed => {
                let typed = text.read(cx).text(cx);
                if heard.borrow().as_deref() == Some(typed.as_ref()) {
                    return;
                }
                alter(screen, cx, |settings| {
                    let _ = parse(&typed, settings);
                    heard.replace(Some(read(settings)));
                });
                cx.notify();
            }
            VariableEvent::EnterPressed { with_command: true } => screen.send_now(cx),
            _ => {}
        });
        Self {
            id,
            text,
            read,
            parse,
            said,
            _typing: typing,
        }
    }

    pub fn follow(&mut self, page: &Page, window: &mut Window, cx: &mut Context<RequestScreen>) {
        let says = (self.read)(&page.request.settings);
        if self.said.borrow().as_ref() != Some(&says) {
            self.said.replace(Some(says.clone()));
            self.text
                .update(cx, |text, cx| text.set_text(says, window, cx));
        }
    }

    pub fn revert(&mut self) {
        self.said.replace(None);
    }

    pub fn wrong(&self, page: &Page, cx: &App) -> Option<Msg> {
        let typed = self.text.read(cx).text(cx);
        (self.parse)(&typed, &mut page.request.settings.clone()).err()
    }

    pub fn field(&self, label: Msg, names: &KnownNames, cx: &App) -> VariableField {
        VariableField::new(self.id, label.text(cx), &self.text).names(names)
    }
}
