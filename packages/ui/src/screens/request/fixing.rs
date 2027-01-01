use gpui_kit::{App, Context, Window};
use pirap_text::{Msg, digits};

use super::RequestScreen;
use super::model::{RequestNotice, Spot, ToFix};

#[derive(Default)]
pub(super) struct Fixing {
    number: u64,
    at: usize,
    is_marked: bool,
}

impl RequestScreen {
    pub(super) fn follow_the_fix(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(RequestNotice::ToFix(to_fix)) = self.model.notice.clone() else {
            if std::mem::take(&mut self.fixing.is_marked) {
                self.forget_the_mark(cx);
            }
            return;
        };
        if self.fixing.number == to_fix.number {
            return;
        }
        self.fixing.number = to_fix.number;
        self.fixing.at = to_fix.first;
        self.show_the_place(&to_fix, window, cx);
    }

    pub(super) fn next_place(
        &mut self,
        to_fix: &ToFix,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.fixing.at = (self.fixing.at + 1) % to_fix.places.len().max(1);
        self.show_the_place(to_fix, window, cx);
        cx.notify();
    }

    fn show_the_place(&mut self, to_fix: &ToFix, window: &mut Window, cx: &mut Context<Self>) {
        if std::mem::take(&mut self.fixing.is_marked) {
            self.forget_the_mark(cx);
        }
        if let Some(Some(spot)) = to_fix.places.get(self.fixing.at) {
            self.point_at(*spot, window, cx);
            self.fixing.is_marked = true;
        }
    }

    pub(super) fn not_saved_message(&self, to_fix: &ToFix, cx: &App) -> Msg {
        let number = |count: usize| digits(count as u64);
        let moved = if to_fix.moved > 0 {
            let moved = Msg::RequestNotSavedMoved {
                count: number(to_fix.moved),
                group: to_fix.group.to_string(),
            };
            moved.text(cx).to_string()
        } else {
            String::new()
        };
        let place = Msg::RequestNotSavedPlace {
            at: number(self.fixing.at + 1),
            of: number(to_fix.places.len()),
        };
        let hint = match to_fix.places.get(self.fixing.at) {
            Some(Some(Spot::Script { .. })) => Msg::RequestNotSavedScript,
            Some(Some(Spot::Docs { .. })) => Msg::RequestNotSavedDocs,
            _ => Msg::RequestNotSavedDescription,
        };
        Msg::RequestNotSaved {
            moved,
            place: place.text(cx).to_string(),
            hint: hint.text(cx).to_string(),
        }
    }
}
