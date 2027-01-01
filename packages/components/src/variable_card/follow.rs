use std::rc::Rc;
use std::time::Duration;

use gpui_kit::{App, Context, Entity, EntityId, FocusHandle, Subscription, WeakEntity, Window};

use super::{CardEvent, Note, Opened, Step, VariableCard};
use crate::{
    CodeText, HoldsVariables, KeyValues, KeyValuesEvent, VariableEvent, VariablePlace, VariableText,
};

const OPENS_AFTER: Duration = Duration::from_millis(250);
const CLOSES_AFTER: Duration = Duration::from_millis(200);
const SAVED_STAYS: Duration = Duration::from_secs(6);

type FindPlace = Rc<dyn Fn(&VariablePlace, &App) -> Option<VariablePlace>>;

#[derive(Clone)]
pub(super) struct Spot {
    pub(super) place: VariablePlace,
    text: EntityId,
    focus: FocusHandle,
    find: FindPlace,
}

impl Spot {
    fn of<T: HoldsVariables>(text: &Entity<T>, place: &VariablePlace, cx: &App) -> Self {
        let weak = text.downgrade();
        Self {
            place: place.clone(),
            text: text.entity_id(),
            focus: text.read(cx).focus_handle(cx),
            find: Rc::new(move |place, cx| weak.upgrade()?.read(cx).place_now(place, cx)),
        }
    }

    fn is_the_same(&self, other: &Self) -> bool {
        self.text == other.text
            && self.place.name == other.place.name
            && self.place.range == other.place.range
    }

    pub(super) fn follow_the_text(&mut self, cx: &App) {
        if let Some(place) = (self.find)(&self.place, cx) {
            self.place = place;
        }
    }
}

pub trait FollowedByACard: Sized + 'static {
    fn tell_the_card(
        text: &Entity<Self>,
        card: WeakEntity<VariableCard>,
        window: &mut Window,
        cx: &mut App,
    ) -> Subscription;
}

fn tell_about<T: HoldsVariables>(
    text: &Entity<T>,
    card: WeakEntity<VariableCard>,
    window: &mut Window,
    cx: &mut App,
) -> Subscription {
    window.subscribe(text, cx, move |text, event: &VariableEvent, window, cx| {
        let _ = card.update(cx, |card, cx| card.hear(&text, event, window, cx));
    })
}

impl FollowedByACard for VariableText {
    fn tell_the_card(
        text: &Entity<Self>,
        card: WeakEntity<VariableCard>,
        window: &mut Window,
        cx: &mut App,
    ) -> Subscription {
        tell_about(text, card, window, cx)
    }
}

impl FollowedByACard for CodeText {
    fn tell_the_card(
        text: &Entity<Self>,
        card: WeakEntity<VariableCard>,
        window: &mut Window,
        cx: &mut App,
    ) -> Subscription {
        tell_about(text, card, window, cx)
    }
}

impl FollowedByACard for KeyValues {
    fn tell_the_card(
        table: &Entity<Self>,
        card: WeakEntity<VariableCard>,
        window: &mut Window,
        cx: &mut App,
    ) -> Subscription {
        window.subscribe(table, cx, move |_, event: &KeyValuesEvent, window, cx| {
            let _ = card.update(cx, |card, cx| match event {
                KeyValuesEvent::Variable { text, event } => card.hear(text, event, window, cx),
                KeyValuesEvent::Changed => card.heard_a_change(window, cx),
                KeyValuesEvent::EnterPressed { .. } | KeyValuesEvent::AttachmentAsked(_) => {}
            });
        })
    }
}

impl VariableCard {
    pub fn follow<T: FollowedByACard>(
        card: &Entity<Self>,
        text: &Entity<T>,
        window: &mut Window,
        cx: &mut App,
    ) -> Subscription {
        T::tell_the_card(text, card.downgrade(), window, cx)
    }

