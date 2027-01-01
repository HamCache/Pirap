use std::rc::Rc;

use gpui_kit::base::{ElementExt as _, TestSupportExt as _};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Bounds, BoxShadow, ElementId, Entity, FocusHandle, FontWeight, KeyDownEvent,
    Pixels, Rgba, Role, ScrollHandle, SharedString, Window, black, div, px, relative,
};
use pirap_icons::Icon;
use pirap_themes::tokens;

use crate::LeavePopup;
use crate::{Named as _, POPUP_CONTEXT, PopupSide, Press, code, focus_ring, popup, words};

const MIN_WIDTH: f32 = 250.;
const MAX_HEIGHT: f32 = 460.;

#[derive(Debug, Clone)]
pub struct Choice<T> {
    pub value: T,
    pub title: SharedString,
    pub about: SharedString,
    closed: Option<SharedString>,
    is_code: bool,
}

impl<T> Choice<T> {
    pub fn new(value: T, title: impl Into<SharedString>, about: impl Into<SharedString>) -> Self {
        Self {
            value,
            title: title.into(),
            about: about.into(),
            closed: None,
            is_code: false,
        }
    }

    pub fn shown_closed_as(mut self, short: impl Into<SharedString>) -> Self {
        self.closed = Some(short.into());
        self
    }

    pub fn in_code(mut self) -> Self {
        self.is_code = true;
        self
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DropdownLook {
    Pill,
    Field,
    Compact,
}

type OnPick<T> = Rc<dyn Fn(&T, &mut Window, &mut App)>;

#[derive(IntoElement)]
pub struct Dropdown<T: Clone + PartialEq + 'static> {
    id: ElementId,
    label: SharedString,
    choices: Vec<Choice<T>>,
    selected: Option<usize>,
    empty: SharedString,
    look: DropdownLook,
    icon: Option<Icon>,
    side: PopupSide,
    is_raised: bool,
    ink: Option<Rgba>,
    on_pick: OnPick<T>,
}

impl<T: Clone + PartialEq + 'static> Dropdown<T> {
    pub fn new(
        id: impl Into<ElementId>,
        label: impl Into<SharedString>,
        choices: Vec<Choice<T>>,
        selected: Option<&T>,
        on_pick: impl Fn(&T, &mut Window, &mut App) + 'static,
    ) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            selected: selected
                .and_then(|selected| choices.iter().position(|choice| choice.value == *selected)),
            choices,
            empty: SharedString::default(),
            look: DropdownLook::Field,
            icon: None,
            side: PopupSide::Left,
            is_raised: false,
            ink: None,
            on_pick: Rc::new(on_pick),
        }
    }

    pub fn pill(mut self, icon: Icon) -> Self {
        self.look = DropdownLook::Pill;
        self.icon = Some(icon);
        self
    }

    pub fn compact(mut self) -> Self {
        self.look = DropdownLook::Compact;
        self
    }

    pub fn ink(mut self, ink: Rgba) -> Self {
        self.ink = Some(ink);
        self
    }

    pub fn raised(mut self) -> Self {
        self.is_raised = true;
        self
    }

    pub fn side(mut self, side: PopupSide) -> Self {
        self.side = side;
        self
    }

    pub fn when_empty(mut self, text: impl Into<SharedString>) -> Self {
        self.empty = text.into();
        self
    }
}

struct State {
    is_open: bool,
    highlighted: usize,
    place: Bounds<Pixels>,
    trigger: FocusHandle,
    list: FocusHandle,
    scroll: ScrollHandle,
}

impl State {
    fn open(&mut self, at: usize, window: &mut Window, cx: &mut gpui_kit::Context<Self>) {
        self.is_open = true;
        self.scroll = ScrollHandle::new();
        self.highlight(at, cx);
        self.list.focus(window, cx);
    }

    fn highlight(&mut self, at: usize, cx: &mut gpui_kit::Context<Self>) {
        self.highlighted = at;
        self.scroll.scroll_to_item(at);
        cx.notify();
    }

    fn close(&mut self, window: &mut Window, cx: &mut gpui_kit::Context<Self>) {
        if !self.is_open {
            return;
        }
        self.is_open = false;
        if self.list.is_focused(window) {
            self.trigger.focus(window, cx);
        }
        cx.notify();
    }
}

