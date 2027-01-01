use std::fmt;

use gpui_kit::{App, SharedString};
use pirap_domain::{DocKind, DocPath, Level, SecretValue, ValueSource, VarName};
use pirap_text::Msg;

#[derive(Clone, PartialEq, Eq)]
pub enum CardValue {
    Plain(SharedString),
    Secret { is_on_this_computer: bool },
}

impl fmt::Debug for CardValue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Plain(_) => "Plain",
            Self::Secret { .. } => "Secret",
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CardStanding {
    Empty,
    InUse,
    Overridden,
    SwitchedOff,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CardHolder {
    pub document: DocPath,
    pub title: SharedString,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CardInUse {
    pub value: CardValue,
    pub level: Level,
    pub source: ValueSource,
    pub holder: Option<CardHolder>,
}

impl CardHolder {
    pub(super) fn is_global(&self) -> bool {
        self.document.kind() == DocKind::Globals
    }

    pub(super) fn place(&self, side: CardSide, cx: &App) -> SharedString {
        let title = self.title.to_string();
        match side {
            CardSide::Collection => Msg::CardPlaceVars { title },
            CardSide::Environment if self.is_global() => Msg::CardGlobal,
            CardSide::Environment => Msg::CardPlaceEnvironment { title },
        }
        .text(cx)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CardSlot {
    pub holder: CardHolder,
    pub value: Option<CardValue>,
    pub standing: CardStanding,
    pub is_in_a_draft: bool,
    pub problem: Option<SharedString>,
}

impl CardSlot {
    pub(super) fn file(&self) -> String {
        file_name(&self.holder.document)
    }

    pub(super) fn is_not_on_this_computer(&self) -> bool {
        self.value
            == Some(CardValue::Secret {
                is_on_this_computer: false,
            })
    }
}

fn file_name(document: &DocPath) -> String {
    let path = document.as_str();
    path.rsplit_once('/')
        .map_or(path, |(_, name)| name)
        .to_owned()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoCollection {
    HeaderSet,
    LostRequest,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CardContent {
    pub name: VarName,
    pub in_use: Option<CardInUse>,
    pub is_secret_somewhere: bool,
    pub collection: Result<CardSlot, NoCollection>,
    pub environment: CardSlot,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CardSide {
    Collection,
    Environment,
}

pub(super) const SIDES: [CardSide; 2] = [CardSide::Collection, CardSide::Environment];

impl CardContent {
    pub(super) fn slot(&self, side: CardSide) -> Option<&CardSlot> {
        match side {
            CardSide::Collection => self.collection.as_ref().ok(),
            CardSide::Environment => Some(&self.environment),
        }
    }

    pub(super) fn slots(&self) -> impl Iterator<Item = (CardSide, &CardSlot)> {
        let slots = SIDES.into_iter();
        slots.filter_map(|side| Some((side, self.slot(side)?)))
    }

    pub(super) fn holds_a_secret(&self, slot: &CardSlot) -> bool {
        match slot.value {
            Some(CardValue::Secret { .. }) => true,
            Some(CardValue::Plain(_)) => false,
            None => self.is_secret_somewhere,
        }
    }

    pub(super) fn is_shown_as_secret(&self) -> bool {
        let is_secret = |value: &CardValue| matches!(value, CardValue::Secret { .. });
        let is_used = self
            .in_use
            .as_ref()
            .is_some_and(|one| is_secret(&one.value));
        let mut values = self.slots().filter_map(|(_, slot)| slot.value.as_ref());
        is_used || values.any(is_secret)
    }

    pub(super) fn adds_a_secret(&self) -> bool {
        self.is_secret_somewhere && self.slots().any(|(_, slot)| slot.value.is_none())
    }

    pub(super) fn used_from_elsewhere(&self) -> Option<&CardInUse> {
        self.in_use.as_ref().filter(|in_use| {
            let holder = in_use.holder.as_ref();
            let is_in_a_slot = holder.is_some_and(|holder| {
                (self.slots()).any(|(_, slot)| slot.holder.document == holder.document)
            });
            in_use.source == ValueSource::LocalFile || !is_in_a_slot
        })
    }

    pub(super) fn place(&self, side: CardSide, cx: &App) -> SharedString {
        self.slot(side)
            .map(|slot| slot.holder.place(side, cx))
            .unwrap_or_default()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CardQuestion {
    LooksSecret { copy_of: Option<CopiedSecret> },
    SecretElsewhere { title: SharedString },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CopiedSecret {
    pub variable: VarName,
    pub title: SharedString,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CardAnswer {
    KeepSecret,
    SaveAsItIs,
    NotASecret,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CardOutcome {
    Saved,
    NothingToSave,
    NeedsAnswer(CardQuestion),
    ChangedElsewhere,
    IsInADraft,
    Failed(SharedString),
    Undone,
    CouldNotUndo(CardSide),
    Copied,
    CopyFailed,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CardEvent {
    Opened(VarName),
    SaveAsked {
        side: CardSide,
        value: SecretValue,
        answer: Option<CardAnswer>,
    },
    UndoAsked(Vec<CardSide>),
    ClearAsked,
    RevealAsked(CardSide),
    CopyAsked(CardSide),
    OpenAsked(DocPath),
    Closed,
}
