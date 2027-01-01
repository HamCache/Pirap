use gpui_kit::base::TestSupportExt as _;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, FocusHandle, ScrollHandle, Window, div};

#[derive(Default)]
pub(in crate::screens::request) struct Followed {
    scroll: ScrollHandle,
    rows: Vec<FocusHandle>,
    focused: Option<FocusHandle>,
}

impl Followed {
    pub fn around(
        &mut self,
        rows: Vec<AnyElement>,
        window: &Window,
        cx: &mut App,
    ) -> impl IntoElement + use<> {
        self.around_as("request-settings", rows, window, cx)
    }

    pub fn around_as(
        &mut self,
        id: &'static str,
        rows: Vec<AnyElement>,
        window: &Window,
        cx: &mut App,
    ) -> impl IntoElement + use<> {
        self.rows.resize_with(rows.len(), || cx.focus_handle());
        self.reveal(window, cx);
        let tracked = self.rows.iter().zip(rows);
        let rows =
            tracked.map(|(focus, row)| div().w_full().flex_none().track_focus(focus).child(row));
        div()
            .id(id)
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .children(rows)
            .test_support()
    }

    fn reveal(&mut self, window: &Window, cx: &App) {
        let focused = window.focused(cx);
        if self.focused == focused {
            return;
        }
        self.focused = focused;
        if !window.last_input_was_keyboard() {
            return;
        }
        let holds = |row: &FocusHandle| row.contains_focused(window, cx);
        if let Some(row) = self.rows.iter().position(holds) {
            self.scroll.scroll_to_item(row);
        }
    }
}
