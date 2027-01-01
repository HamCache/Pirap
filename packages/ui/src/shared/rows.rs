use std::cell::Cell;
use std::rc::Rc;

use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, FocusHandle, KeyDownEvent, ListAlignment, ListOffset, ListState, Pixels,
    Window, div, list, px,
};
use pirap_components::focus_ring;

const OVERDRAW: f32 = 200.;
const STEP: f32 = 32.;

#[derive(Clone)]
struct Scroll {
    state: ListState,
    usual_height: Pixels,
    guessed_for_width: Rc<Cell<Option<Pixels>>>,
}

pub(crate) struct Rows {
    scroll: Scroll,
    focus: FocusHandle,
    stops: Rc<[Option<FocusHandle>]>,
    focused: Option<FocusHandle>,
}

impl Scroll {
    fn height(&self) -> Pixels {
        self.state.viewport_bounds().size.height
    }

    fn guess_the_heights(&self) {
        let width = Some(self.state.viewport_bounds().size.width);
        if self.guessed_for_width.replace(width) != width {
            let _ = self
                .state
                .clone()
                .with_uniform_item_height(self.usual_height);
        }
    }

    fn is_in_view(&self, index: usize) -> bool {
        let view = self.state.viewport_bounds();
        let row = self.state.bounds_for_item(index);
        row.is_some_and(|row| row.top() >= view.top() && row.bottom() <= view.bottom())
    }

    fn fits_in_view_with(&self, one: usize, other: usize) -> bool {
        self.usual_height * (one.abs_diff(other) + 1) <= self.height()
    }

    fn reveal(&self, index: usize) {
        if !self.is_in_view(index) {
            self.state.scroll_to_reveal_item(index);
        }
    }

    fn follows(&self, event: &KeyDownEvent) -> bool {
        let held = event.keystroke.modifiers;
        if held.platform || held.control || held.alt {
            return false;
        }
        self.guess_the_heights();
        let step = px(STEP);
        let page = (self.height() - step).max(step);
        match event.keystroke.key.as_str() {
            "down" => self.state.scroll_by(step),
            "up" => self.state.scroll_by(-step),
            "pagedown" => self.state.scroll_by(page),
            "pageup" => self.state.scroll_by(-page),
            "home" => self.state.scroll_to(ListOffset::default()),
            "end" => self.state.scroll_to_end(),
            _ => return false,
        }
        true
    }
}

impl Rows {
    pub(crate) fn new(count: usize, usual_height: f32, focus: FocusHandle) -> Self {
        Self::with_stops(vec![None; count], usual_height, focus)
    }

    pub(crate) fn with_stops(
        stops: Vec<Option<FocusHandle>>,
        usual_height: f32,
        focus: FocusHandle,
    ) -> Self {
        let state = ListState::new(0, ListAlignment::Top, px(OVERDRAW));
        state.splice_focusable(0..0, stops.iter().cloned());
        Self {
            scroll: Scroll {
                state,
                usual_height: px(usual_height),
                guessed_for_width: Rc::default(),
            },
            focus,
            stops: stops.into(),
            focused: None,
        }
    }

    fn follow_the_focus(&mut self, window: &Window, cx: &App) {
        let focused = window.focused(cx);
        if self.focused == focused {
            return;
        }
        self.focused = focused;
        if !window.last_input_was_keyboard() {
            return;
        }
        let has_focus = |stop: &Option<FocusHandle>| {
            let stop = stop.as_ref();
            stop.is_some_and(|stop| stop.contains_focused(window, cx))
        };
        let Some(at) = self.stops.iter().position(has_focus) else {
            return;
        };
        let is_stop = |index: &usize| self.stops[*index].is_some();
        let before = (0..at).rev().find(is_stop);
        let after = (at + 1..self.stops.len()).find(is_stop);
        let beside = before.into_iter().chain(after);
        for index in beside.filter(|index| self.scroll.fits_in_view_with(at, *index)) {
            self.scroll.reveal(index);
        }
        self.scroll.reveal(at);
    }

    pub(crate) fn draw(
        &mut self,
        frame: impl InteractiveElement + ParentElement + Styled + IntoElement,
        row: impl Fn(usize, &mut App) -> AnyElement + 'static,
        window: &Window,
        cx: &App,
    ) -> AnyElement {
        self.scroll.guess_the_heights();
        self.follow_the_focus(window, cx);
        let stops = Rc::clone(&self.stops);
        let rows = list(self.scroll.state.clone(), move |index, _, cx| {
            let stop = stops.get(index).cloned().flatten();
            let drawn = div().w_full().child(row(index, cx));
            match stop {
                Some(stop) => drawn.track_focus(&stop).into_any_element(),
                None => drawn.into_any_element(),
            }
        });
        let scroll = self.scroll.clone();
        frame
            .relative()
            .flex_1()
            .min_h_0()
            .track_focus(&self.focus)
            .on_key_down(move |event, window, cx| {
                if scroll.follows(event) {
                    cx.stop_propagation();
                    window.refresh();
                }
            })
            .child(rows.size_full())
            .children(focus_ring(&self.focus, 0., -2., window, cx))
            .into_any_element()
    }
}
