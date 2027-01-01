use std::cell::Cell;
use std::rc::Rc;

use gpui_kit::component::input::{Escape, IndentInline, OutdentInline};
use gpui_kit::prelude::*;
use gpui_kit::{App, Keystroke, Subscription, Window};

pub struct WayOut {
    is_open: Rc<Cell<bool>>,
    _keys: Subscription,
}

fn keeps_the_way_open(keys: &Keystroke) -> bool {
    let held = &keys.modifiers;
    match keys.key.as_str() {
        "escape" => !held.modified(),
        "tab" => !held.control && !held.alt && !held.platform,
        _ => keys.is_modifier_key(),
    }
}

fn leave(is_open: &Cell<bool>, forward: bool, window: &mut Window, cx: &mut App) {
    if !is_open.get() {
        return;
    }
    cx.stop_propagation();
    if forward {
        window.focus_next(cx);
    } else {
        window.focus_prev(cx);
    }
}

impl WayOut {
    pub fn new(cx: &mut App) -> Self {
        let is_open = Rc::new(Cell::new(false));
        let heard = is_open.clone();
        let keys = cx.intercept_keystrokes(move |event, _, _| {
            if !keeps_the_way_open(&event.keystroke) {
                heard.set(false);
            }
        });
        Self {
            is_open,
            _keys: keys,
        }
    }

    pub fn close(&self) {
        self.is_open.set(false);
    }

    pub fn offer<E: InteractiveElement>(&self, element: E, can_be_edited: bool) -> E {
        let (on, back, escaped) = (
            self.is_open.clone(),
            self.is_open.clone(),
            self.is_open.clone(),
        );
        element
            .capture_action(move |_: &IndentInline, window, cx| leave(&on, true, window, cx))
            .capture_action(move |_: &OutdentInline, window, cx| leave(&back, false, window, cx))
            .on_action(move |_: &Escape, _, cx| {
                let was_open = escaped.replace(true);
                if was_open || !can_be_edited {
                    cx.propagate();
                }
            })
    }
}