    fn hear<T: HoldsVariables>(
        &mut self,
        text: &Entity<T>,
        event: &VariableEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            VariableEvent::Pointed(Some(place)) => {
                self.point_at(Spot::of(text, place, cx), window, cx);
            }
            VariableEvent::Pointed(None) => {
                let is_this_text = |spot: &Spot| spot.text == text.entity_id();
                if self.pointed.as_ref().is_some_and(is_this_text) {
                    self.pointed = None;
                    self.close_soon(CLOSES_AFTER, window, cx);
                }
            }
            VariableEvent::Entered(place) => {
                self.enter(Spot::of(text, place, cx), window, cx);
            }
            VariableEvent::Reached(place) => {
                let teller = text.entity_id();
                match place {
                    Some(place) => self.reached = Some((teller, place.name.to_string().into())),
                    None => {
                        self.reached.take_if(|(reached, _)| *reached == teller);
                    }
                }
                cx.notify();
            }
            VariableEvent::Changed => self.heard_a_change(window, cx),
            VariableEvent::Focused
            | VariableEvent::Blurred
            | VariableEvent::EnterPressed { .. } => {}
        }
    }

    fn heard_a_change(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.pointed = None;
        self.timer = None;
        self.close_if_free(window, cx);
    }

    fn close_if_free(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let is_free = self.is_free(window, cx);
        if is_free {
            self.go_back(window, cx);
        }
        is_free
    }

    fn drop_stranded(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let is_stranded = self.opened.as_ref().is_some_and(|opened| {
            matches!(opened.step, Step::Typing(_))
                && opened.stranded_side(cx).is_some()
                && !self.frame.contains_focused(window, cx)
        });
        if is_stranded {
            self.go_back(window, cx);
        }
        is_stranded
    }

    fn point_at(&mut self, spot: Spot, window: &mut Window, cx: &mut Context<Self>) {
        let opened = self.opened.as_ref();
        let is_open_here = opened.is_some_and(|opened| opened.spot.is_the_same(&spot));
        let is_waiting = (self.pointed.as_ref()).is_some_and(|pointed| pointed.is_the_same(&spot));
        self.pointed = Some(spot);
        if is_open_here {
            self.timer = None;
        } else if !is_waiting {
            self.after(OPENS_AFTER, window, cx, |card, window, cx| {
                if let Some(spot) = card.pointed.clone()
                    && card.is_free(window, cx)
                {
                    card.open(spot, false, window, cx);
                }
            });
        }
    }

    fn enter(&mut self, spot: Spot, window: &mut Window, cx: &mut Context<Self>) {
        self.timer = None;
        let is_open_here =
            (self.opened.as_ref()).is_some_and(|opened| opened.spot.is_the_same(&spot));
        if is_open_here {
            if let Some(opened) = &mut self.opened {
                opened.focused_before = window.focused(cx);
            }
            self.focus_a_field(window, cx);
        } else if self.is_free(window, cx) {
            self.open(spot, true, window, cx);
        } else {
            self.leave(window, cx);
        }
    }

    fn open(
        &mut self,
        spot: Spot,
        takes_the_focus: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.close(cx);
        cx.emit(CardEvent::Opened(spot.place.name.clone()));
        let focused_before = window.focused(cx).or_else(|| Some(spot.focus.clone()));
        let card = cx.weak_entity();
        let escape = cx.intercept_keystrokes(move |event, window, cx| {
            let is_escape =
                event.keystroke.key == "escape" && !event.keystroke.modifiers.modified();
            let is_closed = is_escape
                && card
                    .update(cx, |card, cx| {
                        card.is_open()
                            && (card.close_if_free(window, cx) || card.drop_stranded(window, cx))
                    })
                    .unwrap_or_default();
            if is_closed {
                cx.stop_propagation();
            }
        });
        self.opened = Some(Opened {
            spot,
            content: None,
            fields: [None, None],
            step: Step::Typing(Note::None),
            waiting: Default::default(),
            saved: Vec::new(),
            takes_the_focus,
            is_leaving: false,
            focused_before,
            _escape: escape,
        });
        cx.notify();
    }

    fn is_free(&self, window: &Window, cx: &App) -> bool {
        let Some(opened) = &self.opened else {
            return true;
        };
        let has_a_problem = matches!(
            opened.step,
            Step::Saving(_)
                | Step::Asking { .. }
                | Step::Typing(Note::Failed(_) | Note::ChangedElsewhere(_) | Note::CouldNotUndo(_))
        );
        let is_used = !opened.is_leaving && self.frame.contains_focused(window, cx);
        !has_a_problem && !opened.is_changed(cx) && !is_used
    }

    pub(super) fn mouse_is_on_the_card(
        &mut self,
        is_on: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.is_mouse_on_the_card = is_on;
        if is_on {
            self.timer = None;
            if let Some(opened) = &mut self.opened {
                opened.is_leaving &= matches!(opened.step, Step::Saving(_));
            }
        } else {
            self.close_soon(CLOSES_AFTER, window, cx);
        }
    }

    pub(super) fn leave_soon(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.close_soon(SAVED_STAYS, window, cx);
    }

    fn close_soon(&mut self, wait: Duration, window: &mut Window, cx: &mut Context<Self>) {
        self.after(wait, window, cx, |card, window, cx| {
            let opened = card.opened.as_ref().map(|opened| &opened.spot);
            let is_pointed = (card.pointed.as_ref())
                .is_some_and(|pointed| opened.is_some_and(|spot| spot.is_the_same(pointed)));
            if !card.is_mouse_on_the_card && !is_pointed {
                card.close_if_free(window, cx);
            }
        });
    }

    fn after(
        &mut self,
        wait: Duration,
        window: &mut Window,
        cx: &mut Context<Self>,
        then: impl FnOnce(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) {
        self.timer = Some(cx.spawn_in(window, async move |card, cx| {
            cx.background_executor().timer(wait).await;
            let _ = card.update_in(cx, then);
        }));
    }
}
