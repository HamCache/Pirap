use std::rc::Rc;

use gpui_kit::prelude::*;
use gpui_kit::{
    App, ElementId, FocusHandle, FontWeight, KeyDownEvent, Role, SharedString, Window, div,
    linear_color_stop, linear_gradient, px,
};

use super::badge::{count_badge, dot};
use super::{Named as _, Press, words};
use crate::icons::Icon;
use crate::theme::tokens;

pub(super) type OnPick<T> = Rc<dyn Fn(&T, &mut Window, &mut App)>;

fn target(key: &str, now: usize, count: usize) -> Option<usize> {
    match key {
        "right" => Some((now + 1) % count),
        "left" => Some((now + count - 1) % count),
        "home" => Some(0),
        "end" => Some(count - 1),
        _ => None,
    }
}

pub(super) fn handles(
    id: &ElementId,
    count: usize,
    window: &mut Window,
    cx: &mut App,
) -> Rc<Vec<FocusHandle>> {
    let state = window.use_keyed_state(id.clone(), cx, |_, _| Rc::new(Vec::<FocusHandle>::new()));
    let known = state.read(cx).clone();
    if known.len() == count {
        return known;
    }
    let mut handles = known.as_ref().clone();
    handles.resize_with(count, || cx.focus_handle());
    let handles = Rc::new(handles);
    state.update(cx, |state, _| *state = handles.clone());
    handles
}

pub(super) fn on_arrow<T: Clone + 'static>(
    index: usize,
    values: Rc<Vec<T>>,
    handles: Rc<Vec<FocusHandle>>,
    pick: OnPick<T>,
) -> impl Fn(&KeyDownEvent, &mut Window, &mut App) + 'static {
    move |event, window, cx| {
        let Some(next) = target(event.keystroke.key.as_str(), index, values.len()) else {
            return;
        };
        handles[next].focus(window, cx);
        pick(&values[next], window, cx);
        cx.stop_propagation();
    }
}

#[derive(Debug, Clone)]
pub struct Segment<T> {
    pub value: T,
    pub icon: Icon,
    pub name: SharedString,
    pub count: usize,
    pub spoken: SharedString,
}

#[derive(IntoElement)]
pub struct Segments<T: Clone + PartialEq + 'static> {
    id: ElementId,
    label: SharedString,
    segments: Vec<Segment<T>>,
    current: T,
    has_icons: bool,
    on_pick: OnPick<T>,
}

impl<T: Clone + PartialEq + 'static> Segments<T> {
    pub fn new(
        id: impl Into<ElementId>,
        label: impl Into<SharedString>,
        segments: Vec<Segment<T>>,
        current: T,
        on_pick: impl Fn(&T, &mut Window, &mut App) + 'static,
    ) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            segments,
            current,
            has_icons: true,
            on_pick: Rc::new(on_pick),
        }
    }

    pub fn icons(mut self, has_icons: bool) -> Self {
        self.has_icons = has_icons;
        self
    }
}

impl<T: Clone + PartialEq + 'static> RenderOnce for Segments<T> {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let tokens = tokens(cx);
        let handles = handles(&self.id, self.segments.len(), window, cx);
        let values: Rc<Vec<T>> = Rc::new(
            self.segments
                .iter()
                .map(|segment| segment.value.clone())
                .collect(),
        );
        let tabs = self
            .segments
            .into_iter()
            .enumerate()
            .map(|(index, segment)| {
                let is_current = segment.value == self.current;
                let ink = if is_current {
                    tokens.accent
                } else {
                    tokens.muted
                };
                let pick = self.on_pick.clone();
                let value = segment.value.clone();
                let (from, to) = tokens.chosen;
                Press::new(("segment", index), segment.spoken)
                    .role(Role::Tab)
                    .aria_selected(is_current)
                    .focus(&handles[index])
                    .tab_stop(is_current)
                    .ring_inside()
                    .flex_none()
                    .h(px(32.))
                    .pl(px(10.))
                    .pr(px(9.))
                    .gap(px(7.))
                    .border_1()
                    .border_color(gpui_kit::transparent_black())
                    .text_color(ink)
                    .font_weight(FontWeight::MEDIUM)
                    .when(is_current, |tab| {
                        tab.border_color(tokens.tab_edge).bg(linear_gradient(
                            100.,
                            linear_color_stop(from, 0.),
                            linear_color_stop(to, 1.),
                        ))
                    })
                    .when(!is_current, |tab| {
                        tab.hover(|style| style.bg(tokens.tab_hover).text_color(tokens.ink))
                    })
                    .on_click(move |_, window, cx| pick(&value, window, cx))
                    .on_key_down(on_arrow(
                        index,
                        values.clone(),
                        handles.clone(),
                        self.on_pick.clone(),
                    ))
                    .children(
                        self.has_icons
                            .then(|| segment.icon.sized(16.).text_color(ink)),
                    )
                    .child(words(segment.name).whitespace_nowrap())
                    .child(count_badge(segment.count, is_current, cx))
            });
        div()
            .id(self.id)
            .role(Role::TabList)
            .named(self.label)
            .flex()
            .flex_none()
            .max_w_full()
            .overflow_x_scroll()
            .gap(px(3.))
            .p(px(3.))
            .rounded(px(11.))
            .border_1()
            .border_color(tokens.line)
            .bg(tokens.sunk)
            .children(tabs)
    }
}

