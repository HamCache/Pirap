use std::ops::Range;

use gpui_kit::{App, Context, FocusHandle, IntoElement, ListAlignment, ListOffset};
use gpui_kit::{ListSizingBehavior, ListState, Pixels, Styled as _, Window, list, px};
use pirap_application::session::CookieGroup;
use pirap_domain::Cookie;

use super::CookiePanel;

const OVERDRAW: f32 = 200.;
const USUAL_HEIGHT: f32 = 41.;
const MOST_IN_A_DOMAIN: usize = 10_000;

pub(super) enum Content {
    Domain {
        index: usize,
        domain: String,
        count: usize,
    },
    Columns,
    Cookie {
        id: usize,
        cookie: Cookie,
    },
}

pub(super) struct Line {
    pub(super) content: Content,
    pub(super) focus: FocusHandle,
}

pub(super) struct Lines {
    all: Vec<Line>,
    state: ListState,
    guessed_for_width: Option<Pixels>,
    focused: Option<FocusHandle>,
}

impl Content {
    fn all_of(groups: Vec<CookieGroup>) -> Vec<Self> {
        let of_group = |(index, group): (usize, CookieGroup)| {
            let heading = Self::Domain {
                index,
                domain: group.domain,
                count: group.cookies.len(),
            };
            let cookies = group.cookies.into_iter().enumerate();
            let cookies = cookies.map(move |(row, cookie)| Self::Cookie {
                id: index * MOST_IN_A_DOMAIN + row,
                cookie,
            });
            [heading, Self::Columns].into_iter().chain(cookies)
        };
        groups.into_iter().enumerate().flat_map(of_group).collect()
    }

    fn is_as_before(&self, before: &Self) -> bool {
        match (self, before) {
            (Self::Domain { domain: now, .. }, Self::Domain { domain: before, .. }) => {
                now == before
            }
            (Self::Columns, Self::Columns) => true,
            (Self::Cookie { cookie: now, .. }, Self::Cookie { cookie: before, .. }) => {
                now == before
            }
            _ => false,
        }
    }
}

impl Lines {
    pub(super) fn new() -> Self {
        Self {
            all: Vec::new(),
            state: ListState::new(0, ListAlignment::Top, px(OVERDRAW)),
            guessed_for_width: None,
            focused: None,
        }
    }

    pub(super) fn is_empty(&self) -> bool {
        self.all.is_empty()
    }

    pub(super) fn get(&self, index: usize) -> Option<&Line> {
        self.all.get(index)
    }

    pub(super) fn show(&mut self, groups: Vec<CookieGroup>, cx: &mut App) {
        let now = Content::all_of(groups);
        let (old, new) = self.changed(&now);
        let before = std::mem::take(&mut self.all).into_iter();
        let mut focuses: Vec<FocusHandle> = before.map(|line| line.focus).collect();
        focuses.splice(old.clone(), new.clone().map(|_| cx.focus_handle()));
        let lines = now.into_iter().zip(focuses);
        self.all = lines
            .map(|(content, focus)| Line { content, focus })
            .collect();
        if !(old.is_empty() && new.is_empty()) {
            let focuses = self.all[new].iter().map(|line| Some(line.focus.clone()));
            self.state.splice_focusable(old, focuses);
            self.guessed_for_width = None;
        }
    }

    fn changed(&self, now: &[Content]) -> (Range<usize>, Range<usize>) {
        let is_same = |(before, now): &(&Line, &Content)| now.is_as_before(&before.content);
        let start = self.all.iter().zip(now).take_while(is_same).count();
        let (before, after) = (&self.all[start..], &now[start..]);
        let from_the_end = before.iter().rev().zip(after.iter().rev());
        let end = from_the_end.take_while(is_same).count();
        (start..self.all.len() - end, start..now.len() - end)
    }

    pub(super) fn go_to_the_top(&self) {
        self.state.scroll_to(ListOffset::default());
    }

    pub(super) fn follow(&mut self, window: &Window, cx: &App) {
        let focused = window.focused(cx);
        if self.focused == focused {
            return;
        }
        self.focused = focused;
        if !window.last_input_was_keyboard() {
            return;
        }
        let mut lines = self.all.iter();
        let Some(at) = lines.position(|line| line.focus.contains_focused(window, cx)) else {
            return;
        };
        let can_be_reached = |index: &usize| !matches!(self.all[*index].content, Content::Columns);
        let before = (0..at).rev().find(can_be_reached);
        let after = (at + 1..self.all.len()).find(can_be_reached);
        for index in before.into_iter().chain(after).chain([at]) {
            if !self.is_in_view(index) {
                self.state.scroll_to_reveal_item(index);
            }
        }
    }

    pub(super) fn guess_the_heights(&mut self) {
        let width = self.state.viewport_bounds().size.width;
        if self.guessed_for_width != Some(width) {
            self.guessed_for_width = Some(width);
            let state = self.state.clone();
            self.state = state.with_uniform_item_height(px(USUAL_HEIGHT));
        }
    }

    fn is_in_view(&self, index: usize) -> bool {
        let view = self.state.viewport_bounds();
        let line = self.state.bounds_for_item(index);
        line.is_some_and(|line| line.top() >= view.top() && line.bottom() <= view.bottom())
    }

    pub(super) fn draw(&self, cx: &mut Context<CookiePanel>) -> impl IntoElement + use<> {
        let panel = cx.entity();
        list(self.state.clone(), move |index, window, cx| {
            panel.update(cx, |panel, cx| panel.line(index, window, cx))
        })
        .with_sizing_behavior(ListSizingBehavior::Infer)
        .min_h_0()
        .w_full()
    }
}
