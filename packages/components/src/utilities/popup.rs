use gpui_kit::prelude::*;
use gpui_kit::{
    Anchor, App, Bounds, IntoElement, MouseDownEvent, Pixels, Window, actions, anchored, deferred,
    div, point, px,
};

actions!(pirap, [LeavePopup]);

pub const POPUP_CONTEXT: &str = "PirapPopup";
const POPUP_LAYER: usize = 2;
const GAP: f32 = 6.;
const MARGIN: f32 = 8.;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PopupSide {
    Left,
    Right,
}

pub fn popup(
    trigger: Bounds<Pixels>,
    side: PopupSide,
    content: impl IntoElement,
    on_dismiss: impl Fn(&mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let (corner, place) = match side {
        PopupSide::Left => (Anchor::TopLeft, trigger.bottom_left()),
        PopupSide::Right => (Anchor::TopRight, trigger.bottom_right()),
    };
    deferred(
        anchored()
            .anchor(corner)
            .position(place + point(px(0.), px(GAP)))
            .snap_to_window_with_margin(px(MARGIN))
            .child(
                div()
                    .occlude()
                    .on_mouse_down_out(move |event: &MouseDownEvent, window, cx| {
                        if !trigger.contains(&event.position) {
                            on_dismiss(window, cx);
                        }
                    })
                    .child(content),
            ),
    )
    .with_priority(POPUP_LAYER)
}
