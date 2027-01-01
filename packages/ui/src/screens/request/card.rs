use gpui_kit::prelude::*;
use gpui_kit::{Context, Entity, Subscription, Window};
use pirap_components::{CardEvent, FollowedByACard, VariableCard};

use super::RequestScreen;
use super::model::{CardCommand, RequestCommand};

pub(super) struct PageCard {
    pub card: Entity<VariableCard>,
    _asks: Subscription,
}

impl PageCard {
    pub fn new(cx: &mut Context<RequestScreen>) -> Self {
        let card = cx.new(VariableCard::new);
        let asks = cx.subscribe(&card, |screen, _, event, cx| {
            screen.obey_the_card(event, cx)
        });
        Self { card, _asks: asks }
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
            CardEvent::Closed => Some(CardCommand::Close),
            CardEvent::SaveAsked { .. }
            | CardEvent::UndoAsked(_)
            | CardEvent::ClearAsked
            | CardEvent::RevealAsked(_)
            | CardEvent::CopyAsked(_)
            | CardEvent::OpenAsked(_) => None,
        };
        if let Some(command) = command {
            self.send(RequestCommand::Card(command), cx);
        }
    }
}
