use std::cell::RefCell;
use std::collections::BTreeMap;
use std::ops::Range;
use std::rc::Rc;

use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, FocusHandle, ScrollStrategy, UniformListScrollHandle, Window, div,
};

#[derive(Clone, Default)]
pub struct Reach(Rc<RefCell<Drawn>>);

#[derive(Default)]
struct Drawn {
    rows: BTreeMap<usize, FocusHandle>,
    focused: Option<FocusHandle>,
}

impl Reach {
    pub fn rows(
        &self,
        range: Range<usize>,
        cx: &mut App,
        mut row: impl FnMut(usize, &mut App) -> Option<AnyElement>,
    ) -> Vec<AnyElement> {
        self.0
            .borrow_mut()
            .rows
            .retain(|index, _| range.contains(index));
        range
            .filter_map(|index| {
                let content = row(index, cx)?;
                let mut drawn = self.0.borrow_mut();
                let focus = drawn.rows.entry(index).or_insert_with(|| cx.focus_handle());
                let row = div().w_full().track_focus(focus).child(content);
                Some(row.into_any_element())
            })
            .collect()
    }

    pub fn follow(&self, total: usize, list: &UniformListScrollHandle, window: &Window, cx: &App) {
        let mut drawn = self.0.borrow_mut();
        let focused = window.focused(cx);
        if drawn.focused == focused {
            return;
        }
        drawn.focused = focused;
        if !window.last_input_was_keyboard() {
            return;
        }
        let mut rows = drawn.rows.iter();
        let row = rows.find(|(_, row)| row.contains_focused(window, cx));
        let (Some((&row, _)), Some((&first, _)), Some((&last, _))) = (
            row,
            drawn.rows.first_key_value(),
            drawn.rows.last_key_value(),
        ) else {
            return;
        };
        let next = if row + 1 >= last && row + 1 < total {
            row + 1
        } else if row <= first + 1 && row > 0 {
            row - 1
        } else {
            return;
        };
        list.scroll_to_item(next, ScrollStrategy::Nearest);
    }
}
