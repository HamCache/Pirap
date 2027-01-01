use gpui_kit::prelude::*;
use gpui_kit::{AnyWindowHandle, Context, Entity, Subscription, Window};
use pirap_application::session::SessionError;
use pirap_components::{CardContent, CardEvent, CardOutcome, FollowedByACard, VariableCard};
use pirap_domain::DocPath;

use super::RequestScreen;
use super::model::{CardCommand, RequestCommand};
use super::sections::Section;
use crate::desk::trouble;

pub(super) struct PageCard {
    pub card: Entity<VariableCard>,
    pub window: Option<AnyWindowHandle>,
    shown: Option<CardContent>,
    over: Option<(DocPath, Section)>,
    _asks: Subscription,
}

impl PageCard {
    pub fn new(cx: &mut Context<RequestScreen>) -> Self {
        let card = cx.new(VariableCard::new);
        let asks = cx.subscribe(&card, |screen, _, event, cx| {
            screen.obey_the_card(event, cx)
        });
        Self {
            card,
            window: None,
            shown: None,
            over: None,
            _asks: asks,
        }
    }
}

pub(super) fn follow_with_the_card<T: FollowedByACard>(
    text: &Entity<T>,
    window: &mut Window,
    cx: &mut Context<RequestScreen>,
) {
    let text = text.clone();
    cx.defer_in(window, move |screen, window, cx| {
        VariableCard::follow(&screen.card.card, &text, window, cx).detach();
    });
}

impl RequestScreen {
    fn obey_the_card(&mut self, event: &CardEvent, cx: &mut Context<Self>) {
        let command = match event {
            CardEvent::Opened(name) => self.model.page.as_ref().map(|page| CardCommand::Open {
                path: page.item.path.clone(),
                name: name.clone(),
            }),
            CardEvent::Closed => {
                self.card.shown = None;
                Some(CardCommand::Close)
            }
            CardEvent::SaveAsked {
                side,
                value,
                answer,
            } => Some(CardCommand::Save {
                side: *side,
                value: value.clone(),
                answer: *answer,
            }),
            CardEvent::UndoAsked(sides) => Some(CardCommand::Undo(sides.clone())),
            CardEvent::ClearAsked => Some(CardCommand::Clear),
            CardEvent::RevealAsked(side) => Some(CardCommand::Reveal(*side)),
            CardEvent::CopyAsked(side) => Some(CardCommand::Copy(*side)),
            CardEvent::OpenAsked(document) => Some(CardCommand::OpenPage(document.clone())),
        };
        if let Some(command) = command {
            self.send(RequestCommand::Card(command), cx);
        }
    }

    pub(super) fn show_the_card(
        &mut self,
        content: CardContent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.card.shown = Some(content.clone());
        self.card
            .card
            .update(cx, |card, cx| card.show(content, window, cx));
    }

    pub(super) fn leave_the_card(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.card.card.update(cx, |card, cx| card.leave(window, cx));
    }

    pub(super) fn leave_the_card_soon(&self, cx: &mut Context<Self>) {
        let (window, card) = (self.card.window, self.card.card.clone());
        cx.defer(move |cx| {
            if let Some(window) = window {
                let _ = window.update(cx, |_, window, cx| {
                    card.update(cx, |card, cx| card.leave(window, cx));
                });
            }
        });
    }

    pub(super) fn dismiss_the_card(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(content) = self.card.shown.take() else {
            return;
        };
        let document = content.environment.holder.document.clone();
        let reason = trouble::words(&SessionError::NotOpen(document), None).text(cx);
        self.card.card.update(cx, |card, cx| {
            card.leave(window, cx);
            if card.is_open() {
                card.tell(CardOutcome::Failed(reason), content, window, cx);
            }
        });
    }

    pub(super) fn follow_the_section(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let page = self.model.page.as_ref();
        let here = page.map(|page| (page.item.path.clone(), self.section_of(&page.item.path)));
        let before = std::mem::replace(&mut self.card.over, here.clone());
        let has_another = before
            .zip(here)
            .is_some_and(|((before, was), (now, is))| before == now && was != is);
        if has_another {
            cx.defer_in(window, Self::leave_the_card);
        }
    }
}
