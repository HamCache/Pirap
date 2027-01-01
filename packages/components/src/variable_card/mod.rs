mod data;
mod field;
mod follow;
mod place;
mod view;

use std::collections::VecDeque;

use gpui_kit::{
    App, Context, EntityId, EventEmitter, FocusHandle, SharedString, Subscription, Task, Window,
};
use pirap_domain::{SecretValue, VarName};

pub use data::{
    CardAnswer, CardContent, CardEvent, CardHolder, CardInUse, CardOutcome, CardQuestion, CardSide,
    CardSlot, CardStanding, CardValue, CopiedSecret, NoCollection,
};
pub use follow::FollowedByACard;

use data::SIDES;
use field::SlotField;
use follow::Spot;

#[derive(Debug, Clone, PartialEq, Eq)]
enum Note {
    None,
    Failed(SharedString),
    ChangedElsewhere(Vec<CardSide>),
    Saved(Vec<CardSide>),
    Undone,
    CouldNotUndo(CardSide),
    Copied,
    CopyFailed,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Step {
    Typing(Note),
    Saving(CardSide),
    Asking {
        side: CardSide,
        question: CardQuestion,
        is_not_a_secret: bool,
    },
}

struct Opened {
    spot: Spot,
    content: Option<CardContent>,
    fields: [Option<SlotField>; 2],
    step: Step,
    waiting: VecDeque<CardSide>,
    saved: Vec<CardSide>,
    takes_the_focus: bool,
    is_leaving: bool,
    focused_before: Option<FocusHandle>,
    _escape: Subscription,
}

impl Opened {
    fn field(&self, side: CardSide) -> Option<&SlotField> {
        self.fields[side as usize].as_ref()
    }

    fn field_mut(&mut self, side: CardSide) -> Option<&mut SlotField> {
        self.fields[side as usize].as_mut()
    }

    fn changed_sides(&self, cx: &App) -> impl Iterator<Item = CardSide> {
        let is_changed =
            |side: &CardSide| self.field(*side).is_some_and(|field| field.is_changed(cx));
        SIDES.into_iter().filter(is_changed)
    }

    fn is_changed(&self, cx: &App) -> bool {
        self.changed_sides(cx).next().is_some()
    }

    fn is_stranded(&self, side: CardSide, cx: &App) -> bool {
        let slot = self.content.as_ref().and_then(|content| content.slot(side));
        let field = self.field(side).filter(|field| field.is_changed(cx));
        slot.zip(field)
            .is_some_and(|(slot, field)| slot.holder.document != field.holder.document)
    }

    fn stranded_side(&self, cx: &App) -> Option<CardSide> {
        SIDES.into_iter().find(|side| self.is_stranded(*side, cx))
    }

    fn saveable_sides(&self, cx: &App) -> impl Iterator<Item = CardSide> {
        self.changed_sides(cx)
            .filter(|side| !self.is_stranded(*side, cx))
    }

    fn sides_changed_elsewhere(&self, cx: &App) -> Vec<CardSide> {
        let has_changed = |side: &CardSide| {
            let field = self.field(*side);
            field.is_some_and(|field| field.has_changed_elsewhere)
        };
        self.saveable_sides(cx).filter(has_changed).collect()
    }

    fn has_told_about(&self, sides: &[CardSide]) -> bool {
        match &self.step {
            Step::Typing(Note::ChangedElsewhere(told)) => {
                sides.iter().all(|side| told.contains(side))
            }
            Step::Typing(_) | Step::Saving(_) | Step::Asking { .. } => sides.is_empty(),
        }
    }

    fn tell_what_changed(&mut self, sides: Vec<CardSide>) {
        self.step = Step::Typing(Note::ChangedElsewhere(sides));
        self.waiting.clear();
        self.is_leaving = false;
    }

    fn can_be_typed_in(&self, side: CardSide, cx: &App) -> bool {
        if self.is_stranded(side, cx) {
            return false;
        }
        let slot = self.content.as_ref().and_then(|content| content.slot(side));
        let is_changed = self.field(side).is_some_and(|field| field.is_changed(cx));
        slot.is_some_and(|slot| is_changed || !slot.is_in_a_draft && slot.problem.is_none())
    }

