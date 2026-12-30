mod common;

use common::{Fakes, Opened, open};
use gpui_kit::test::{TestEventExt as _, TestWindowExt as _};
use gpui_kit::{MouseButton, Pixels, Point, point, px};
use pirap_application::ports::AppStore as _;
use pirap_domain::{Settings, SidebarWidth};
use pirap_ui::model::{Command, Menu};

fn width(app: &mut Opened<'_>) -> u32 {
    let handle = app.find("sidebar-width").bounds();
    let edge = handle.origin.x + handle.size.width / 2.;
    (f32::from(edge) - 84.).round() as u32
}

fn grip(app: &mut Opened<'_>) -> Point<Pixels> {
    app.find("sidebar-width").bounds().center()
}

fn drag(app: &mut Opened<'_>, by: f32) {
    let start = grip(app);
    app.cx.update(|window, cx| {
        window.pointer_down(start, MouseButton::Left, cx);
        for step in 1..=4 {
            let at = start + point(px(by * step as f32 / 4.), px(0.));
            window.pointer_move(at, Some(MouseButton::Left), cx);
        }
    });
    app.settle();
}

fn drop_at(app: &mut Opened<'_>, start: Point<Pixels>, by: f32) {
    app.cx.update(|window, cx| {
        window.pointer_up(start + point(px(by), px(0.)), MouseButton::Left, cx);
    });
    app.settle();
}

fn saved(fakes: &Fakes) -> u16 {
    fakes
        .app
        .load_settings()
        .expect("the memory store always loads")
        .sidebar_width
        .pixels()
}

#[gpui_kit::test]
fn dragging_changes_the_width_and_saves_on_release(cx: &mut gpui_kit::TestAppContext) {
    let fakes = Fakes::default();
    let mut app = open(&fakes, Settings::default(), cx);
    app.show("env-list");
    assert_eq!(width(&mut app), 238);
    let start = grip(&mut app);
    drag(&mut app, 60.);
    assert_eq!(width(&mut app), 298);
    assert_eq!(saved(&fakes), 238);
    drop_at(&mut app, start, 60.);
    assert_eq!(width(&mut app), 298);
    assert_eq!(saved(&fakes), 298);

    app.cx.update(|window, cx| {
        window.pointer_move(start, None, cx);
    });
    app.settle();
    assert_eq!(width(&mut app), 298);
}

#[gpui_kit::test]
fn the_width_never_leaves_its_bounds(cx: &mut gpui_kit::TestAppContext) {
    let fakes = Fakes::default();
    let mut app = open(&fakes, Settings::default(), cx);
    app.show("env-list");
    for (by, wanted) in [(900., 420), (-900., 180)] {
        let start = grip(&mut app);
        drag(&mut app, by);
        assert_eq!(width(&mut app), wanted);
        drop_at(&mut app, start, by);
        assert_eq!(u32::from(saved(&fakes)), wanted);
    }
}

#[gpui_kit::test]
fn the_keyboard_and_a_double_click_work_too(cx: &mut gpui_kit::TestAppContext) {
    let fakes = Fakes::default();
    let mut app = open(&fakes, Settings::default(), cx);
    app.show("env-list");
    app.click("sidebar-width");
    assert!(app.is_focused("sidebar-width"));
    app.press("right");
    app.press("right");
    app.press("left");
    assert_eq!((width(&mut app), saved(&fakes)), (248, 248));
    assert_eq!(app.find("sidebar-width").numeric_value(), Some(248.));
    app.press("end");
    app.press("right");
    assert_eq!((width(&mut app), saved(&fakes)), (420, 420));
    app.press("home");
    app.press("left");
    assert_eq!((width(&mut app), saved(&fakes)), (180, 180));
    app.cx
        .update(|window, cx| window.double_click("sidebar-width", cx));
    app.settle();
    assert_eq!((width(&mut app), saved(&fakes)), (238, 238));
}

#[gpui_kit::test]
fn every_menu_and_every_workspace_shares_one_width(cx: &mut gpui_kit::TestAppContext) {
    let fakes = Fakes::default();
    let second = fakes.add_workspace("/work/second");
    let mut app = open(&fakes, Settings::default(), cx);
    app.show("env-list");
    let start = grip(&mut app);
    drag(&mut app, 37.);
    drop_at(&mut app, start, 37.);
    for menu in Menu::ALL {
        app.click(("menu", menu as usize));
        assert_eq!(app.menu(), menu);
        assert_eq!(width(&mut app), 275, "{menu:?}");
    }
    let outbox = app.shell.read_with(app.cx, |shell, _| shell.outbox.clone());
    app.cx
        .update(|_, cx| outbox.send(Command::OpenWorkspace(second), cx));
    app.settle();
    assert_eq!(app.label("workspace"), "Workspace: second");
    assert_eq!(width(&mut app), 275);
    app.close();

    let kept = fakes
        .app
        .load_settings()
        .expect("the memory store always loads");
    let mut again = open(&fakes, kept, cx);
    again.show("env-list");
    assert_eq!(width(&mut again), 275);
}

#[gpui_kit::test]
fn quitting_in_the_middle_of_a_save_keeps_the_last_width(cx: &mut gpui_kit::TestAppContext) {
    let fakes = Fakes::default();
    let mut app = open(&fakes, Settings::default(), cx);
    app.show("env-list");
    let outbox = app.shell.read_with(app.cx, |shell, _| shell.outbox.clone());
    let desk = app.desk.clone();
    app.cx.update(|_, cx| {
        for width in [200, 300, 311] {
            outbox.send(Command::ResizeSidebar(SidebarWidth::clamped(width)), cx);
        }
    });
    desk.update(app.cx, |desk, _| desk.finish_saving());
    assert_eq!(saved(&fakes), 311);
    app.settle();
    assert_eq!(saved(&fakes), 311);
}
