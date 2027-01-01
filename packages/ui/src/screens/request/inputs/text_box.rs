use std::cell::RefCell;
use std::rc::Rc;

use gpui_kit::prelude::*;
use gpui_kit::{Context, Entity, SharedString, Subscription, Window};
use pirap_components::{KnownNames, VariableEvent, VariableField, VariableText};
use pirap_domain::request::Request;

use crate::screens::request::RequestScreen;
use crate::screens::request::card::follow_with_the_card;
use crate::screens::request::model::{Page, RequestChange};

type Read = dyn Fn(&Page) -> String;
type Write = dyn Fn(&str, &Page) -> Option<RequestChange>;
type Keeps = dyn Fn(&str, &Page) -> Option<String>;

fn unchanged_when(allows: impl Fn(&str) -> bool + 'static) -> Box<Keeps> {
    Box::new(move |typed, _| allows(typed).then(|| typed.to_owned()))
}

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
        Self::filled(
            id,
            unchanged_when(allows),
            Rc::new(move |page| read(&page.request)),
            Box::new(move |typed, page| write(typed, &page.request)),
            page,
            window,
            cx,
        )
    }

    pub fn of_a_page(
        id: impl Into<SharedString>,
        allows: impl Fn(&str) -> bool + 'static,
        read: impl Fn(&Page) -> String + 'static,
        write: impl Fn(&str, &Page) -> Option<RequestChange> + 'static,
        page: &Page,
        window: &mut Window,
        cx: &mut Context<RequestScreen>,
    ) -> Self {
        Self::filled(
            id,
            unchanged_when(allows),
            Rc::new(read),
            Box::new(write),
            page,
            window,
            cx,
        )
    }

    pub fn kept_as(
        id: impl Into<SharedString>,
        keeps: impl Fn(&str, &Page) -> Option<String> + 'static,
        read: impl Fn(&Page) -> String + 'static,
        write: impl Fn(&str, &Page) -> Option<RequestChange> + 'static,
        page: &Page,
        window: &mut Window,
        cx: &mut Context<RequestScreen>,
    ) -> Self {
        Self::filled(
            id,
            Box::new(keeps),
            Rc::new(read),
            Box::new(write),
            page,
            window,
            cx,
        )
    }

    fn filled(
        id: impl Into<SharedString>,
        keeps: Box<Keeps>,
        read: Rc<Read>,
        write: Box<Write>,
        page: &Page,
        window: &mut Window,
        cx: &mut Context<RequestScreen>,
    ) -> Self {
        let first = read(page);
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
                let change = screen.model.page.as_ref().and_then(|page| {
                    let mut held = held.borrow_mut();
                    let before = held.get_or_insert_with(|| reads(page));
                    let kept = keeps(&typed, page).unwrap_or_else(|| before.clone());
                    heard.replace(Some(kept.clone()));
                    (reads(page) != kept).then(|| write(&kept, page)).flatten()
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
        let says = (self.read)(page);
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

    pub fn focus(&self, window: &mut Window, cx: &mut Context<RequestScreen>) {
        self.text.update(cx, |text, cx| text.focus(window, cx));
    }

    pub fn typed(&self, cx: &gpui_kit::App) -> SharedString {
        self.text.read(cx).text(cx)
    }

    pub fn is_wrong(&self, page: &Page, cx: &gpui_kit::App) -> bool {
        self.text.read(cx).text(cx).as_ref() != (self.read)(page)
    }

    pub fn field(&self, label: impl Into<SharedString>, names: &KnownNames) -> VariableField {
        VariableField::new(self.id.clone(), label, &self.text).names(names)
    }
}
