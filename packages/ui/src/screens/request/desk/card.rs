use std::collections::BTreeMap;

use gpui_kit::{App, Context, Entity, SharedString, Window};
use pirap_application::save_guard::Answer;
use pirap_application::session::{
    CardSlot as Slot, DraftBeside, EditPlace, SessionError, ShownValue, Standing,
    VariableCard as Found, VariableSaved, VariableUndo, VariableUndone, WhyAsk,
};
use pirap_components::{
    CardAnswer, CardContent, CardHolder, CardInUse, CardOutcome, CardQuestion, CardSide, CardSlot,
    CardStanding, CardValue, CopiedSecret, NoCollection, VariableCard,
};
use pirap_domain::{Actor, BranchKey, DocKind, DocPath, SecretValue, VarName};

use crate::desk::{Desk, trouble};
use crate::screens::request::model::CardCommand;
use crate::shared::Menu;

struct Held {
    place: EditPlace,
    value: Option<ShownValue>,
}

pub(super) struct AskedAbout {
    path: DocPath,
    name: VarName,
    opening: u64,
    branch: BranchKey,
    is_left: bool,
    is_saving: bool,
    held: BTreeMap<DocPath, Held>,
    sides: [Option<DocPath>; 2],
    in_use: Option<DocPath>,
    undos: [Option<VariableUndo>; 2],
}

impl AskedAbout {
    fn remember(&mut self, found: &Found) {
        let path_of = |slot: &Slot| slot.place.path().clone();
        self.sides = [
            found.collection.as_ref().map(path_of),
            Some(path_of(&found.environment)),
        ];
        let holder = found.in_use.as_ref().and_then(|one| one.holder.as_ref());
        self.in_use = holder.map(|holder| holder.document.clone());
        for slot in found.collection.iter().chain([&found.environment]) {
            let held = self.held.get(slot.place.path());
            let is_unread = slot.problem.is_some();
            if held.is_none_or(|held| !is_unread && held.value != slot.value) {
                let held = Held {
                    place: slot.place.clone(),
                    value: slot.value.clone(),
                };
                self.held.insert(path_of(slot), held);
            }
        }
    }

    fn side(&self, side: CardSide) -> Option<DocPath> {
        self.sides[side as usize].clone()
    }

    fn place_of(&self, side: CardSide) -> Option<EditPlace> {
        let document = self.sides[side as usize].as_ref()?;
        self.held.get(document).map(|held| held.place.clone())
    }
}

#[derive(Clone)]
struct Ticket {
    opening: u64,
    branch: BranchKey,
    name: VarName,
}

impl Desk {
    pub(super) fn obey_card(
        &mut self,
        command: CardCommand,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match command {
            CardCommand::Open { path, name } => self.open_the_card(path, name, window, cx),
            CardCommand::Close => {
                if let Some(open) = &mut self.open {
                    open.request.card = None;
                }
            }
            CardCommand::Save {
                side,
                value,
                answer,
            } => self.save_from_the_card(side, value, answer, window, cx),
            CardCommand::Undo(sides) => self.undo_from_the_card(sides, window, cx),
            CardCommand::Reveal(side) => self.reveal_in_the_card(side, window, cx),
            CardCommand::Copy(side) => self.copy_from_the_card(side, window, cx),
            CardCommand::Clear => self.clear_from_the_card(window, cx),
            CardCommand::OpenPage(document) => self.open_from_the_card(document, window, cx),
        }
    }

    fn open_the_card(
        &mut self,
        path: DocPath,
        name: VarName,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(open) = &mut self.open else {
            return;
        };
        open.request.cards_opened += 1;
        open.request.card = Some(AskedAbout {
            path,
            name,
            opening: open.request.cards_opened,
            branch: open.branch.clone(),
            is_left: false,
            is_saving: false,
            held: BTreeMap::new(),
            sides: [None, None],
            in_use: None,
            undos: [None, None],
        });
        self.show_the_card(window, cx);
    }

    pub(super) fn show_the_card(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let screen = self.shell.read(cx).request.clone();
        let Some(content) = self.take_the_content(cx) else {
            screen.update(cx, |screen, cx| screen.dismiss_the_card(window, cx));
            return;
        };
        let page = screen.read(cx).model.page.as_ref();
        let page = page.map(|page| page.item.path.clone());
        screen.update(cx, |screen, cx| screen.show_the_card(content, window, cx));
        if self.has_just_left(page.as_ref()) {
            screen.update(cx, |screen, cx| screen.leave_the_card(window, cx));
        }
    }

    fn take_the_content(&mut self, cx: &App) -> Option<CardContent> {
        let open = self.open.as_mut()?;
        let asked = open.request.card.as_mut()?;
        let run = BTreeMap::new();
        let found = open.session.variable_card(&asked.path, &asked.name, &run);
        asked.remember(&found);
        Some(content_of(found, cx))
    }

    fn has_just_left(&mut self, page: Option<&DocPath>) -> bool {
        let Some(open) = &mut self.open else {
            return false;
        };
        let Some(asked) = &mut open.request.card else {
            return false;
        };
        let is_here = page == Some(&asked.path) && open.branch == asked.branch;
        let has_just_left = !is_here && !asked.is_left;
        asked.is_left = !is_here;
        has_just_left
    }

