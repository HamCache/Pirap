use gpui_kit::base::TestSupportExt as _;
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Bounds, Context, CursorStyle, Entity, EventEmitter, FocusHandle, KeyDownEvent,
    MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Orientation, Pixels, Point, Role,
    SharedString, Window, canvas, div, px, relative,
};
use pirap_text::Msg;
use pirap_themes::tokens;

use crate::Named as _;

const ARROW_STEP: f32 = 10.;
const HANDLE_WIDTH: f32 = 11.;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SplitDirection {
    SideBySide,
    Stacked,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SplitShares {
    pub side_by_side: f32,
    pub stacked: f32,
}

impl Default for SplitShares {
    fn default() -> Self {
        Self {
            side_by_side: 0.5,
            stacked: 0.5,
        }
    }
}

impl SplitShares {
    pub fn of(&self, direction: SplitDirection) -> f32 {
        match direction {
            SplitDirection::SideBySide => self.side_by_side,
            SplitDirection::Stacked => self.stacked,
        }
    }

    fn with(self, direction: SplitDirection, share: f32) -> Self {
        match direction {
            SplitDirection::SideBySide => Self {
                side_by_side: share,
                ..self
            },
            SplitDirection::Stacked => Self {
                stacked: share,
                ..self
            },
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SplitEvent {
    Moved(SplitShares),
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Room {
    direction: SplitDirection,
    total: f32,
    first_at_least: f32,
    second_at_least: f32,
}

impl Room {
    fn first(&self, share: f32) -> f32 {
        self.held(self.total * share)
    }

    fn smallest(&self) -> f32 {
        let wanted = self.first_at_least + self.second_at_least;
        if wanted > self.total {
            self.total * self.first_at_least / wanted
        } else {
            self.first_at_least
        }
    }

    fn largest(&self) -> f32 {
        (self.total - self.second_at_least).max(self.smallest())
    }

    fn held(&self, first: f32) -> f32 {
        first.clamp(self.smallest(), self.largest()).round()
    }

    fn percent(&self, first: f32) -> f64 {
        f64::from((first / self.total.max(1.) * 100.).round())
    }

    fn along(&self, place: Point<Pixels>) -> f32 {
        match self.direction {
            SplitDirection::SideBySide => place.x.into(),
            SplitDirection::Stacked => place.y.into(),
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct Drag {
    from: f32,
    first: f32,
    before: SplitShares,
    room: Room,
}

pub struct Split {
    shares: SplitShares,
    usual: SplitShares,
    drag: Option<Drag>,
    handle: FocusHandle,
}

impl EventEmitter<SplitEvent> for Split {}

impl Split {
    pub fn new(usual: SplitShares, cx: &mut Context<Self>) -> Self {
        Self {
            shares: usual,
            usual,
            drag: None,
            handle: cx.focus_handle().tab_stop(true),
        }
    }

    pub fn shares(&self) -> SplitShares {
        self.shares
    }

    pub fn set_shares(&mut self, shares: SplitShares, cx: &mut Context<Self>) {
        if self.drag.is_none() && self.shares != shares {
            self.shares = shares;
            cx.notify();
        }
    }

    fn put(&mut self, room: Room, first: f32) {
        let share = room.held(first) / room.total.max(1.);
        self.shares = self.shares.with(room.direction, share);
    }

    fn choose(&mut self, shares: SplitShares, cx: &mut Context<Self>) {
        if self.shares != shares {
            self.shares = shares;
            cx.emit(SplitEvent::Moved(shares));
        }
        cx.notify();
    }

    fn drag_to(&mut self, place: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(drag) = self.drag else { return };
        self.put(drag.room, drag.first + drag.room.along(place) - drag.from);
        cx.notify();
    }

    fn release(&mut self, cx: &mut Context<Self>) {
        let Some(drag) = self.drag.take() else { return };
        if self.shares != drag.before {
            cx.emit(SplitEvent::Moved(self.shares));
        }
        cx.notify();
    }

    fn on_press(
        &mut self,
        event: &MouseDownEvent,
        room: Room,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        window.prevent_default();
        self.handle.focus(window, cx);
        if event.click_count == 2 {
            self.drag = None;
            let usual = self.usual.of(room.direction);
            self.choose(self.shares.with(room.direction, usual), cx);
            return;
        }
        self.drag = Some(Drag {
            from: room.along(event.position),
            first: room.first(self.shares.of(room.direction)),
            before: self.shares,
            room,
        });
        cx.notify();
    }

    fn on_key(&mut self, event: &KeyDownEvent, room: Room, cx: &mut Context<Self>) {
        let first = room.first(self.shares.of(room.direction));
        let (back, on) = match room.direction {
            SplitDirection::SideBySide => ("left", "right"),
            SplitDirection::Stacked => ("up", "down"),
        };
        let first = match event.keystroke.key.as_str() {
            key if key == back => first - ARROW_STEP,
            key if key == on => first + ARROW_STEP,
            "home" => room.smallest(),
            "end" => room.largest(),
            _ => return,
        };
        let before = self.shares;
        self.put(room, first);
        let moved = std::mem::replace(&mut self.shares, before);
        self.choose(moved, cx);
        cx.stop_propagation();
    }

    fn follow(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let (split, is_dragging) = (cx.entity(), self.drag.is_some());
        canvas(
            |_, _, _| {},
            move |_, (), window, _| {
                if !is_dragging {
                    return;
                }
                let moving = split.clone();
                window.on_mouse_event(move |event: &MouseMoveEvent, _, _, cx| {
                    moving.update(cx, |split, cx| {
                        if event.pressed_button == Some(MouseButton::Left) {
                            split.drag_to(event.position, cx);
                        } else {
                            split.release(cx);
                        }
                    });
                });
                window.on_mouse_event(move |event: &MouseUpEvent, _, _, cx| {
                    split.update(cx, |split, cx| {
                        split.drag_to(event.position, cx);
                        split.release(cx);
                    });
                });
            },
        )
        .size_0()
    }

    fn handle(
        &self,
        id: &SharedString,
        label: &SharedString,
        room: Room,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let accent = tokens(cx).accent;
        let is_marked = self.drag.is_some()
            || self.handle.is_focused(window) && window.last_input_was_keyboard();
        let first = room.first(self.shares.of(room.direction));
        let is_stacked = room.direction == SplitDirection::Stacked;
        let label = label.to_string();
        let (words, orientation, cursor) = if is_stacked {
            (
                Msg::SplitUpAndDown { label },
                Orientation::Horizontal,
                CursorStyle::ResizeUpDown,
            )
        } else {
            (
                Msg::SplitLeftAndRight { label },
                Orientation::Vertical,
                CursorStyle::ResizeLeftRight,
            )
        };
        let group = SharedString::from(format!("{id}-handle"));
        let line = div()
            .absolute()
            .rounded(px(3.))
            .map(|line| match room.direction {
                SplitDirection::SideBySide => line.top_0().bottom_0().left(px(4.)).w(px(3.)),
                SplitDirection::Stacked => line.left_0().right_0().top(px(4.)).h(px(3.)),
            })
            .group_hover(group.clone(), move |style| style.bg(accent))
            .when(is_marked, |line| line.bg(accent));
        let start = px(first - HANDLE_WIDTH / 2.);
        div()
            .id(group.clone())
            .test_support()
            .role(Role::Splitter)
            .named(words.text(cx))
            .aria_orientation(orientation)
            .aria_numeric_value(room.percent(first))
            .aria_min_numeric_value(room.percent(room.smallest()))
            .aria_max_numeric_value(room.percent(room.largest()))
            .track_focus(&self.handle)
            .group(group)
            .absolute()
            .map(|handle| match room.direction {
                SplitDirection::SideBySide => {
                    handle.top_0().bottom_0().left(start).w(px(HANDLE_WIDTH))
                }
                SplitDirection::Stacked => handle.left_0().right_0().top(start).h(px(HANDLE_WIDTH)),
            })
            .cursor(cursor)
            .occlude()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |split, event, window, cx| {
                    split.on_press(event, room, window, cx);
                }),
            )
            .on_key_down(cx.listener(move |split, event, _, cx| split.on_key(event, room, cx)))
            .child(line)
            .child(self.follow(cx))
    }
}

#[derive(IntoElement)]
pub struct SplitPanes {
    id: SharedString,
    label: SharedString,
    split: Entity<Split>,
    first: AnyElement,
    second: AnyElement,
    stacked_under: f32,
    widths: (f32, f32),
    heights: (f32, f32),
}

impl SplitPanes {
    pub fn new(
        id: impl Into<SharedString>,
        label: impl Into<SharedString>,
        split: &Entity<Split>,
        first: impl IntoElement,
        second: impl IntoElement,
    ) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            split: split.clone(),
            first: first.into_any_element(),
            second: second.into_any_element(),
            stacked_under: 0.,
            widths: (240., 240.),
            heights: (120., 120.),
        }
    }

    pub fn stacked_under(mut self, width: f32) -> Self {
        self.stacked_under = width;
        self
    }

    pub fn widths_at_least(mut self, first: f32, second: f32) -> Self {
        self.widths = (first, second);
        self
    }

    pub fn heights_at_least(mut self, first: f32, second: f32) -> Self {
        self.heights = (first, second);
        self
    }

    fn room(&self, bounds: Bounds<Pixels>) -> Room {
        let width = f32::from(bounds.size.width);
        if width < self.stacked_under {
            Room {
                direction: SplitDirection::Stacked,
                total: bounds.size.height.into(),
                first_at_least: self.heights.0,
                second_at_least: self.heights.1,
            }
        } else {
            Room {
                direction: SplitDirection::SideBySide,
                total: width,
                first_at_least: self.widths.0,
                second_at_least: self.widths.1,
            }
        }
    }

    fn panes(self, bounds: Bounds<Pixels>, window: &mut Window, cx: &mut App) -> AnyElement {
        let room = self.room(bounds);
        let line = tokens(cx).line;
        let share = self.split.read(cx).shares.of(room.direction);
        let first = px(room.first(share));
        let handle = self.split.update(cx, |split, cx| {
            split.handle(&self.id, &self.label, room, window, cx)
        });
        let pane = || {
            div()
                .flex()
                .flex_col()
                .min_w_0()
                .min_h_0()
                .overflow_hidden()
        };
        let panes = div().relative().flex().size_full();
        match room.direction {
            SplitDirection::SideBySide => panes
                .flex_row()
                .child(pane().flex_none().h_full().w(first).child(self.first))
                .child(
                    pane()
                        .flex_1()
                        .h_full()
                        .border_l_1()
                        .border_color(line)
                        .child(self.second),
                ),
            SplitDirection::Stacked => panes
                .flex_col()
                .child(pane().flex_none().w_full().h(first).child(self.first))
                .child(
                    pane()
                        .flex_1()
                        .w_full()
                        .border_t_1()
                        .border_color(line)
                        .child(self.second),
                ),
        }
        .child(handle)
        .into_any_element()
    }
}

impl RenderOnce for SplitPanes {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        canvas(
            move |bounds, window, cx| {
                let mut panes = self.panes(bounds, window, cx);
                panes.prepaint_as_root(bounds.origin, bounds.size.map(Into::into), window, cx);
                panes
            },
            |_, mut panes, window, cx| panes.paint(window, cx),
        )
        .flex_1()
        .w_full()
        .h(relative(1.))
        .min_w_0()
        .min_h_0()
    }
}
