mod row;

use std::rc::Rc;

use gpui_kit::prelude::*;
use gpui_kit::{
    App, ElementId, FocusHandle, FontWeight, KeyDownEvent, Role, SharedString, Window, div,
    linear_color_stop, linear_gradient, px,
};
use pirap_icons::Icon;
use pirap_themes::tokens;

use crate::badge::count_badge;
use crate::{Named as _, Press, words};

pub use row::{Mark, TabChoice, TabRow};

pub(crate) type OnPick<T> = Rc<dyn Fn(&T, &mut Window, &mut App)>;

fn target(key: &str, now: usize, count: usize) -> Option<usize> {
    match key {
        "right" => Some((now + 1) % count),
        "left" => Some((now + count - 1) % count),
        "home" => Some(0),
        "end" => Some(count - 1),
        _ => None,
    }
}

pub(crate) fn handles(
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

pub(crate) fn on_arrow<T: Clone + 'static>(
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