    fn first_side(&self, cx: &App) -> Option<CardSide> {
        let content = self.content.as_ref()?;
        let can_type = |side: &CardSide| self.can_be_typed_in(*side, cx);
        let is_in_use = |side: &CardSide| {
            let slot = content.slot(*side);
            slot.is_some_and(|slot| slot.standing == CardStanding::InUse)
        };
        let mut sides = SIDES.into_iter().filter(can_type);
        sides.clone().find(is_in_use).or_else(|| sides.next())
    }
}

pub struct VariableCard {
    opened: Option<Opened>,
    pointed: Option<Spot>,
    reached: Option<(EntityId, SharedString)>,
    is_mouse_on_the_card: bool,
    timer: Option<Task<()>>,
    frame: FocusHandle,
}

impl EventEmitter<CardEvent> for VariableCard {}

impl VariableCard {
    pub fn new(cx: &mut Context<Self>) -> Self {
        Self {
            opened: None,
            pointed: None,
            reached: None,
            is_mouse_on_the_card: false,
            timer: None,
            frame: cx.focus_handle(),
        }
    }

    pub fn is_open(&self) -> bool {
        self.opened.is_some()
    }

    pub fn is_saving(&self) -> bool {
        let step = self.opened.as_ref().map(|opened| &opened.step);
        matches!(step, Some(Step::Saving(_)))
    }

    pub fn name_of_unsaved_text(&self, cx: &App) -> Option<&VarName> {
        let opened = self.opened.as_ref()?;
        opened.is_changed(cx).then_some(&opened.spot.place.name)
    }

    pub fn texts_to_save(&self, cx: &App) -> Vec<(CardSide, SecretValue)> {
        let can_be_saved = |opened: &&Opened| match &opened.step {
            Step::Typing(Note::Failed(_) | Note::ChangedElsewhere(_)) | Step::Asking { .. } => {
                false
            }
            Step::Typing(_) | Step::Saving(_) => true,
        };
        let Some(opened) = self.opened.as_ref().filter(can_be_saved) else {
            return Vec::new();
        };
        let sides = opened.saveable_sides(cx);
        sides
            .filter_map(|side| Some((side, opened.field(side)?.value(cx))))
            .collect()
    }

    pub fn show(&mut self, content: CardContent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(opened) = &mut self.opened else {
            return;
        };
        if opened.spot.place.name != content.name {
            return;
        }
        for side in SIDES {
            let kept = opened.fields[side as usize].take();
            let Some(slot) = content.slot(side) else {
                continue;
            };
            let is_secret = content.holds_a_secret(slot);
            let field = match kept {
                Some(mut field) => {
                    field.refresh(slot, is_secret, window, cx);
                    field
                }
                None => SlotField::new(slot, is_secret, window, cx),
            };
            opened.fields[side as usize] = Some(field);
        }
        opened.content = Some(content);
        if let Step::Asking { side, .. } = opened.step
            && opened.is_stranded(side, cx)
        {
            opened.step = Step::Typing(Note::None);
            opened.waiting.clear();
            opened.is_leaving = false;
        }
        let changed = opened.sides_changed_elsewhere(cx);
        if !changed.is_empty() && !matches!(opened.step, Step::Saving(_)) {
            opened.tell_what_changed(changed);
        }
        if opened.takes_the_focus {
            opened.takes_the_focus = false;
            self.focus_a_field(window, cx);
        }
        cx.notify();
    }

