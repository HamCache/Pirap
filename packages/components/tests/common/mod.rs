#![allow(dead_code)]

use gpui_kit::prelude::*;
use gpui_kit::test::{TestEventExt as _, TestWindowExt as _};
use gpui_kit::{
    Bounds, Context, ElementId, Entity, MouseButton, Pixels, Point, TestAppContext,
    VisualTestContext, Window, WindowBounds, WindowOptions, point, px, size,
};
use pirap_domain::Theme;
use pirap_themes::{Scheme, wear};

pub struct Page<'a, V> {
    pub view: Entity<V>,
    pub cx: &'a mut VisualTestContext,
}

pub fn open<V: Render>(
    cx: &mut TestAppContext,
    (width, height): (f32, f32),
    build: impl FnOnce(&mut Window, &mut Context<V>) -> V + 'static,
) -> Page<'_, V> {
    cx.update(gpui_kit::init);
    cx.update(|cx| wear(Scheme::Light, Theme::Light, cx));
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::new(
            Point::default(),
            size(px(width), px(height)),
        ))),
        ..WindowOptions::default()
    };
    let opening = cx.update(|cx| {
        gpui_kit::open_window(options, cx, |window, cx| cx.new(|cx| build(window, cx)))
    });
    cx.run_until_parked();
    let opened = cx.foreground_executor().block_test(opening);
    let (window, view) = opened.expect("a test window opens");
    let cx = VisualTestContext::from_window(window, cx).into_mut();
    cx.update(|window, _| window.activate_window());
    let mut page = Page { view, cx };
    page.settle();
    page
}

impl<V: 'static> Page<'_, V> {
    pub fn settle(&mut self) {
        self.cx.run_until_parked();
        self.cx.update(|window, cx| window.render_frame(cx));
        self.cx.run_until_parked();
    }

    pub fn click(&mut self, id: impl Into<ElementId>) {
        self.cx.update(|window, cx| window.click(id, cx));
        self.settle();
    }

    pub fn press(&mut self, key: &str) {
        self.cx.update(|window, cx| window.press(key, cx));
        self.settle();
    }

    pub fn write(&mut self, text: &str) {
        self.cx.update(|window, cx| window.input(text, cx));
        self.settle();
    }

    pub fn point_at(&mut self, place: Point<Pixels>) {
        self.cx
            .update(|window, cx| window.pointer_move(place, None::<MouseButton>, cx));
        self.settle();
    }

    pub fn drag(&mut self, from: Point<Pixels>, to: Point<Pixels>) {
        self.cx.update(|window, cx| window.drag(from, to, cx));
        self.settle();
    }

    pub fn bounds(&mut self, id: impl Into<ElementId>) -> Bounds<Pixels> {
        self.cx.update(|window, _| window.find(id).bounds())
    }

    pub fn is_shown(&mut self, id: impl Into<ElementId>) -> bool {
        self.cx
            .update(|window, _| window.try_find(id).is_some_and(|element| element.visible()))
    }

    pub fn wear(&mut self, scheme: Scheme) {
        let theme = match scheme {
            Scheme::Light => Theme::Light,
            Scheme::Dark => Theme::Dark,
        };
        self.cx.update(|_, cx| wear(scheme, theme, cx));
        self.settle();
    }

    pub fn change<R>(
        &mut self,
        change: impl FnOnce(&mut V, &mut Window, &mut Context<V>) -> R,
    ) -> R {
        let view = self.view.clone();
        let changed = self
            .cx
            .update(|window, cx| view.update(cx, |view, cx| change(view, window, cx)));
        self.settle();
        changed
    }
}

pub fn middle(bounds: Bounds<Pixels>) -> Point<Pixels> {
    point(
        bounds.origin.x + bounds.size.width / 2.,
        bounds.origin.y + bounds.size.height / 2.,
    )
}
