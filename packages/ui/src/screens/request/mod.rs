pub(crate) mod desk;
mod guard;
mod header;
mod method;
pub mod model;
mod questions;
mod sidebar;
#[cfg(any(feature = "dev", debug_assertions))]
pub mod states;
mod strip;

use std::collections::HashMap;

use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, Context, FocusHandle, ScrollHandle, ScrollStrategy, UniformListScrollHandle,
    Window, div,
};
use pirap_components::{Button, Notice, Reach};
use pirap_domain::DocPath;
use pirap_icons::Icon;
use pirap_text::Msg;

use crate::shared::Outbox;
use model::{RequestCommand, RequestModel};
use questions::Asking;
use sidebar::Naming;

pub const REQUEST_CONTEXT: &str = "PirapRequest";

pub struct RequestScreen {
    pub model: RequestModel,
    outbox: Outbox,
    naming: Option<Naming>,
    asking: Option<Asking>,
    tab_focus: HashMap<DocPath, FocusHandle>,
    tab_scroll: ScrollHandle,
    side_reach: Reach,
    side_scroll: UniformListScrollHandle,
}

impl RequestScreen {
    pub fn new(outbox: Outbox) -> Self {
        Self {
            model: RequestModel::default(),
            outbox,
            naming: None,
            asking: None,
            tab_focus: HashMap::new(),
            tab_scroll: ScrollHandle::new(),
            side_reach: Reach::default(),
            side_scroll: UniformListScrollHandle::new(),
        }
    }

    pub fn has_modal(&self) -> bool {
        self.asking.is_some()
    }

    pub fn enter(&mut self, cx: &mut Context<Self>) {
        self.naming = None;
        self.tab_focus.clear();
        self.side_scroll = UniformListScrollHandle::new();
        cx.notify();
    }

    pub fn set(&mut self, model: RequestModel, window: &mut Window, cx: &mut Context<Self>) {
        self.ask(model.question.as_ref(), window, cx);
        let has_moved = self.model.menu.active != model.menu.active;
        self.model = model;
        let menu = &self.model.menu;
        self.tab_focus
            .retain(|path, _| menu.tabs.iter().any(|tab| tab.path == *path));
        if has_moved {
            let is_active = |path: &DocPath| menu.active.as_ref() == Some(path);
            if let Some(tab) = menu.tabs.iter().position(|tab| is_active(&tab.path)) {
                self.tab_scroll.scroll_to_item(tab);
            }
            if let Some(row) = self.index_of_the_active() {
                self.side_scroll
                    .scroll_to_item(row, ScrollStrategy::Nearest);
            }
        }
        cx.notify();
    }

    pub fn has_tabs(&self) -> bool {
        !self.model.menu.tabs.is_empty()
    }

    pub fn close_the_active(&self, cx: &mut Context<Self>) {
        if let Some(active) = self.model.menu.active.clone() {
            self.send(RequestCommand::Close(active), cx);
        }
    }

    pub fn create(&self, cx: &mut Context<Self>) {
        self.send(RequestCommand::Create, cx);
    }

    fn nothing_open(&self, cx: &mut Context<Self>) -> AnyElement {
        Notice::new(
            Msg::RequestNothingOpen.text(cx),
            Msg::RequestNothingOpenAbout,
        )
        .action(
            Button::new("create-request", Msg::RequestNewRequest.text(cx))
                .primary()
                .icon(Icon::Plus)
                .on_click(cx.listener(|screen, _, _, cx| screen.create(cx))),
        )
        .into_any_element()
    }

    pub fn main(&mut self, _: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let notice = self.notice(cx);
        let strip = self.has_tabs().then(|| self.strip(cx));
        let page = self.model.page.clone();
        let body = match &page {
            Some(page) => match page.broken {
                Some(broken) => self.broken(page, broken, cx),
                None => self.header(page, cx),
            },
            None => self.nothing_open(cx),
        };
        let question = self.question(cx);
        div()
            .flex()
            .flex_col()
            .size_full()
            .min_w_0()
            .children(notice)
            .children(strip)
            .child(body)
            .children(question)
            .into_any_element()
    }
}