    pub fn tell(
        &mut self,
        outcome: CardOutcome,
        content: CardContent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(opened) = &mut self.opened else {
            return;
        };
        let saving = match opened.step {
            Step::Saving(side) => Some(side),
            Step::Typing(_) | Step::Asking { .. } => None,
        };
        let note = match (outcome, saving) {
            (CardOutcome::Copied | CardOutcome::CopyFailed, Some(_)) => return,
            (CardOutcome::Saved, Some(side)) => {
                if let Some(field) = opened.field_mut(side) {
                    field.settle(cx);
                }
                opened.saved.push(side);
                Note::Saved(opened.saved.clone())
            }
            (CardOutcome::NothingToSave, Some(side)) => {
                if let Some(field) = opened.field_mut(side) {
                    field.settle(cx);
                }
                match opened.saved.is_empty() {
                    true => Note::None,
                    false => Note::Saved(opened.saved.clone()),
                }
            }
            (CardOutcome::NeedsAnswer(question), Some(side)) => {
                opened.step = Step::Asking {
                    side,
                    question,
                    is_not_a_secret: false,
                };
                self.show(content, window, cx);
                return;
            }
            (CardOutcome::ChangedElsewhere, Some(side)) => {
                if let Some(field) = opened.field_mut(side) {
                    field.has_changed_elsewhere = true;
                }
                Note::ChangedElsewhere(vec![side])
            }
            (CardOutcome::Failed(reason), _) => Note::Failed(reason),
            (CardOutcome::Undone, _) => Note::Undone,
            (CardOutcome::CouldNotUndo(side), _) => Note::CouldNotUndo(side),
            (CardOutcome::Copied, _) => Note::Copied,
            (CardOutcome::CopyFailed, _) => Note::CopyFailed,
            (
                CardOutcome::Saved
                | CardOutcome::NothingToSave
                | CardOutcome::NeedsAnswer(_)
                | CardOutcome::ChangedElsewhere
                | CardOutcome::IsInADraft,
                _,
            ) => Note::None,
        };
        let goes_on = matches!(note, Note::Saved(_) | Note::None) && saving.is_some();
        if !goes_on {
            opened.waiting.clear();
        }
        let has_a_say = matches!(note, Note::Failed(_));
        opened.step = Step::Typing(note.clone());
        self.show(content, window, cx);
        if let Some(opened) = &mut self.opened
            && has_a_say
        {
            opened.step = Step::Typing(note);
        }
        self.save_next(cx);
        self.leave_after_saving(window, cx);
    }

    fn leave_after_saving(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(opened) = &self.opened else { return };
        let has_nothing_to_say = opened.step == Step::Typing(Note::None);
        if opened.is_leaving && has_nothing_to_say && !opened.is_changed(cx) {
            self.go_back(window, cx);
        } else {
            self.leave_soon(window, cx);
        }
    }

    pub fn reveal(
        &mut self,
        side: CardSide,
        value: &SecretValue,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let field = self
            .opened
            .as_mut()
            .and_then(|opened| opened.field_mut(side));
        if let Some(field) = field {
            field.reveal(value, window, cx);
            cx.notify();
        }
    }

    pub fn leave(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(opened) = &mut self.opened else {
            return;
        };
        for field in opened.fields.iter_mut().flatten() {
            field.mask_a_secret(window, cx);
        }
        match &opened.step {
            Step::Saving(_) | Step::Asking { .. } => {}
            Step::Typing(Note::ChangedElsewhere(_)) if opened.is_changed(cx) => {}
            Step::Typing(_) if opened.stranded_side(cx).is_some() => {}
            Step::Typing(_) if opened.is_changed(cx) => {
                self.save(cx);
                if let Some(opened) = &mut self.opened {
                    opened.is_leaving = matches!(opened.step, Step::Saving(_));
                }
            }
            Step::Typing(_) => self.go_back(window, cx),
        }
    }

    fn focus_a_field(&self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(opened) = &self.opened else { return };
        let side = opened.first_side(cx);
        match side.and_then(|side| opened.field(side)) {
            Some(field) => field.typed.clone().focus(window, cx),
            None => self.frame.focus(window, cx),
        }
    }

    fn is_typing(&self) -> bool {
        let step = self.opened.as_ref().map(|opened| &opened.step);
        matches!(step, Some(Step::Typing(_)))
    }

    fn heard_typing(&mut self, cx: &mut Context<Self>) {
        if let Some(opened) = &mut self.opened
            && !matches!(opened.step, Step::Saving(_))
        {
            if !matches!(opened.step, Step::Typing(Note::ChangedElsewhere(_))) {
                opened.step = Step::Typing(Note::None);
            }
            opened.waiting.clear();
            opened.is_leaving = false;
        }
        cx.notify();
    }

    fn save_or_close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let is_changed = self.opened.as_ref().is_some_and(|one| one.is_changed(cx));
        match (self.is_typing(), is_changed) {
            (true, true) => self.save(cx),
            (true, false) => self.go_back(window, cx),
            (false, _) => {}
        }
    }

