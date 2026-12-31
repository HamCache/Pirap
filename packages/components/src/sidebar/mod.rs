use gpui_kit::base::TestSupportExt as _;
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, ClickEvent, Context, CursorStyle, Div, ElementId, EventEmitter, FocusHandle,
    FontWeight, KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent,
    Orientation, Pixels, Role, SharedString, Window, canvas, div, linear_color_stop,
    linear_gradient, px,
};
use pirap_domain::SidebarWidth;
use pirap_icons::Icon;
use pirap_text::Msg;
use pirap_themes::tokens;

use crate::{Named as _, Press, words};

const ARROW_STEP: i32 = 10;
const HANDLE_WIDTH: f32 = 11.;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SidebarEvent {
    Resized(SidebarWidth),
    Hidden(bool),
}

#[derive(Debug, Clone, Copy)]
struct Drag {
    from_x: Pixels,
    from_width: SidebarWidth,
}

pub struct Sidebar {
    width: SidebarWidth,
    is_hidden: bool,
    drag: Option<Drag>,
    handle: FocusHandle,
}

impl EventEmitter<SidebarEvent> for Sidebar {}

fn moved(width: SidebarWidth, by: i32) -> SidebarWidth {
    let pixels = i32::from(width.pixels()) + by;
    SidebarWidth::clamped(u16::try_from(pixels.max(0)).unwrap_or(u16::MAX))
}

impl Sidebar {
    pub fn new(width: SidebarWidth, is_hidden: bool, cx: &mut Context<Self>) -> Self {
        Self {
            width,
            is_hidden,
            drag: None,
            handle: cx.focus_handle().tab_stop(true),
        }
    }

    pub fn width(&self) -> SidebarWidth {
        self.width
    }

    pub fn set_width(&mut self, width: SidebarWidth, cx: &mut Context<Self>) {
        if self.drag.is_none() && self.width != width {
            self.width = width;
            cx.notify();
        }
    }

    pub fn is_hidden(&self) -> bool {
        self.is_hidden
    }

    pub fn set_hidden(&mut self, is_hidden: bool, cx: &mut Context<Self>) {
        if self.is_hidden != is_hidden {
            self.is_hidden = is_hidden;
            self.drag = None;
            cx.notify();
        }
    }

    pub fn toggle(&mut self, cx: &mut Context<Self>) {
        self.set_hidden(!self.is_hidden, cx);
        cx.emit(SidebarEvent::Hidden(self.is_hidden));
    }

    fn choose(&mut self, width: SidebarWidth, cx: &mut Context<Self>) {
        if self.width != width {
            self.width = width;
            cx.emit(SidebarEvent::Resized(width));
        }
        cx.notify();
    }

    fn drag_to(&mut self, x: Pixels, cx: &mut Context<Self>) {
        let Some(drag) = self.drag else { return };
        let by = f32::from(x - drag.from_x).round() as i32;
        let width = moved(drag.from_width, by);
        if self.width != width {
            self.width = width;
            cx.notify();
        }
    }

    fn release(&mut self, cx: &mut Context<Self>) {
        let Some(drag) = self.drag.take() else { return };
        if self.width != drag.from_width {
            cx.emit(SidebarEvent::Resized(self.width));
        }
        cx.notify();
    }

    fn on_key(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let width = match event.keystroke.key.as_str() {
            "left" => moved(self.width, -ARROW_STEP),
            "right" => moved(self.width, ARROW_STEP),
            "home" => SidebarWidth::MIN,
            "end" => SidebarWidth::MAX,
            _ => return,
        };
        self.choose(width, cx);
        cx.stop_propagation();
    }

    fn on_press(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        window.prevent_default();
        self.handle.focus(window, cx);
        if event.click_count == 2 {
            self.drag = None;
            self.choose(SidebarWidth::DEFAULT, cx);
            return;
        }
        self.drag = Some(Drag {
            from_x: event.position.x,
            from_width: self.width,
        });
        cx.notify();
    }

