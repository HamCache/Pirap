use gpui_kit::prelude::*;
use gpui_kit::{Context, Entity, Subscription, Window};
use pirap_application::session::SessionError;
use pirap_components::{CardContent, CardEvent, CardOutcome, FollowedByACard, VariableCard};

use super::RequestScreen;
use super::model::{CardCommand, RequestCommand};
use crate::desk::trouble;

pub(super) struct PageCard {
    pub card: Entity<VariableCard>,
    shown: Option<CardContent>,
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
            shown: None,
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
}