impl<T: Clone + PartialEq + 'static> RenderOnce for Dropdown<T> {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let state = window.use_keyed_state(self.id.clone(), cx, |_, cx| State {
            is_open: false,
            highlighted: 0,
            place: Bounds::default(),
            trigger: cx.focus_handle(),
            list: cx.focus_handle(),
            scroll: ScrollHandle::new(),
        });
        let (is_open, place, trigger) = {
            let state = state.read(cx);
            (state.is_open, state.place, state.trigger.clone())
        };
        let menu = is_open.then(|| self.menu(&state, place, window, cx));
        let button = self.button(&state, is_open, &trigger, cx);
        let measured = state.clone();
        div()
            .when(self.look != DropdownLook::Pill, |frame| frame.w_full())
            .child(button)
            .children(menu)
            .on_prepaint(move |bounds, _, cx| {
                if measured.read(cx).place != bounds {
                    measured.update(cx, |state, _| state.place = bounds);
                }
            })
    }
}

impl<T: Clone + PartialEq + 'static> Dropdown<T> {
    fn button(
        &self,
        state: &Entity<State>,
        is_open: bool,
        trigger: &FocusHandle,
        cx: &App,
    ) -> Press {
        let tokens = tokens(cx);
        let chosen = self.selected.and_then(|index| self.choices.get(index));
        let shown = chosen.map_or_else(
            || self.empty.clone(),
            |choice| {
                choice
                    .closed
                    .clone()
                    .unwrap_or_else(|| choice.title.clone())
            },
        );
        let title = if chosen.is_some_and(|choice| choice.is_code) {
            code(shown.clone())
        } else {
            words(shown.clone())
        };
        let title = match self.ink {
            Some(ink) => title.text_color(ink).font_weight(FontWeight::SEMIBOLD),
            None => title,
        };
        let (count, selected) = (self.choices.len(), self.selected.unwrap_or(0));
        let label = SharedString::from(format!("{}: {shown}", self.label));
        let edge = if is_open { tokens.accent } else { tokens.line };
        let press = Press::new(self.id.clone(), label)
            .role(Role::ComboBox)
            .focus(trigger)
            .radius(9.)
            .aria_expanded(is_open)
            .border_1()
            .border_color(edge)
            .text_color(tokens.ink)
            .hover(|style| style.border_color(tokens.accent))
            .on_click({
                let state = state.clone();
                move |_, window, cx| {
                    state.update(cx, |state, cx| {
                        if state.is_open {
                            state.close(window, cx);
                        } else {
                            state.open(selected.min(count.saturating_sub(1)), window, cx);
                        }
                    });
                }
            })
            .on_key_down({
                let state = state.clone();
                move |event: &KeyDownEvent, window, cx| {
                    let opens = matches!(event.keystroke.key.as_str(), "down" | "up");
                    if opens && !state.read(cx).is_open {
                        state.update(cx, |state, cx| {
                            state.open(selected.min(count.saturating_sub(1)), window, cx);
                        });
                        cx.stop_propagation();
                    }
                }
            });
        let icon = self.icon.map(|icon| icon.sized(16.).text_color(tokens.ink));
        let turned = if is_open {
            Icon::ChevronUp
        } else {
            Icon::Chevron
        };
        let arrow = turned.sized(16.).text_color(tokens.ink);
        match self.look {
            DropdownLook::Compact => press
                .w_full()
                .h(px(26.))
                .px(px(6.))
                .gap(px(4.))
                .radius(5.)
                .border_color(if is_open {
                    tokens.accent.into()
                } else {
                    gpui_kit::transparent_black()
                })
                .justify_start()
                .child(title.flex_1().min_w_0().text_left().truncate())
                .child(arrow),
            DropdownLook::Pill => press
                .min_h(px(30.))
                .px(px(11.))
                .py(px(3.))
                .gap(px(8.))
                .bg(tokens.pill)
                .children(icon)
                .child(
                    title
                        .font_weight(FontWeight::SEMIBOLD)
                        .max_w(px(200.))
                        .truncate(),
                )
                .child(arrow),
            DropdownLook::Field => press
                .w_full()
                .h(px(36.))
                .px(px(12.))
                .gap(px(8.))
                .justify_start()
                .bg(if self.is_raised {
                    tokens.panel
                } else {
                    tokens.sunk
                })
                .children(icon)
                .child(
                    title
                        .flex_1()
                        .min_w_0()
                        .text_left()
                        .font_weight(FontWeight::SEMIBOLD)
                        .truncate(),
                )
                .child(arrow),
        }
    }

    fn menu(
        &self,
        state: &Entity<State>,
        place: Bounds<Pixels>,
        window: &mut Window,
        cx: &mut App,
    ) -> impl IntoElement + use<T> {
        let tokens = tokens(cx);
        let (highlighted, list, scroll) = {
            let state = state.read(cx);
            (state.highlighted, state.list.clone(), state.scroll.clone())
        };
        let by_keyboard = window.last_input_was_keyboard();
        let items: Vec<AnyElement> = self
            .choices
            .iter()
            .enumerate()
            .map(|(index, choice)| {
                let is_selected = self.selected == Some(index);
                let title = if choice.is_code {
                    code(choice.title.clone())
                } else {
                    words(choice.title.clone())
                };
                div()
                    .id(("choice", index))
                    .test_support()
                    .role(Role::ListBoxOption)
                    .named(SharedString::from(format!(
                        "{}: {}",
                        choice.title, choice.about
                    )))
                    .aria_selected(is_selected)
                    .relative()
                    .flex()
                    .gap(px(8.))
                    .px(px(10.))
                    .py(px(7.))
                    .rounded(px(8.))
                    .cursor_pointer()
                    .border_2()
                    .border_color(gpui_kit::transparent_black())
                    .hover(|style| style.border_color(tokens.accent))
                    .when(is_selected, |item| item.bg(tokens.tint))
                    .when(by_keyboard && index == highlighted, |item| {
                        item.border_color(tokens.accent)
                    })
                    .on_click({
                        let (state, pick, value) =
                            (state.clone(), self.on_pick.clone(), choice.value.clone());
                        move |_, window, cx| {
                            state.update(cx, |state, cx| state.close(window, cx));
                            pick(&value, window, cx);
                        }
                    })
                    .child(div().w(px(18.)).flex_none().pt(px(2.)).children(
                        is_selected.then(|| Icon::Check.sized(15.).text_color(tokens.accent)),
                    ))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(
                                title
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .when(is_selected, |title| title.text_color(tokens.accent)),
                            )
                            .when(!choice.about.is_empty(), |item| {
                                item.child(
                                    words(choice.about.clone())
                                        .text_size(px(12.))
                                        .line_height(relative(1.45))
                                        .text_color(tokens.muted),
                                )
                            }),
                    )
                    .into_any_element()
            })
            .collect();
        let values: Vec<T> = self
            .choices
            .iter()
            .map(|choice| choice.value.clone())
            .collect();
        let on_key = {
            let (state, pick) = (state.clone(), self.on_pick.clone());
            move |event: &KeyDownEvent, window: &mut Window, cx: &mut App| {
                let last = values.len().saturating_sub(1);
                let now = state.read(cx).highlighted;
                let target = match event.keystroke.key.as_str() {
                    "down" => (now + 1).min(last),
                    "up" => now.saturating_sub(1),
                    "home" => 0,
                    "end" => last,
                    "enter" | "space" => {
                        state.update(cx, |state, cx| state.close(window, cx));
                        if let Some(value) = values.get(now) {
                            pick(value, window, cx);
                        }
                        cx.stop_propagation();
                        return;
                    }
                    "escape" => {
                        state.update(cx, |state, cx| state.close(window, cx));
                        cx.stop_propagation();
                        return;
                    }
                    _ => return,
                };
                state.update(cx, |state, cx| state.highlight(target, cx));
                cx.stop_propagation();
            }
        };
        let ring = focus_ring(&list, 12., -2., window, cx).filter(|_| self.choices.is_empty());
        let left = state.clone();
        let content = div()
            .id("choices")
            .test_support()
            .role(Role::ListBox)
            .named(self.label.clone())
            .track_focus(&list)
            .key_context(POPUP_CONTEXT)
            .on_action(move |_: &LeavePopup, window, cx| {
                left.update(cx, |state, cx| state.close(window, cx));
            })
            .on_key_down(on_key)
            .w(place.size.width.max(px(MIN_WIDTH)))
            .max_h(px(MAX_HEIGHT).min(window.viewport_size().height * 0.7))
            .overflow_y_scroll()
            .track_scroll(&scroll)
            .flex()
            .flex_col()
            .p(px(5.))
            .rounded(px(12.))
            .border_1()
            .border_color(tokens.line)
            .bg(tokens.popover)
            .text_color(tokens.ink)
            .shadow(vec![
                BoxShadow::new(px(0.), px(16.), black().opacity(0.3)).blur_radius(px(40.)),
            ])
            .children(items)
            .children(ring);
        let dismissed = state.clone();
        popup(place, self.side, content, move |window, cx| {
            dismissed.update(cx, |state, cx| state.close(window, cx));
        })
    }
}