#[derive(Debug, Clone)]
pub struct DocumentTab<T> {
    pub value: T,
    pub name: SharedString,
    pub has_draft: bool,
    pub close_label: SharedString,
}

#[derive(IntoElement)]
pub struct DocumentTabs<T: Clone + PartialEq + 'static> {
    id: ElementId,
    label: SharedString,
    tabs: Vec<DocumentTab<T>>,
    current: Option<T>,
    on_pick: OnPick<T>,
    on_close: OnPick<T>,
}

impl<T: Clone + PartialEq + 'static> DocumentTabs<T> {
    pub fn new(
        id: impl Into<ElementId>,
        label: impl Into<SharedString>,
        tabs: Vec<DocumentTab<T>>,
        current: Option<T>,
        on_pick: impl Fn(&T, &mut Window, &mut App) + 'static,
        on_close: impl Fn(&T, &mut Window, &mut App) + 'static,
    ) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            tabs,
            current,
            on_pick: Rc::new(on_pick),
            on_close: Rc::new(on_close),
        }
    }
}

impl<T: Clone + PartialEq + 'static> RenderOnce for DocumentTabs<T> {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let tokens = tokens(cx);
        let handles = handles(&self.id, self.tabs.len(), window, cx);
        let values: Rc<Vec<T>> = Rc::new(self.tabs.iter().map(|tab| tab.value.clone()).collect());
        let tabs: Vec<_> = self
            .tabs
            .into_iter()
            .enumerate()
            .map(|(index, tab)| {
                let is_current = self.current.as_ref() == Some(&tab.value);
                let (pick, picked) = (self.on_pick.clone(), tab.value.clone());
                let (close, closed) = (self.on_close.clone(), tab.value.clone());
                let title = Press::new(("tab", index), tab.name.clone())
                    .role(Role::Tab)
                    .aria_selected(is_current)
                    .focus(&handles[index])
                    .tab_stop(is_current)
                    .ring_inside()
                    .flex_1()
                    .min_w_0()
                    .justify_start()
                    .gap(px(6.))
                    .h(px(34.))
                    .pl(px(10.))
                    .text_color(if is_current { tokens.ink } else { tokens.muted })
                    .when(is_current, |tab| tab.font_weight(FontWeight::SEMIBOLD))
                    .on_click(move |_, window, cx| pick(&picked, window, cx))
                    .on_key_down(on_arrow(
                        index,
                        values.clone(),
                        handles.clone(),
                        self.on_pick.clone(),
                    ))
                    .child(words(tab.name).truncate())
                    .children(tab.has_draft.then(|| dot(cx)));
                div()
                    .relative()
                    .flex()
                    .items_center()
                    .w(px(190.))
                    .min_w(px(92.))
                    .flex_shrink(1.)
                    .border_1()
                    .border_b_0()
                    .rounded_t(px(9.))
                    .border_color(gpui_kit::transparent_black())
                    .when(is_current, |frame| {
                        frame.bg(tokens.panel).border_color(tokens.line).child(
                            div()
                                .absolute()
                                .top(px(-1.))
                                .left(px(10.))
                                .right(px(10.))
                                .h(px(2.))
                                .bg(tokens.accent),
                        )
                    })
                    .child(title)
                    .child(
                        Press::new(("close-tab", index), tab.close_label)
                            .radius(6.)
                            .size(px(25.))
                            .mx(px(3.))
                            .hover(|style| style.bg(tokens.tint))
                            .on_click(move |_, window, cx| close(&closed, window, cx))
                            .child(Icon::Close.sized(14.).text_color(tokens.muted)),
                    )
            })
            .collect();
        div()
            .id(self.id)
            .role(Role::TabList)
            .named(self.label)
            .flex()
            .flex_none()
            .px(px(10.))
            .pt(px(6.))
            .border_b_1()
            .border_color(tokens.line)
            .bg(tokens.sunk)
            .children(tabs)
    }
}
