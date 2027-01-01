use gpui_kit::prelude::*;
use gpui_kit::{Context, Entity, Subscription, Window};
use pirap_application::session::EditPlace;
use pirap_components::{KnownNames, VariableEvent, VariableText};
use pirap_domain::request::Request;
use pirap_domain::{BranchKey, DocPath};

use super::RequestScreen;
use super::card::{PageCard, follow_with_the_card};
use super::group::GroupTabs;
use super::inputs::Secrets;
use super::model::{Page, RequestChange, RequestCommand};
use super::sections::Sections;

#[derive(Debug, Clone, PartialEq, Eq)]
struct Edited {
    branch: Option<BranchKey>,
    path: DocPath,
}

impl Edited {
    fn of(page: &Page) -> Self {
        Self {
            branch: page.place.as_ref().map(EditPlace::branch).cloned(),
            path: page.item.path.clone(),
        }
    }
}

pub(super) struct Editor {
    edited: Edited,
    pub names: KnownNames,
    pub address: Entity<VariableText>,
    pub secrets: Secrets,
    pub sections: Sections,
    pub group: GroupTabs,
    _typing: Subscription,
}

fn is_what_the_line_says(line: &str, request: &Request) -> bool {
    let mut typed = request.clone();
    typed.type_address(line);
    typed == *request
}

impl Editor {
    fn new(page: &Page, window: &mut Window, cx: &mut Context<RequestScreen>) -> Self {
        let address = cx.new(|cx| VariableText::new(page.request.address_line(), window, cx));
        follow_with_the_card(&address, window, cx);
        let typing = cx.subscribe(&address, |screen, address, event, cx| match event {
            VariableEvent::Changed => {
                let line = address.read(cx).text(cx);
                let page = screen.model.page.as_ref();
                if page.is_some_and(|page| !is_what_the_line_says(&line, &page.request)) {
                    screen.change(RequestChange::Address(line.to_string()), cx);
                }
            }
            VariableEvent::EnterPressed { with_command: true } => screen.send_now(cx),
            VariableEvent::EnterPressed {
                with_command: false,
            }
            | VariableEvent::Focused
            | VariableEvent::Blurred
            | VariableEvent::Pointed(_)
            | VariableEvent::Reached(_)
            | VariableEvent::Entered(_) => {}
        });
        Self {
            edited: Edited::of(page),
            names: page.around.names.iter().cloned().collect(),
            address,
            secrets: Secrets::default(),
            sections: Sections::default(),
            group: GroupTabs::default(),
            _typing: typing,
        }
    }

    fn follow(
        &mut self,
        before: Option<&Page>,
        page: &Page,
        window: &mut Window,
        cx: &mut Context<RequestScreen>,
    ) {
        if before.is_none_or(|before| before.around.names != page.around.names) {
            self.names = page.around.names.iter().cloned().collect();
        }
        let line = self.address.read(cx).text(cx);
        if !is_what_the_line_says(&line, &page.request) {
            let line = page.request.address_line();
            self.address
                .update(cx, |address, cx| address.set_text(line, window, cx));
        }
        self.secrets.follow(before, page, window, cx);
        self.sections.follow(page, window, cx);
        self.group.follow(page, window, cx);
    }
}

impl RequestScreen {
    pub(super) fn follow_the_page(
        &mut self,
        before: Option<&Page>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(page) = self.model.page.clone() else {
            self.card = PageCard::new(cx);
            self.editor = None;
            return;
        };
        match &mut self.editor {
            Some(editor) if editor.edited == Edited::of(&page) => {
                editor.follow(before, &page, window, cx);
            }
            _ => {
                self.card = PageCard::new(cx);
                self.editor = Some(Editor::new(&page, window, cx));
            }
        }
    }

    pub(super) fn change(&self, change: RequestChange, cx: &mut Context<Self>) {
        let page = self.model.page.as_ref();
        if let Some(place) = page.and_then(|page| page.place.clone()) {
            self.send(RequestCommand::Edit { place, change }, cx);
        }
    }
}
