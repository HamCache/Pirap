use std::path::PathBuf;

use gpui_kit::{
    AnyWindowHandle, App, AppContext as _, Bounds, Entity, Pixels, Result, Task, TitlebarOptions,
    WindowBackgroundAppearance, WindowBounds, WindowOptions, point, px, size,
};
use pirap_domain::{Settings, WindowPlace, WorkspaceRoot};
use pirap_icons::Assets;

use crate::actions::{Hide, HideOthers, Quit, ShowAll, bind_keys};
use crate::desk::{Backend, Desk};

pub const FULL: (f32, f32) = (1280., 800.);
pub const CHOOSER: (f32, f32) = (980., 650.);
pub const SMALLEST: (f32, f32) = (900., 624.);

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Launch {
    pub workspace: Option<PathBuf>,
    pub is_background: bool,
    pub is_hidden: bool,
    pub wants_less_motion: bool,
}

pub fn prepare(cx: &mut App) {
    gpui_kit::init(cx);
    bind_keys(cx);
    cx.on_action(|_: &Quit, cx| cx.quit());
    cx.on_action(|_: &Hide, cx| cx.hide());
    cx.on_action(|_: &HideOthers, cx| cx.hide_other_apps());
    cx.on_action(|_: &ShowAll, cx| cx.unhide_other_apps());
}

fn saved_bounds(settings: &Settings, cx: &App) -> Option<Bounds<Pixels>> {
    let place = settings.window?;
    let saved = Bounds::new(
        point(px(place.x as f32), px(place.y as f32)),
        size(px(place.width as f32), px(place.height as f32)),
    );
    let grip = Bounds::new(saved.origin, size(saved.size.width, px(40.)));
    let displays = cx.displays();
    let mut screens = displays.iter().map(|display| display.bounds());
    let screen = screens.find(|screen| {
        let seen = screen.intersect(&grip);
        seen.size.width >= px(120.) && seen.size.height >= px(20.)
    })?;
    Some(at_least_the_smallest(saved, screen))
}

fn at_least_the_smallest(saved: Bounds<Pixels>, screen: Bounds<Pixels>) -> Bounds<Pixels> {
    let (width, height) = SMALLEST;
    let mut bounds = saved;
    bounds.size = saved.size.max(&size(px(width), px(height)));
    let was_whole = saved.bottom() <= screen.bottom();
    if was_whole && bounds.bottom() > screen.bottom() {
        bounds.origin.y = (screen.bottom() - bounds.size.height).max(screen.top());
    }
    bounds
}

fn place(bounds: Bounds<Pixels>) -> WindowPlace {
    WindowPlace {
        x: f32::from(bounds.origin.x).round() as i32,
        y: f32::from(bounds.origin.y).round() as i32,
        width: f32::from(bounds.size.width).round() as u32,
        height: f32::from(bounds.size.height).round() as u32,
    }
}

pub fn open(
    backend: Backend,
    launch: &Launch,
    cx: &mut App,
) -> Task<Result<(AnyWindowHandle, Entity<Desk>)>> {
    let folder = launch.workspace.clone();
    let settings = backend.app.settings().current();
    let (width, height) = if folder.is_some() { FULL } else { CHOOSER };
    let room = Bounds::centered(None, size(px(FULL.0), px(FULL.1)), cx);
    let bounds = saved_bounds(&settings, cx)
        .unwrap_or_else(|| Bounds::new(room.origin, size(px(width), px(height))));
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        window_min_size: Some(size(px(SMALLEST.0), px(SMALLEST.1))),
        titlebar: Some(TitlebarOptions {
            title: Some("Pirap".into()),
            appears_transparent: true,
            traffic_light_position: Some(point(px(20.), px(19.))),
        }),
        window_background: WindowBackgroundAppearance::Blurred,
        app_owns_titlebar_drag: true,
        focus: !launch.is_background,
        show: !launch.is_hidden,
        ..WindowOptions::default()
    };
    gpui_kit::open_window(options, cx, move |window, cx| {
        let desk = cx.new(|cx| {
            let mut desk = Desk::new(backend, window, cx);
            cx.observe_window_bounds(window, |desk: &mut Desk, window, cx| {
                if let WindowBounds::Windowed(bounds) = window.window_bounds() {
                    desk.remember_window(place(bounds), window, cx);
                }
            })
            .detach();
            if let Some(Ok(root)) = folder.map(WorkspaceRoot::new) {
                desk.open(root, window, cx);
            }
            desk
        });
        let saved = desk.clone();
        cx.on_app_quit(move |cx| {
            saved.update(cx, |desk, cx| desk.finish(cx));
            async {}
        })
        .detach();
        desk
    })
}

pub fn run(backend: Backend, launch: Launch) {
    gpui_kit::application()
        .with_assets(Assets)
        .run(move |cx: &mut App| {
            prepare(cx);
            cx.set_reduce_motion(launch.wants_less_motion);
            cx.on_window_closed(|cx, _| {
                if cx.windows().is_empty() {
                    cx.quit();
                }
            })
            .detach();
            let opening = open(backend, &launch, cx);
            cx.spawn(async move |cx| {
                if let Err(error) = opening.await {
                    eprintln!("Pirap could not open its window: {error}");
                    cx.update(|cx| cx.quit());
                }
            })
            .detach();
            if !launch.is_background {
                cx.activate(true);
            }
        });
}
