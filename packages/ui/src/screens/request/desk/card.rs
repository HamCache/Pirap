use std::collections::BTreeMap;

use gpui_kit::{App, Context, SharedString, Window};
use pirap_application::ports::StoreError;
use pirap_application::session::{
    CardSlot as Slot, DraftBeside, SessionError, ShownValue, Standing, VariableCard as Found,
};
use pirap_components::{
    CardContent, CardHolder, CardInUse, CardSlot, CardStanding, CardValue, NoCollection,
};
use pirap_domain::{DocPath, VarName};

use crate::desk::{Desk, trouble};
use crate::screens::request::model::CardCommand;

pub(super) struct AskedAbout {
    path: DocPath,
    name: VarName,
}

impl Desk {
    pub(super) fn obey_card(
        &mut self,
        command: CardCommand,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(open) = &mut self.open else {
            return;
        };
        open.request.card = match command {
            CardCommand::Open { path, name } => Some(AskedAbout { path, name }),
            CardCommand::Close => None,
        };
        self.show_the_card(window, cx);
    }

    pub(super) fn show_the_card(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(open) = &self.open else {
            return;
        };
        let Some(asked) = &open.request.card else {
            return;
        };
        let run = BTreeMap::new();
        let found = open.session.variable_card(&asked.path, &asked.name, &run);
        let content = content_of(found, cx);
        let screen = self.shell.read(cx).request.clone();
        let card = screen.read(cx).card.card.clone();
        card.update(cx, |card, cx| card.show(content, window, cx));
    }
}

fn content_of(found: Found, cx: &App) -> CardContent {
    CardContent {
        name: found.name,
        in_use: found.in_use.map(|in_use| CardInUse {
            value: value_of(in_use.value),
            level: in_use.level,
            source: in_use.source,
            holder: in_use.holder.map(|holder| CardHolder {
                document: holder.document,
                title: holder.title.into(),
            }),
        }),
        is_secret_somewhere: found.is_secret_somewhere,
        collection: found
            .collection
            .map(|slot| slot_of(slot, cx))
            .ok_or(NoCollection::LostRequest),
        environment: slot_of(found.environment, cx),
    }
}

fn slot_of(slot: Slot, cx: &App) -> CardSlot {
    let document = slot.place.path().clone();
    let problem = slot.problem.map(|problem| words_of(problem, &document, cx));
    CardSlot {
        holder: CardHolder {
            document,
            title: slot.title.into(),
        },
        value: slot.value.map(value_of),
        standing: match slot.standing {
            Standing::Empty => CardStanding::Empty,
            Standing::InUse => CardStanding::InUse,
            Standing::Overridden => CardStanding::Overridden,
            Standing::SwitchedOff => CardStanding::SwitchedOff,
        },
        is_in_a_draft: slot.draft == DraftBeside::OfThisVariable,
        problem,
    }
}

fn words_of(problem: StoreError, path: &DocPath, cx: &App) -> SharedString {
    trouble::words(&SessionError::Store(problem), Some(path)).text(cx)
}

fn value_of(value: ShownValue) -> CardValue {
    match value {
        ShownValue::Plain(text) => CardValue::Plain(text.into()),
        ShownValue::Secret {
            is_on_this_computer,
        } => CardValue::Secret {
            is_on_this_computer,
        },
    }
}