    fn save(&mut self, cx: &mut Context<Self>) {
        let Some(opened) = &mut self.opened else {
            return;
        };
        let changed = opened.sides_changed_elsewhere(cx);
        if !opened.has_told_about(&changed) {
            opened.tell_what_changed(changed);
            cx.notify();
            return;
        }
        for side in changed {
            if let Some(field) = opened.field_mut(side) {
                field.has_changed_elsewhere = false;
            }
        }
        opened.waiting = opened.saveable_sides(cx).collect();
        opened.saved.clear();
        opened.is_leaving = false;
        self.save_next(cx);
    }

    fn save_next(&mut self, cx: &mut Context<Self>) {
        if !self.is_typing() {
            return;
        }
        let Some(opened) = &mut self.opened else {
            return;
        };
        while let Some(side) = opened.waiting.pop_front() {
            if !opened.is_stranded(side, cx) {
                self.ask_to_save(side, None, cx);
                return;
            }
        }
    }

    fn ask_to_save(&mut self, side: CardSide, answer: Option<CardAnswer>, cx: &mut Context<Self>) {
        let Some(opened) = &mut self.opened else {
            return;
        };
        let Some(value) = opened.field(side).map(|field| field.value(cx)) else {
            return;
        };
        opened.step = Step::Saving(side);
        cx.emit(CardEvent::SaveAsked {
            side,
            value,
            answer,
        });
        cx.notify();
    }

    fn answer(&mut self, answer: CardAnswer, window: &mut Window, cx: &mut Context<Self>) {
        let Some(opened) = &mut self.opened else {
            return;
        };
        let Step::Asking { side, .. } = opened.step else {
            return;
        };
        opened.is_leaving = false;
        if self.frame.contains_focused(window, cx)
            && let Some(field) = opened.field(side)
        {
            field.typed.clone().focus(window, cx);
        }
        self.ask_to_save(side, Some(answer), cx);
    }

    fn cancel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(opened) = &mut self.opened else {
            return;
        };
        match opened.step {
            Step::Saving(_) => {}
            Step::Asking { side, .. } => {
                opened.step = Step::Typing(Note::None);
                opened.waiting.clear();
                opened.is_leaving = false;
                if let Some(field) = opened.field(side) {
                    field.typed.clone().focus(window, cx);
                }
                cx.notify();
            }
            Step::Typing(_) => self.go_back(window, cx),
        }
    }

    fn undo(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(opened) = &mut self.opened else {
            return;
        };
        let saved: Vec<CardSide> = opened.saved.drain(..).rev().collect();
        if saved.is_empty() {
            return;
        }
        opened.step = Step::Typing(Note::None);
        self.focus_a_field(window, cx);
        cx.emit(CardEvent::UndoAsked(saved));
        cx.notify();
    }

    fn turn_the_eye(&mut self, side: CardSide, window: &mut Window, cx: &mut Context<Self>) {
        let Some(opened) = &mut self.opened else {
            return;
        };
        let content = opened.content.clone();
        let Some(slot) = content.as_ref().and_then(|content| content.slot(side)) else {
            return;
        };
        let Some(field) = opened.field_mut(side) else {
            return;
        };
        if field.is_hidden(cx) {
            field.wait_for_its_secret();
            cx.emit(CardEvent::RevealAsked(side));
        } else if field.is_masked() {
            field.mask(false, window, cx);
        } else if field.is_changed(cx) {
            field.mask(true, window, cx);
        } else {
            field.refresh(slot, true, window, cx);
        }
        cx.notify();
    }

    fn go_back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let is_inside = self.frame.contains_focused(window, cx);
        let opened = self.opened.as_ref();
        let before = opened.and_then(|opened| opened.focused_before.clone());
        self.close(cx);
        if is_inside {
            match before {
                Some(before) => before.focus(window, cx),
                None => window.blur(cx),
            }
        }
    }

    fn close(&mut self, cx: &mut Context<Self>) {
        self.timer = None;
        self.is_mouse_on_the_card = false;
        if self.opened.take().is_some() {
            cx.emit(CardEvent::Closed);
        }
        cx.notify();
    }
}
