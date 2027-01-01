use gpui_kit::component::input::{InputEvent, InputState, TextareaState};
use gpui_kit::prelude::*;
use gpui_kit::{App, Context, Entity, Focusable as _, SharedString, Subscription, Window};
use pirap_domain::SecretValue;
use pirap_text::{Msg, without_word_ends};

use super::VariableCard;
use super::data::{CardHolder, CardSlot, CardValue};
use crate::EnterKey;

const DOTS: SharedString = SharedString::new_static("••••••••••••");

#[derive(Clone)]
pub(super) enum Typed {
    Line(Entity<InputState>),
    Lines(Entity<TextareaState>),
    Covered {
        lines: Entity<TextareaState>,
        cover: Entity<InputState>,
    },
}

impl Typed {
    fn text(&self, cx: &App) -> SharedString {
        match self {
            Self::Line(line) => line.read(cx).value(),
            Self::Lines(lines) | Self::Covered { lines, .. } => lines.read(cx).value(),
        }
    }

    pub(super) fn focus(&self, window: &mut Window, cx: &mut App) {
        match self {
            Self::Line(line) | Self::Covered { cover: line, .. } => {
                line.update(cx, |line, cx| line.focus(window, cx));
            }
            Self::Lines(lines) => lines.update(cx, |lines, cx| lines.focus(window, cx)),
        }
    }

    pub(super) fn is_focused(&self, window: &Window, cx: &App) -> bool {
        match self {
            Self::Line(line) | Self::Covered { cover: line, .. } => {
                line.focus_handle(cx).is_focused(window)
            }
            Self::Lines(lines) => lines.focus_handle(cx).is_focused(window),
        }
    }
}

fn needs_an_area(text: &str) -> bool {
    text.contains(['\r', '\n', '\t'])
}

fn without_one_line_end(text: &str) -> &str {
    ["\r\n", "\n", "\r"]
        .iter()
        .find_map(|end| text.strip_suffix(end))
        .unwrap_or(text)
}

fn written(slot: &CardSlot) -> SharedString {
    match &slot.value {
        Some(CardValue::Plain(text)) => text.clone(),
        Some(CardValue::Secret { .. }) | None => SharedString::default(),
    }
}

fn hint(slot: &CardSlot, cx: &App) -> SharedString {
    let hint = match slot.value {
        Some(CardValue::Secret {
            is_on_this_computer: true,
        }) => return DOTS,
        Some(CardValue::Secret { .. }) => Msg::CardNotHere,
        Some(CardValue::Plain(_)) => return SharedString::default(),
        None => Msg::CardEmpty,
    };
    without_word_ends(&hint.text(cx))
}

fn line(
    text: SharedString,
    hint: SharedString,
    is_masked: bool,
    window: &mut Window,
    cx: &mut Context<VariableCard>,
) -> (Typed, Subscription) {
    let line = cx.new(|cx| {
        let mut line = InputState::new(window, cx)
            .masked(is_masked)
            .placeholder(hint)
            .default_value(text);
        let end = line.text().len();
        line.set_selected_range(end..end, cx);
        line
    });
    let typing = cx.subscribe_in(&line, window, |card, _, event, window, cx| match event {
        InputEvent::Change => card.heard_typing(cx),
        InputEvent::PressEnter { .. } => card.save_or_close(window, cx),
        InputEvent::Focus | InputEvent::Blur => {}
    });
    (Typed::Line(line), typing)
}

fn area(
    text: SharedString,
    window: &mut Window,
    cx: &mut Context<VariableCard>,
) -> (Typed, Subscription) {
    let lines = cx.new(|cx| EnterKey::Finishes.text(text, window, cx));
    let typing = cx.subscribe_in(&lines, window, |card, lines, event, window, cx| {
        if EnterKey::Finishes.finishes(event, lines.read(cx)) {
            card.save_or_close(window, cx);
        } else if matches!(event, InputEvent::Change) {
            card.heard_typing(cx);
        }
    });
    (Typed::Lines(lines), typing)
}

fn cover(
    lines: Entity<TextareaState>,
    window: &mut Window,
    cx: &mut Context<VariableCard>,
) -> Typed {
    let cover = cx.new(|cx| InputState::new(window, cx).placeholder(DOTS));
    Typed::Covered { lines, cover }
}

pub(super) struct SlotField {
    pub(super) typed: Typed,
    pub(super) holder: CardHolder,
    before: SharedString,
    hint: SharedString,
    is_secret: bool,
    is_stored_secret: bool,
    is_revealed: bool,
    is_masked: bool,
    awaits_its_secret: bool,
    pub(super) has_changed_elsewhere: bool,
    _typing: Subscription,
}

impl SlotField {
    pub(super) fn new(
        slot: &CardSlot,
        is_secret: bool,
        window: &mut Window,
        cx: &mut Context<VariableCard>,
    ) -> Self {
        let (text, hint) = (written(slot), hint(slot, cx));
        let (typed, typing) = if needs_an_area(&text) {
            area(text.clone(), window, cx)
        } else {
            line(text.clone(), hint.clone(), is_secret, window, cx)
        };
        let typed = match typed {
            Typed::Lines(lines) if is_secret => cover(lines, window, cx),
            shown => shown,
        };
        Self {
            holder: slot.holder.clone(),
            before: typed.text(cx),
            typed,
            hint,
            is_secret,
            is_stored_secret: is_secret && slot.value.is_some() && !slot.is_not_on_this_computer(),
            is_revealed: false,
            is_masked: is_secret,
            awaits_its_secret: false,
            has_changed_elsewhere: false,
            _typing: typing,
        }
    }