    pub fn handle(&self, left: f32, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = tokens(cx);
        let is_marked = self.drag.is_some()
            || self.handle.is_focused(window) && window.last_input_was_keyboard();
        let sidebar = cx.entity();
        let is_dragging = self.drag.is_some();
        let follow = canvas(
            |_, _, _| {},
            move |_, (), window, _| {
                if !is_dragging {
                    return;
                }
                let moving = sidebar.clone();
                window.on_mouse_event(move |event: &MouseMoveEvent, _, _, cx| {
                    moving.update(cx, |sidebar, cx| {
                        if event.pressed_button == Some(MouseButton::Left) {
                            sidebar.drag_to(event.position.x, cx);
                        } else {
                            sidebar.release(cx);
                        }
                    });
                });
                window.on_mouse_event(move |event: &MouseUpEvent, _, _, cx| {
                    sidebar.update(cx, |sidebar, cx| {
                        sidebar.drag_to(event.position.x, cx);
                        sidebar.release(cx);
                    });
                });
            },
        );
        let label = Msg::SidebarWidth.text(cx);
        div()
            .id("sidebar-width")
            .test_support()
            .role(Role::Splitter)
            .named(label)
            .aria_orientation(Orientation::Vertical)
            .aria_numeric_value(self.width.pixels().into())
            .aria_min_numeric_value(SidebarWidth::MIN.pixels().into())
            .aria_max_numeric_value(SidebarWidth::MAX.pixels().into())
            .track_focus(&self.handle)
            .group("sidebar-width")
            .absolute()
            .top_0()
            .bottom_0()
            .left(px(left + f32::from(self.width.pixels()) - HANDLE_WIDTH / 2.))
            .w(px(HANDLE_WIDTH))
            .cursor(CursorStyle::ResizeLeftRight)
            .occlude()
            .on_mouse_down(MouseButton::Left, cx.listener(Self::on_press))
            .on_key_down(cx.listener(Self::on_key))
            .child(
                div()
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .left(px(4.))
                    .w(px(3.))
                    .rounded(px(3.))
                    .group_hover("sidebar-width", |style| style.bg(tokens.accent))
                    .when(is_marked, |line| line.bg(tokens.accent)),
            )
            .child(follow.size_0())
    }
}

pub fn heading(text: impl Into<SharedString>, is_first: bool, cx: &App) -> Div {
    let tokens = tokens(cx);
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(8.))
        .mx(px(8.))
        .mt(px(if is_first { 4. } else { 18. }))
        .mb(px(5.))
        .text_size(px(11.5))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(tokens.muted)
        .child(words(text).whitespace_nowrap())
        .child(div().flex_1().h(px(1.)).bg(tokens.line))
}

type OnClick = Box<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

#[derive(IntoElement)]
pub struct SideRow {
    id: ElementId,
    name: SharedString,
    icon: Option<Icon>,
    leading: Option<AnyElement>,
    trailing: Option<AnyElement>,
    spoken: Option<SharedString>,
    is_current: bool,
    indent: f32,
    branch: Option<(usize, Option<bool>)>,
    on_click: OnClick,
}

impl SideRow {
    pub fn new(
        id: impl Into<ElementId>,
        name: impl Into<SharedString>,
        is_current: bool,
        on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            icon: None,
            leading: None,
            trailing: None,
            spoken: None,
            is_current,
            indent: 0.,
            branch: None,
            on_click: Box::new(on_click),
        }
    }

    pub fn in_a_tree(mut self, depth: usize, indent: f32, is_open: Option<bool>) -> Self {
        self.indent = indent;
        self.branch = Some((depth + 1, is_open));
        self
    }

    pub fn icon(mut self, icon: Icon) -> Self {
        self.icon = Some(icon);
        self
    }

    pub fn spoken(mut self, spoken: impl Into<SharedString>) -> Self {
        self.spoken = Some(spoken.into());
        self
    }

    pub fn leading(mut self, leading: impl IntoElement) -> Self {
        self.leading = Some(leading.into_any_element());
        self
    }

    pub fn trailing(mut self, trailing: impl IntoElement) -> Self {
        self.trailing = Some(trailing.into_any_element());
        self
    }
}

impl RenderOnce for SideRow {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let tokens = tokens(cx);
        let (from, to) = tokens.current;
        let icon_ink = if self.is_current {
            tokens.accent
        } else {
            tokens.muted
        };
        Press::new(self.id, self.spoken.unwrap_or_else(|| self.name.clone()))
            .map(|row| match self.branch {
                Some((level, is_open)) => row
                    .role(Role::TreeItem)
                    .aria_level(level)
                    .when_some(is_open, Press::aria_expanded),
                None => row.role(Role::ListItem),
            })
            .aria_selected(self.is_current)
            .radius(7.)
            .ring_inside()
            .w_full()
            .min_h(px(30.))
            .px(px(8.))
            .pl(px(8. + self.indent))
            .py(px(3.))
            .gap(px(8.))
            .justify_start()
            .overflow_hidden()
            .text_color(tokens.ink)
            .when(!self.is_current, |row| {
                row.hover(|style| style.bg(tokens.hover))
            })
            .when(self.is_current, |row| {
                row.font_weight(FontWeight::SEMIBOLD)
                    .bg(linear_gradient(
                        100.,
                        linear_color_stop(from, 0.),
                        linear_color_stop(to, 1.),
                    ))
                    .child(
                        div()
                            .absolute()
                            .inset_0()
                            .rounded(px(7.))
                            .border_l(px(3.))
                            .border_color(tokens.accent),
                    )
            })
            .on_click(self.on_click)
            .children(self.leading)
            .children(self.icon.map(|icon| icon.sized(16.).text_color(icon_ink)))
            .child(words(self.name).flex_1().min_w_0().truncate())
            .children(self.trailing)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_width_stays_inside_its_bounds() {
        assert_eq!(moved(SidebarWidth::DEFAULT, 10).pixels(), 248);
        assert_eq!(moved(SidebarWidth::DEFAULT, -1000), SidebarWidth::MIN);
        assert_eq!(moved(SidebarWidth::DEFAULT, 100_000), SidebarWidth::MAX);
    }
}