    fn asked_card(&mut self) -> Option<(Ticket, &mut AskedAbout)> {
        let open = self.open.as_mut()?;
        let asked = open.request.card.as_mut()?;
        let ticket = Ticket {
            opening: asked.opening,
            branch: open.branch.clone(),
            name: asked.name.clone(),
        };
        Some((ticket, asked))
    }

    fn still_asked(&mut self, ticket: &Ticket) -> Option<&mut AskedAbout> {
        let asked = self.open.as_mut()?.request.card.as_mut()?;
        Some(asked).filter(|asked| asked.opening == ticket.opening)
    }

    fn is_on_the_branch(&self, ticket: &Ticket) -> bool {
        let open = self.open.as_ref();
        open.is_some_and(|open| open.branch == ticket.branch)
    }

    fn card(&self, cx: &App) -> Entity<VariableCard> {
        let screen = self.shell.read(cx).request.read(cx);
        screen.card.card.clone()
    }

    fn tell_the_card(&mut self, outcome: CardOutcome, window: &mut Window, cx: &mut Context<Self>) {
        let Some(content) = self.take_the_content(cx) else {
            return;
        };
        let is_done = matches!(outcome, CardOutcome::Saved | CardOutcome::NothingToSave);
        let card = self.card(cx);
        card.update(cx, |card, cx| card.tell(outcome, content, window, cx));
        self.show_requests(window, cx);
        self.flush(window, cx);
        let is_away = self.asked_card().is_some_and(|(_, asked)| asked.is_left);
        if is_done && is_away {
            card.update(cx, |card, cx| card.leave(window, cx));
        }
    }

    fn save_from_the_card(
        &mut self,
        side: CardSide,
        value: SecretValue,
        answer: Option<CardAnswer>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((ticket, asked)) = self.asked_card() else {
            return;
        };
        let Some(place) = asked.place_of(side) else {
            return;
        };
        asked.is_saving = true;
        let name = ticket.name.clone();
        let document = place.path().clone();
        let answer = answer.map(answer_of);
        self.in_background(
            window,
            cx,
            move |session| session.save_variable(&place, &name, &value, answer, &Actor::User),
            move |desk, saved, window, cx| {
                if let Some(asked) = desk.still_asked(&ticket) {
                    asked.is_saving = false;
                }
                desk.card_saved(&ticket, side, &document, saved, window, cx);
                desk.go_on_after_the_card(window, cx);
            },
        );
    }

    pub(crate) fn waits_for_the_card(&self) -> bool {
        let open = self.open.as_ref();
        let asked = open.and_then(|open| open.request.card.as_ref());
        asked.is_some_and(|asked| asked.is_saving)
    }

    pub(crate) fn save_the_card_at_once(&self, cx: &App) {
        let Some(open) = &self.open else { return };
        let Some(asked) = &open.request.card else {
            return;
        };
        for (side, value) in self.card(cx).read(cx).texts_to_save(cx) {
            if let Some(place) = asked.place_of(side) {
                let session = &open.session;
                let _ = session.save_variable(&place, &asked.name, &value, None, &Actor::User);
            }
        }
    }

    fn card_saved(
        &mut self,
        ticket: &Ticket,
        side: CardSide,
        document: &DocPath,
        saved: Result<VariableSaved, SessionError>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let is_here = self.is_on_the_branch(ticket);
        let question = match &saved {
            Ok(VariableSaved::NeedsAnswer(why)) => Some(self.question_of(why)),
            _ => None,
        };
        let Some(asked) = self.still_asked(ticket) else {
            return;
        };
        let outcome = match saved {
            Ok(VariableSaved::Saved(undo)) => {
                asked.held.remove(document);
                asked.undos[side as usize] = Some(undo);
                if is_here {
                    CardOutcome::Saved
                } else {
                    CardOutcome::NothingToSave
                }
            }
            Ok(VariableSaved::NothingToSave) => CardOutcome::NothingToSave,
            Ok(VariableSaved::NeedsAnswer(_)) => match question {
                Some(question) => CardOutcome::NeedsAnswer(question),
                None => return,
            },
            Ok(VariableSaved::ChangedElsewhere) => {
                asked.held.remove(document);
                CardOutcome::ChangedElsewhere
            }
            Ok(VariableSaved::IsInADraft) => CardOutcome::IsInADraft,
            Err(error) => {
                if error == SessionError::BranchMoved {
                    asked.held.remove(document);
                }
                CardOutcome::Failed(words(&error, document, cx))
            }
        };
        self.tell_the_card(outcome, window, cx);
    }

    fn question_of(&self, why: &WhyAsk) -> CardQuestion {
        let title = |document: &DocPath| {
            let title = self.session().map(|session| session.title_of(document));
            SharedString::from(title.unwrap_or_default())
        };
        match why {
            WhyAsk::LooksSecret { copy_of } => CardQuestion::LooksSecret {
                copy_of: copy_of.as_ref().map(|holder| CopiedSecret {
                    variable: holder.variable.clone(),
                    title: title(&holder.document),
                }),
            },
            WhyAsk::SecretElsewhere(document) => CardQuestion::SecretElsewhere {
                title: title(document),
            },
        }
    }

