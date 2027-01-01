use gpui_kit::base::TestSupportExt as _;
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Div, FocusHandle, KeyDownEvent, Pixels, ScrollHandle, Stateful,
    UniformListScrollHandle, Window, point, px,
};

use crate::focus_ring;

const SIDEWAYS: f32 = 40.;

pub trait Scrolled: Clone + 'static {
    fn handle(&self) -> ScrollHandle;
}

impl Scrolled for ScrollHandle {
    fn handle(&self) -> ScrollHandle {
        self.clone()
    }
}

impl Scrolled for UniformListScrollHandle {
    fn handle(&self) -> ScrollHandle {
        self.0.borrow().base_handle.clone()
    }
}

pub struct KeyScroll {
    focus: FocusHandle,
    row: Pixels,
}

impl KeyScroll {
    pub fn new(row: f32, cx: &mut App) -> Self {
        Self {
            focus: cx.focus_handle().tab_stop(true),
            row: px(row),
        }
    }

    pub fn around<L: Scrolled>(
        &self,
        frame: Stateful<Div>,
        list: &L,
        content: AnyElement,
        window: &Window,
        cx: &App,
    ) -> impl IntoElement + use<L> {
        let (list, row) = (list.clone(), self.row);
        frame
            .test_support()
            .relative()
            .track_focus(&self.focus)
            .on_key_down(move |event, window, cx| {
                if scroll(&list.handle(), row, event) {
                    cx.stop_propagation();
                    window.refresh();
                }
            })
            .child(content)
            .children(focus_ring(&self.focus, 0., -2., window, cx))
    }
}

fn scroll(list: &ScrollHandle, row: Pixels, event: &KeyDownEvent) -> bool {
    let held = event.keystroke.modifiers;
    if held.platform || held.control || held.alt {
        return false;
    }
    let (now, most) = (list.offset(), list.max_offset());
    let page = (list.bounds().size.height - row).max(row);
    let (x, y) = match event.keystroke.key.as_str() {
        "down" => (now.x, now.y - row),
        "up" => (now.x, now.y + row),
        "pagedown" => (now.x, now.y - page),
        "pageup" => (now.x, now.y + page),
        "home" => (now.x, px(0.)),
        "end" => (now.x, -most.y),
        "right" => (now.x - px(SIDEWAYS), now.y),
        "left" => (now.x + px(SIDEWAYS), now.y),
        _ => return false,
    };
    list.set_offset(point(x.clamp(-most.x, px(0.)), y.clamp(-most.y, px(0.))));
    true
}