    pub(super) fn text(&self, cx: &App) -> SharedString {
        self.typed.text(cx)
    }

    pub(super) fn is_changed(&self, cx: &App) -> bool {
        self.text(cx) != self.before
    }

    pub(super) fn value(&self, cx: &App) -> SecretValue {
        SecretValue::new(self.text(cx).as_ref())
    }

    pub(super) fn is_masked(&self) -> bool {
        self.is_masked
    }

    pub(super) fn is_hidden(&self, cx: &App) -> bool {
        self.is_stored_secret && !self.is_revealed && !self.is_changed(cx)
    }

    pub(super) fn has_an_eye(&self, cx: &App) -> bool {
        let is_changed = self.is_changed(cx);
        match self.typed {
            Typed::Line(_) => self.is_secret && (self.is_stored_secret || is_changed),
            Typed::Lines(_) | Typed::Covered { .. } => self.is_secret,
        }
    }

    pub(super) fn can_be_copied(&self, cx: &App) -> bool {
        match self.is_secret {
            true => self.is_stored_secret && !self.is_changed(cx),
            false => !self.text(cx).is_empty(),
        }
    }

    pub(super) fn plain_text(&self, cx: &App) -> Option<SharedString> {
        (!self.is_secret).then(|| self.text(cx))
    }

    pub(super) fn settle(&mut self, cx: &App) {
        self.before = self.text(cx);
        self.has_changed_elsewhere = false;
    }

    pub(super) fn refresh(
        &mut self,
        slot: &CardSlot,
        is_secret: bool,
        window: &mut Window,
        cx: &mut Context<VariableCard>,
    ) {
        let now = written(slot);
        if self.is_changed(cx) {
            if is_secret && !self.is_secret {
                self.is_secret = true;
                self.mask(true, window, cx);
            }
            if self.holder.document != slot.holder.document {
                return;
            }
            if !is_secret && !self.is_secret && now != self.before {
                self.has_changed_elsewhere = now != self.text(cx);
                self.before = now;
            }
            return;
        }
        let is_the_same = !self.is_revealed
            && self.holder == slot.holder
            && self.is_secret == is_secret
            && self.before == now
            && self.hint == hint(slot, cx);
        if !is_the_same {
            let was_focused = self.typed.is_focused(window, cx);
            *self = Self::new(slot, is_secret, window, cx);
            if was_focused {
                self.typed.focus(window, cx);
            }
        }
    }

    pub(super) fn wait_for_its_secret(&mut self) {
        self.awaits_its_secret = true;
    }

    pub(super) fn reveal(
        &mut self,
        value: &SecretValue,
        window: &mut Window,
        cx: &mut Context<VariableCard>,
    ) {
        if !std::mem::take(&mut self.awaits_its_secret) || !self.is_hidden(cx) {
            return;
        }
        let was_focused = self.typed.is_focused(window, cx);
        let text = SharedString::from(value.expose().to_owned());
        (self.typed, self._typing) = if needs_an_area(&text) {
            area(text, window, cx)
        } else {
            line(text, self.hint.clone(), false, window, cx)
        };
        self.before = self.text(cx);
        self.is_revealed = true;
        self.is_masked = false;
        if was_focused {
            self.typed.focus(window, cx);
        }
    }

    pub(super) fn mask(
        &mut self,
        is_masked: bool,
        window: &mut Window,
        cx: &mut Context<VariableCard>,
    ) {
        self.is_masked = is_masked;
        match (&self.typed, is_masked) {
            (Typed::Line(line), _) => {
                line.update(cx, |line, cx| line.set_masked(is_masked, window, cx));
            }
            (Typed::Lines(lines), true) => self.typed = cover(lines.clone(), window, cx),
            (Typed::Covered { lines, .. }, false) => self.typed = Typed::Lines(lines.clone()),
            (Typed::Lines(_), false) | (Typed::Covered { .. }, true) => {}
        }
    }

    pub(super) fn mask_a_secret(&mut self, window: &mut Window, cx: &mut Context<VariableCard>) {
        self.awaits_its_secret = false;
        if self.is_secret && !self.is_masked {
            self.mask(true, window, cx);
        }
    }

    pub(super) fn paste(
        &mut self,
        clip: &str,
        window: &mut Window,
        cx: &mut Context<VariableCard>,
    ) -> bool {
        let Typed::Line(line) = &self.typed else {
            return false;
        };
        let kept = without_one_line_end(clip);
        if !needs_an_area(kept) {
            let has_a_line_end = kept != clip;
            if has_a_line_end {
                let kept = kept.to_owned();
                line.update(cx, |line, cx| line.replace(kept, window, cx));
            }
            return has_a_line_end;
        }
        let (text, selected) = {
            let line = line.read(cx);
            (line.value(), line.selected_range())
        };
        let (typed, typing) = area(text, window, cx);
        if let Typed::Lines(lines) = &typed {
            lines.update(cx, |lines, cx| {
                lines.set_selected_range(selected, cx);
                lines.replace(clip.to_owned(), window, cx);
            });
        }
        (self.typed, self._typing) = (typed, typing);
        if self.is_masked {
            self.mask(true, window, cx);
        }
        self.typed.focus(window, cx);
        true
    }
}