    fn undo_from_the_card(
        &mut self,
        sides: Vec<CardSide>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((ticket, asked)) = self.asked_card() else {
            return;
        };
        let undos: Vec<(CardSide, VariableUndo)> = sides
            .into_iter()
            .filter_map(|side| Some((side, asked.undos[side as usize].take()?)))
            .collect();
        self.in_background(
            window,
            cx,
            move |session| {
                let mut failed = None;
                for (side, undo) in &undos {
                    let undone = session.undo_variable(undo, &Actor::User);
                    if !matches!(undone, Ok(VariableUndone::Undone)) {
                        failed.get_or_insert(*side);
                    }
                }
                let documents = undos.iter().map(|(_, undo)| undo.document().clone());
                (failed, documents.collect::<Vec<_>>())
            },
            move |desk, (failed, documents), window, cx| {
                let Some(asked) = desk.still_asked(&ticket) else {
                    return;
                };
                for document in &documents {
                    asked.held.remove(document);
                }
                let outcome = failed.map_or(CardOutcome::Undone, CardOutcome::CouldNotUndo);
                desk.tell_the_card(outcome, window, cx);
            },
        );
    }

    fn reveal_in_the_card(&mut self, side: CardSide, window: &mut Window, cx: &mut Context<Self>) {
        let Some((ticket, asked)) = self.asked_card() else {
            return;
        };
        let Some(document) = asked.side(side) else {
            return;
        };
        let (wanted, name) = (document.clone(), ticket.name.clone());
        self.in_background(
            window,
            cx,
            move |session| session.reveal_written_secret(&wanted, &name),
            move |desk, value, window, cx| {
                let is_here = desk.is_on_the_branch(&ticket);
                let asked = desk.still_asked(&ticket);
                if !is_here || asked.and_then(|asked| asked.side(side)) != Some(document.clone()) {
                    return;
                }
                match value {
                    Ok(value) => {
                        let card = desk.card(cx);
                        card.update(cx, |card, cx| card.reveal(side, &value, window, cx));
                    }
                    Err(error) => {
                        let outcome = CardOutcome::Failed(words(&error, &document, cx));
                        desk.tell_the_card(outcome, window, cx);
                    }
                }
            },
        );
    }

    fn copy_from_the_card(&mut self, side: CardSide, window: &mut Window, cx: &mut Context<Self>) {
        let Some((ticket, asked)) = self.asked_card() else {
            return;
        };
        let Some(document) = asked.side(side) else {
            return;
        };
        let name = ticket.name.clone();
        self.in_background(
            window,
            cx,
            move |session| session.copy_written_secret(&document, &name),
            move |desk, value, window, cx| {
                if !desk.is_on_the_branch(&ticket) || desk.still_asked(&ticket).is_none() {
                    return;
                }
                let is_done = value.is_ok_and(|value| desk.backend.clipboard.put(&value));
                let outcome = if is_done {
                    CardOutcome::Copied
                } else {
                    CardOutcome::CopyFailed
                };
                desk.tell_the_card(outcome, window, cx);
            },
        );
    }

    fn clear_from_the_card(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((ticket, asked)) = self.asked_card() else {
            return;
        };
        let Some(document) = asked.in_use.clone() else {
            return;
        };
        let (wanted, name) = (document.clone(), ticket.name.clone());
        self.in_background(
            window,
            cx,
            move |session| session.forget_script_value(&wanted, &name, &Actor::User),
            move |desk, cleared, window, cx| match cleared {
                Ok(()) => {
                    desk.show_requests(window, cx);
                    desk.flush(window, cx);
                }
                Err(error) => {
                    if desk.still_asked(&ticket).is_some() {
                        let outcome = CardOutcome::Failed(words(&error, &document, cx));
                        desk.tell_the_card(outcome, window, cx);
                    }
                }
            },
        );
    }

    fn open_from_the_card(
        &mut self,
        document: DocPath,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match document.kind() {
            DocKind::Environment | DocKind::Globals => {
                self.shell
                    .update(cx, |shell, cx| shell.show(Menu::Environment, cx));
                self.show_environment(document, window, cx);
            }
            DocKind::Collection | DocKind::Folder => self.reveal_request(document, window, cx),
            _ => {}
        }
    }
}

fn answer_of(answer: CardAnswer) -> Answer {
    match answer {
        CardAnswer::KeepSecret => Answer::KeepSecret,
        CardAnswer::SaveAsItIs => Answer::SaveAsItIs,
        CardAnswer::NotASecret => Answer::NotASecret,
    }
}

fn words(error: &SessionError, document: &DocPath, cx: &App) -> SharedString {
    trouble::words(error, Some(document)).text(cx)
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
    let problem = slot
        .problem
        .map(|problem| words(&SessionError::Store(problem), &document, cx));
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
