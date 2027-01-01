mod added;
mod sets;

use gpui_kit::base::TestSupportExt as _;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, Entity, FontWeight, Global, Toggled, Window, div, px};
use pirap_components::{Mark, Press, words};
use pirap_text::Msg;
use pirap_themes::tokens;

use super::{Revealed, Shown, Tab, count_of};
use crate::screens::request::RequestScreen;
use crate::screens::request::card::follow_with_the_card;
use crate::screens::request::inputs::{EntryTable, head};
use crate::screens::request::model::{Page, RequestChange};

struct PreviewAdded;

impl Global for PreviewAdded {}

impl RequestScreen {
    #[cfg(any(feature = "dev", debug_assertions))]
    pub(crate) fn preview_the_added_headers(cx: &mut App) {
        cx.set_global(PreviewAdded);
    }
}

fn is_previewed(cx: &mut App) -> bool {
    let is_previewed = cx.has_global::<PreviewAdded>();
    if is_previewed {
        cx.remove_global::<PreviewAdded>();
    }
    is_previewed
}

pub(super) struct Headers {
    own: EntryTable,
    sets: sets::Sets,
    shows_added: Entity<bool>,
    revealed: Revealed,
}

impl Headers {
    pub(super) fn point_at(
        &mut self,
        row: usize,
        window: &mut Window,
        cx: &mut Context<RequestScreen>,
    ) {
        self.own.point_at_description(row, window, cx);
    }
}

impl Tab for Headers {
    fn mark(page: &Page) -> Mark {
        count_of(&page.request.headers)
    }

    fn new(page: &Page, window: &mut Window, cx: &mut Context<RequestScreen>) -> Self {
        let is_previewed = is_previewed(cx);
        let shows_added = cx.new(|_| is_previewed);
        cx.observe(&shows_added, |_, _, cx| cx.notify()).detach();
        let own = EntryTable::new(
            "own-headers",
            Msg::HeadersTab,
            |request| &request.headers,
            |headers, _| RequestChange::Headers(headers),
            page,
            cx,
        );
        follow_with_the_card(&own.table, window, cx);
        Self {
            own,
            sets: sets::Sets::new(cx),
            shows_added,
            revealed: Revealed::default(),
        }
    }

    fn follow(&mut self, page: &Page, window: &mut Window, cx: &mut Context<RequestScreen>) {
        self.own.follow(page, window, cx);
    }

    fn draw(
        &mut self,
        shown: Shown<'_>,
        window: &mut Window,
        cx: &mut Context<RequestScreen>,
    ) -> AnyElement {
        let own = self.own.element(Msg::HeadersTab, shown.names, cx);
        let shows_added = *self.shows_added.read(cx);
        let rows = added::rows(shown.page, cx);
        let added_switch = self.added_switch(rows.len(), shows_added, cx);
        let actions = [added_switch].into_iter().chain(self.own.switch(cx));
        let mut shown_rows = vec![
            head(Msg::HeadersTab.text(cx), actions).into_any_element(),
            self.sets.draw(shown.page, &self.own.table, cx),
            own.into_any_element(),
        ];
        if shows_added {
            let hint = words(Msg::HeadersAddedHint.text(cx))
                .px(px(16.))
                .py(px(4.))
                .text_size(px(12.))
                .text_color(tokens(cx).muted);
            shown_rows.push(head(Msg::HeadersAdded.text(cx), []).into_any_element());
            shown_rows.extend(added::lines(&rows, shown.page, cx));
            shown_rows.push(hint.into_any_element());
        }
        let shown_rows = self
            .revealed
            .around((&self.own.table, 2), shown_rows, window, cx);
        div()
            .id("headers")
            .size_full()
            .flex()
            .flex_col()
            .overflow_y_scroll()
            .track_scroll(&self.revealed.scroll)
            .children(shown_rows)
            .test_support()
            .into_any_element()
    }
}

impl Headers {
    fn added_switch(&self, count: usize, shows_added: bool, cx: &App) -> AnyElement {
        let label = Msg::HeadersShowAdded {
            count: count.to_string(),
        }
        .text(cx);
        let state = self.shows_added.clone();
        Press::new("show-added", label.clone())
            .aria_toggled(if shows_added {
                Toggled::True
            } else {
                Toggled::False
            })
            .radius(4.)
            .flex_none()
            .text_color(tokens(cx).accent)
            .font_weight(FontWeight::SEMIBOLD)
            .on_click(move |_, _, cx| {
                state.update(cx, |shows_added, cx| {
                    *shows_added = !*shows_added;
                    cx.notify();
                });
            })
            .child(words(label))
            .into_any_element()
    }
}
