use std::cell::RefCell;
use std::rc::Rc;

use gpui_kit::prelude::*;
use gpui_kit::{Context, Entity, SharedString, Subscription, Window};
use pirap_components::{KnownNames, VariableEvent, VariableField, VariableText};
use pirap_domain::request::Request;

use crate::screens::request::RequestScreen;
use crate::screens::request::card::follow_with_the_card;
use crate::screens::request::model::{Page, RequestChange};

type Read = dyn Fn(&Request) -> String;
type Write = dyn Fn(&str, &Request) -> Option<RequestChange>;

pub(in crate::screens::request) struct TextBox {
    id: SharedString,
    text: Entity<VariableText>,
    read: Rc<Read>,
    said: Rc<RefCell<Option<String>>>,
    before: Rc<RefCell<Option<String>>>,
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
        Self::checked(id, |_| true, read, write, page, window, cx)
    }

    pub fn checked(
        id: impl Into<SharedString>,
        allows: impl Fn(&str) -> bool + 'static,
        read: impl Fn(&Request) -> String + 'static,
        write: impl Fn(&str, &Request) -> Option<RequestChange> + 'static,
        page: &Page,
        window: &mut Window,
        cx: &mut Context<RequestScreen>,
    ) -> Self {
        let read: Rc<Read> = Rc::new(read);
        let write: Box<Write> = Box::new(write);
        let first = read(&page.request);
        let text = cx.new(|cx| VariableText::new(first.clone(), window, cx));
        follow_with_the_card(&text, window, cx);
        let said = Rc::new(RefCell::new(Some(first)));
        let heard = said.clone();
        let reads = read.clone();
        let before = Rc::new(RefCell::new(None::<String>));
        let held = before.clone();
        let typing = cx.subscribe(&text, move |screen, text, event, cx| match event {
            VariableEvent::Changed => {
                let typed = text.read(cx).text(cx);
                let request = screen.model.page.as_ref().map(|page| &page.request);
                let change = request.and_then(|request| {
                    let mut held = held.borrow_mut();
                    let before = held.get_or_insert_with(|| reads(request));
                    let kept = if allows(&typed) {
                        typed.as_ref()
                    } else {
                        before.as_str()
                    };
                    heard.replace(Some(kept.to_owned()));
                    (reads(request) != kept)
                        .then(|| write(kept, request))
                        .flatten()
                });
                if let Some(change) = change {
                    screen.change(change, cx);
                }
                cx.notify();
            }
            VariableEvent::EnterPressed { with_command: true } => screen.send_now(cx),
            VariableEvent::Blurred => {
                held.replace(None);
            }
            _ => {}
        });
        Self {
            id: id.into(),
            text,
            read,
            said,
            before,
            _typing: typing,
        }
    }

    pub fn follow(&mut self, page: &Page, window: &mut Window, cx: &mut Context<RequestScreen>) {
        let says = (self.read)(&page.request);
        if self.said.borrow().as_ref() != Some(&says) {
            self.said.replace(Some(says.clone()));
            self.before.replace(None);
            self.text
                .update(cx, |text, cx| text.set_text(says, window, cx));
        }
    }

    pub fn revert(&mut self) {
        self.said.replace(None);
        self.before.replace(None);
    }

    pub fn is_wrong(&self, page: &Page, cx: &gpui_kit::App) -> bool {
        self.text.read(cx).text(cx).as_ref() != (self.read)(&page.request)
    }

    pub fn field(&self, label: impl Into<SharedString>, names: &KnownNames) -> VariableField {
        VariableField::new(self.id.clone(), label, &self.text).names(names)
    }
}
