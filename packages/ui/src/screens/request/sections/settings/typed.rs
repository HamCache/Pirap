use std::cell::{Cell, RefCell};
use std::rc::Rc;

use gpui_kit::prelude::*;
use gpui_kit::{App, Context, Entity, Subscription, Window};
use pirap_components::{KnownNames, VariableEvent, VariableField, VariableText};
use pirap_domain::request::RequestSettings;
use pirap_text::Msg;

use super::altered;
use crate::screens::request::RequestScreen;
use crate::screens::request::card::follow_with_the_card;
use crate::screens::request::model::{Page, RequestChange};

type Read = fn(&RequestSettings) -> String;
type Parse = fn(&str, &mut RequestSettings) -> Result<(), Msg>;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Commit {
    AsTyped,
    OnLeave,
}

#[derive(Clone)]
struct Taking {
    read: Read,
    parse: Parse,
    said: Rc<RefCell<Option<String>>>,
    before: Rc<RefCell<Option<RequestSettings>>>,
}

impl Taking {
    fn take(&self, screen: &RequestScreen, typed: &str, cx: &mut Context<RequestScreen>) {
        if let Some(change) = self.taken(screen, typed) {
            screen.change(change, cx);
        }
    }

    fn taken(&self, screen: &RequestScreen, typed: &str) -> Option<RequestChange> {
        let said = self.said.borrow().clone();
        if said.is_none_or(|said| said == typed) {
            return None;
        }
        altered(screen, |settings| {
            let mut before = self.before.borrow_mut();
            let before = before.get_or_insert_with(|| settings.clone());
            if (self.parse)(typed, settings).is_err() && !typed.trim().is_empty() {
                settings.clone_from(before);
            }
            self.said.replace(Some((self.read)(settings)));
        })
    }
}

pub(super) struct TypedBox {
    pub id: &'static str,
    text: Entity<VariableText>,
    taking: Taking,
    commit: Rc<Cell<Commit>>,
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
        let taking = Taking {
            read,
            parse,
            said: Rc::new(RefCell::new(Some(first.clone()))),
            before: Rc::new(RefCell::new(None)),
        };
        let text = cx.new(|cx| VariableText::new(first, window, cx));
        follow_with_the_card(&text, window, cx);
        let heard = taking.clone();
        let commit = Rc::new(Cell::new(Commit::AsTyped));
        let taken = commit.clone();
        let typing = cx.subscribe(&text, move |screen, text, event, cx| {
            let typed = text.read(cx).text(cx);
            match event {
                VariableEvent::Changed => {
                    if taken.get() == Commit::AsTyped {
                        heard.take(screen, &typed, cx);
                    }
                    cx.notify();
                }
                VariableEvent::EnterPressed { with_command } => {
                    if taken.get() == Commit::OnLeave {
                        heard.take(screen, &typed, cx);
                    }
                    if *with_command {
                        screen.send_now(cx);
                    }
                }
                VariableEvent::Blurred => {
                    if taken.get() == Commit::OnLeave {
                        heard.take(screen, &typed, cx);
                    }
                    heard.before.replace(None);
                }
                _ => {}
            }
        });
        Self {
            id,
            text,
            taking,
            commit,
            _typing: typing,
        }
    }

    pub fn left(&self, screen: &RequestScreen, cx: &App) -> Option<RequestChange> {
        if self.commit.get() != Commit::OnLeave {
            return None;
        }
        let typed = self.text.read(cx).text(cx);
        self.taking.taken(screen, &typed)
    }

    pub fn taken_on_leave(self) -> Self {
        self.commit.set(Commit::OnLeave);
        self
    }

    pub fn follow(&mut self, page: &Page, window: &mut Window, cx: &mut Context<RequestScreen>) {
        let says = (self.taking.read)(&page.request.settings);
        if self.taking.said.borrow().as_ref() != Some(&says) {
            self.taking.said.replace(Some(says.clone()));
            self.taking.before.replace(None);
            self.text
                .update(cx, |text, cx| text.set_text(says, window, cx));
        }
    }

    pub fn revert(&mut self) {
        self.taking.said.replace(None);
        self.taking.before.replace(None);
    }

    pub fn wrong(&self, page: &Page, cx: &App) -> Option<Msg> {
        let typed = self.text.read(cx).text(cx);
        (self.taking.parse)(&typed, &mut page.request.settings.clone()).err()
    }

    pub fn field(&self, label: Msg, names: &KnownNames, cx: &App) -> VariableField {
        VariableField::new(self.id, label.text(cx), &self.text).names(names)
    }
}
