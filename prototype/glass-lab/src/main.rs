use std::borrow::Cow;
use std::process::exit;
use std::time::{Duration, Instant};

use anyhow::{Context as _, Result, bail};
use gpui_kit::prelude::*;
use gpui_kit::profiler::{FrameTimingCollector, set_trace_enabled};
use gpui_kit::{
    AnyWindowHandle, App, AssetSource, AsyncApp, Bounds, Entity, Modifiers, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, PlatformInput, SharedString, TitlebarOptions,
    Window, WindowBounds, WindowOptions, div, linear_color_stop, linear_gradient, point, px, rgb,
    size,
};
use jellyflow::ViewDelta;
use objc2::MainThreadMarker;
use objc2_app_kit::{
    NSApplication, NSApplicationActivationPolicy, NSFloatingWindowLevel,
    NSWindowCollectionBehavior, NSWindowOcclusionState,
};

use glass_lab::bench::{Report, Samples};
use glass_lab::glass::Material;
use glass_lab::lab::{Lab, LabIcons, Page, first_row, scroll_list};
use glass_lab::probe::{self, Trap};
use glass_lab::tokens::Scheme;
use glass_lab::visualizer::{self, Isolation};

const CYCLE: f32 = 3.;
const TRAVEL_CHECKS: u32 = 20;
const ROWS_PER_SECOND_NEEDED: f32 = 50.;
const SIDE_GRAB: f32 = 0.35;
const WARM_UP: Duration = Duration::from_millis(1_500);
const PROBE_LIMIT: Duration = Duration::from_secs(12);
const AFTER_DONE: Duration = Duration::from_millis(1_800);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mode {
    Show,
    BenchList(Duration),
    BenchCanvas(Duration),
    ProbeWebview,
}

#[derive(Debug, Clone, Copy)]
struct Options {
    mode: Mode,
    scheme: Scheme,
    material: Material,
    page: Page,
    backdrop: bool,
    background: bool,
    visualize: bool,
}

impl Options {
    fn parse(mut args: impl Iterator<Item = String>) -> Result<Self> {
        let mut options = Self {
            mode: Mode::Show,
            scheme: Scheme::Dark,
            material: Material::Blur,
            page: Page::Request,
            backdrop: false,
            background: false,
            visualize: false,
        };
        while let Some(arg) = args.next() {
            let mut value =
                |name: &str| args.next().with_context(|| format!("{name} needs a value"));
            match arg.as_str() {
                "--bench" => options.mode = Mode::BenchList(seconds(&value("--bench")?)?),
                "--bench-canvas" => {
                    options.mode = Mode::BenchCanvas(seconds(&value("--bench-canvas")?)?);
                    options.page = Page::Flows;
                }
                "--probe-webview" => options.mode = Mode::ProbeWebview,
                "--theme" => {
                    options.scheme = match value("--theme")?.as_str() {
                        "light" => Scheme::Light,
                        "dark" => Scheme::Dark,
                        other => bail!("--theme is light or dark, not {other}"),
                    }
                }
                "--glass" => {
                    options.material = match value("--glass")?.as_str() {
                        "blur" => Material::Blur,
                        "liquid" => Material::Liquid,
                        other => bail!("--glass is blur or liquid, not {other}"),
                    }
                }
                "--page" => {
                    options.page = match value("--page")?.as_str() {
                        "request" => Page::Request,
                        "flows" => Page::Flows,
                        other => bail!("--page is request or flows, not {other}"),
                    }
                }
                "--backdrop" => options.backdrop = true,
                "--background" => options.background = true,
                "--visualize" => options.visualize = true,
                other => bail!("unknown option {other}"),
            }
        }
        Ok(options)
    }
}

fn seconds(text: &str) -> Result<Duration> {
    let seconds: u64 = text
        .parse()
        .with_context(|| format!("{text} is not a whole number of seconds"))?;
    anyhow::ensure!((1..=600).contains(&seconds), "use 1 to 600 seconds");
    Ok(Duration::from_secs(seconds))
}

struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        match LabIcons.load(path)? {
            Some(icon) => Ok(Some(icon)),
            None => gpui_kit::assets::Assets.load(path),
        }
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        let mut paths = gpui_kit::assets::Assets.list(path)?;
        paths.extend(LabIcons.list(path)?);
        Ok(paths)
    }
}

struct Backdrop;

impl Render for Backdrop {
    fn render(&mut self, _: &mut Window, _: &mut gpui_kit::Context<Self>) -> impl IntoElement {
        let stripes = (0..16).map(|index| {
            div().flex_1().bg(if index % 2 == 0 {
                rgb(0xff8a3d)
            } else {
                rgb(0x12b886)
            })
        });
        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(linear_gradient(
                120.,
                linear_color_stop(rgb(0xffd43b), 0.),
                linear_color_stop(rgb(0xe64980), 1.),
            ))
            .p(px(60.))
            .gap(px(24.))
            .children(stripes)
    }
}

fn window_options(
    origin: gpui_kit::Point<gpui_kit::Pixels>,
    extent: gpui_kit::Size<gpui_kit::Pixels>,
    cx: &App,
) -> WindowOptions {
    let area = cx
        .primary_display()
        .map_or(Bounds::new(point(px(0.), px(0.)), extent), |display| {
            display.bounds()
        });
    let extent = size(
        extent.width.min(area.size.width - origin.x),
        extent.height.min(area.size.height - origin.y),
    );
    WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::new(
            area.origin + origin,
            extent,
        ))),
        titlebar: Some(TitlebarOptions {
            title: Some("Pirap glass lab".into()),
            appears_transparent: true,
            traffic_light_position: Some(point(px(20.), px(19.))),
        }),
        focus: false,
        inactive_frame_interval: None,
        ..WindowOptions::default()
    }
}

fn main() {
    let options = match Options::parse(std::env::args().skip(1)) {
        Ok(options) => options,
        Err(error) => {
            eprintln!("glass-lab: {error:#}");
            exit(64);
        }
    };
    gpui_kit::application().with_assets(Assets).run(move |cx| {
        gpui_kit::init(cx);
        cx.on_window_closed(move |cx, _| {
            if options.mode == Mode::Show {
                cx.quit();
            } else {
                println!("Result: Fail, because a window closed before the check finished");
                exit(2);
            }
        })
        .detach();
        cx.on_app_quit(move |_| async move {
            if options.mode != Mode::Show {
                println!("Result: Fail, because the app quit before the check finished");
                exit(2);
            }
        })
        .detach();
        cx.spawn(async move |cx| match run(options, cx).await {
            Ok(Some(code)) => exit(code),
            Ok(None) => {}
            Err(error) => {
                eprintln!("glass-lab: {error:#}");
                exit(70);
            }
        })
        .detach();
    });
}

async fn run(options: Options, cx: &mut AsyncApp) -> Result<Option<i32>> {
    if options.backdrop {
        cx.update(|cx| {
            let place = window_options(point(px(20.), px(40.)), size(px(1_440.), px(900.)), cx);
            gpui_kit::open_window(place, cx, |_, cx| cx.new(|_| Backdrop))
        })
        .await?;
    }
    let (window, lab) = cx
        .update(|cx| {
            let place = window_options(point(px(90.), px(70.)), size(px(1_280.), px(800.)), cx);
            gpui_kit::open_window(place, cx, move |window, cx| {
                cx.new(|cx| Lab::new(options.scheme, options.material, options.page, window, cx))
            })
        })
        .await?;
    if options.mode == Mode::Show && !options.background {
        cx.update_window(window, |_, window, cx| {
            window.activate_window();
            cx.activate(true);
        })?;
    }
    if cx.update(|cx| lab.read(cx).material) != options.material {
        bail!("this Mac did not give the glass that was asked for");
    }
    if options.mode != Mode::Show {
        cx.update(|_| raise_without_focus());
        wait_until_on_screen(cx).await?;
    }
    match options.mode {
        Mode::Show => {
            if options.visualize {
                show(&lab, window, visualizer::SAMPLE, Isolation::Sealed, cx)?;
            }
            Ok(None)
        }
        Mode::BenchList(length) => bench(&lab, window, length, drive_list, cx).await.map(Some),
        Mode::BenchCanvas(length) => bench(&lab, window, length, drive_canvas, cx)
            .await
            .map(Some),
        Mode::ProbeWebview => probe_webview(&lab, window, cx).await.map(Some),
    }
}

fn raise_without_focus() {
    let Some(main_thread) = MainThreadMarker::new() else {
        return;
    };
    let app = NSApplication::sharedApplication(main_thread);
    app.setActivationPolicy(NSApplicationActivationPolicy::Accessory);
    for window in app.windows() {
        window.setCollectionBehavior(
            NSWindowCollectionBehavior::CanJoinAllSpaces
                | NSWindowCollectionBehavior::FullScreenAuxiliary,
        );
        window.setLevel(NSFloatingWindowLevel);
        window.orderFrontRegardless();
    }
}

fn is_on_screen() -> bool {
    MainThreadMarker::new().is_some_and(|main_thread| {
        NSApplication::sharedApplication(main_thread)
            .windows()
            .iter()
            .any(|window| {
                window
                    .occlusionState()
                    .contains(NSWindowOcclusionState::Visible)
            })
    })
}

async fn wait_until_on_screen(cx: &mut AsyncApp) -> Result<()> {
    let started = Instant::now();
    while started.elapsed() < Duration::from_secs(5) {
        if cx.update(|_| is_on_screen()) {
            return Ok(());
        }
        cx.background_executor()
            .timer(Duration::from_millis(50))
            .await;
    }
    bail!("the window is not visible, so macOS draws no frame and nothing can be measured")
}

fn show(
    lab: &Entity<Lab>,
    window: AnyWindowHandle,
    html: &str,
    isolation: Isolation,
    cx: &mut AsyncApp,
) -> Result<()> {
    cx.update_window(window, |_, window, cx| {
        lab.update(cx, |lab, cx| {
            lab.show_visualizer(html, isolation, window, cx)
        });
    })
}

type Drive = fn(&Entity<Lab>, Duration, &mut Drag, &mut Window, &mut App);

#[derive(Debug, Default)]
struct Drag {
    from: Option<gpui_kit::Point<gpui_kit::Pixels>>,
    resting_zoom: Option<f32>,
}

fn each_frame(
    lab: Entity<Lab>,
    started: Instant,
    mut drag: Drag,
    drive: Drive,
    window: &mut Window,
) {
    window.on_next_frame(move |window, cx| {
        drive(&lab, started.elapsed(), &mut drag, window, cx);
        each_frame(lab, started, drag, drive, window);
    });
}

async fn bench(
    lab: &Entity<Lab>,
    window: AnyWindowHandle,
    length: Duration,
    drive: Drive,
    cx: &mut AsyncApp,
) -> Result<i32> {
    let needs_drag = cx.update(|cx| lab.read(cx).page) == Page::Flows;
    let before = cx.update(|cx| positions(lab, cx));
    let view = lab.clone();
    cx.update_window(window, move |_, window, _| {
        each_frame(view, Instant::now(), Drag::default(), drive, window);
    })?;
    cx.background_executor().timer(WARM_UP).await;
    set_trace_enabled(true);
    let mut collector = FrameTimingCollector::new();
    let mut row = cx.update(|cx| first_row(lab.read(cx)));
    let mut rows_travelled = 0.;
    for _ in 0..TRAVEL_CHECKS {
        cx.background_executor().timer(length / TRAVEL_CHECKS).await;
        let now = cx.update(|cx| first_row(lab.read(cx)));
        rows_travelled += (now - row).abs();
        row = now;
    }
    let samples = Samples::from_events(&collector.collect_unseen(), window.window_id());
    set_trace_enabled(false);
    let report = Report::new(&samples, length);
    let after = cx.update(|cx| positions(lab, cx));
    let moved = before
        .iter()
        .zip(&after)
        .filter(|(old, new)| old != new)
        .count();
    cx.update(|cx| {
        let lab = lab.read(cx);
        println!("measured: {:?} glass, {:?} theme", lab.material, lab.scheme);
    });
    println!("{report}");
    if !needs_drag {
        let needed = ROWS_PER_SECOND_NEEDED * length.as_secs_f32();
        println!("the list scrolled {rows_travelled:.0} rows (at least {needed:.0})");
        if rows_travelled < needed {
            println!("Result: Fail, because the list hardly scrolled");
            return Ok(1);
        }
    }
    if needs_drag {
        let visible = cx.update(|cx| lab.read(cx).canvas.read(cx).visible_node_ids().len());
        println!(
            "canvas by jellyflow-gpui-kit: {visible} of {} boxes in view, {moved} moved by dragging",
            before.len()
        );
        if moved == 0 {
            println!("Result: Fail, because no box moved and dragging was not measured");
            return Ok(1);
        }
    }
    println!("Result: {:?}", report.verdict);
    Ok(report.verdict.exit_code())
}

fn positions(lab: &Entity<Lab>, cx: &App) -> Vec<(f32, f32)> {
    let canvas = lab.read(cx).canvas.read(cx);
    let mut nodes: Vec<_> = canvas.source().read(cx).graph().nodes.values().collect();
    nodes.sort_by_key(|node| node.id);
    nodes.iter().map(|node| (node.pos.x, node.pos.y)).collect()
}

fn drive_list(lab: &Entity<Lab>, elapsed: Duration, _: &mut Drag, _: &mut Window, cx: &mut App) {
    let share = 0.5 - 0.5 * (elapsed.as_secs_f32() * 0.6).cos();
    lab.update(cx, |lab, cx| {
        scroll_list(lab, share);
        cx.notify();
    });
}

fn drive_canvas(
    lab: &Entity<Lab>,
    elapsed: Duration,
    drag: &mut Drag,
    window: &mut Window,
    cx: &mut App,
) {
    let canvas = lab.read(cx).canvas.clone();
    let phase = elapsed.as_secs_f32() % CYCLE;
    let resting_zoom = *drag.resting_zoom.get_or_insert_with(|| {
        canvas.update(cx, |canvas, cx| {
            canvas.fit_content_avoiding_panel(None, 24., None, window, cx);
            canvas.viewport().zoom
        })
    });
    if phase < 2. {
        if let Some(from) = drag.from.take() {
            release(from, window, cx);
        }
        canvas.update(cx, |canvas, cx| {
            if phase < 1. {
                let turn = phase * std::f32::consts::TAU;
                let delta = ViewDelta::new(9. * turn.cos(), 5. * turn.cos());
                canvas.pan_by(delta, None, window, cx);
            } else {
                let extent = canvas.viewport_size();
                let center = canvas.view_to_window(jellyflow::ViewPoint::new(
                    extent.width / 2.,
                    extent.height / 2.,
                ));
                let rise = ((phase - 1.) * std::f32::consts::PI).sin();
                let zoom = resting_zoom * (1. + 1.2 * rise.max(0.));
                canvas.zoom_at(center, zoom, None, window, cx);
            }
        });
        return;
    }
    if phase < 2.25 {
        return;
    }
    match drag.from {
        None => {
            let grabbed = canvas.read_with(cx, |canvas, cx| {
                let boxes = canvas.source().read(cx).graph();
                canvas
                    .visible_node_ids()
                    .into_iter()
                    .filter(|id| boxes.nodes.get(id).is_some_and(|node| !node.is_container))
                    .filter_map(|id| canvas.node_screen_bounds(id, cx))
                    .filter(|bounds| bounds.size.width > bounds.size.height * 3.8)
                    .map(|bounds| bounds.center() - point(bounds.size.width * SIDE_GRAB, px(0.)))
                    .find(|grip| {
                        let extent = canvas.viewport_size();
                        let local = canvas.window_to_view(*grip);
                        local.x > 40.
                            && local.y > 40.
                            && local.x < extent.width - 260.
                            && local.y < extent.height - 180.
                    })
            });
            if let Some(grip) = grabbed {
                window.dispatch_event(
                    PlatformInput::MouseMove(MouseMoveEvent {
                        position: grip,
                        pressed_button: None,
                        modifiers: Modifiers::default(),
                    }),
                    cx,
                );
                window.dispatch_event(
                    PlatformInput::MouseDown(MouseDownEvent {
                        button: MouseButton::Left,
                        position: grip,
                        modifiers: Modifiers::default(),
                        click_count: 1,
                        first_mouse: false,
                    }),
                    cx,
                );
                drag.from = Some(grip);
            }
        }
        Some(from) => {
            window.dispatch_event(
                PlatformInput::MouseMove(MouseMoveEvent {
                    position: from + swing((phase - 2.25) / 0.75),
                    pressed_button: Some(MouseButton::Left),
                    modifiers: Modifiers::default(),
                }),
                cx,
            );
        }
    }
}

fn swing(share: f32) -> gpui_kit::Point<gpui_kit::Pixels> {
    point(px(90. * (share * 6.).sin()), px(60. * share))
}

fn release(from: gpui_kit::Point<gpui_kit::Pixels>, window: &mut Window, cx: &mut App) {
    window.dispatch_event(
        PlatformInput::MouseUp(MouseUpEvent {
            button: MouseButton::Left,
            position: from + swing(1.),
            modifiers: Modifiers::default(),
            click_count: 1,
        }),
        cx,
    );
}

async fn probe_webview(
    lab: &Entity<Lab>,
    window: AnyWindowHandle,
    cx: &mut AsyncApp,
) -> Result<i32> {
    let (open, open_hits) = visit(lab, window, Isolation::Open, cx).await?;
    println!(
        "without isolation the local server got {} requests: {open_hits:?}",
        open_hits.len()
    );
    println!(
        "without isolation the page read the test file: {}",
        open.iter().any(|line| line.contains(probe::SECRET))
    );
    let (sealed, sealed_hits) = visit(lab, window, Isolation::Sealed, cx).await?;
    println!("with isolation the page reported:");
    for line in &sealed {
        println!("  {line}");
    }
    println!(
        "with isolation the local server got {} requests",
        sealed_hits.len()
    );
    let mut problems = probe::problems(&sealed, &sealed_hits, &open, &open_hits);
    problems.extend(follow_problems(lab, window, cx).await?);
    for problem in &problems {
        println!("problem: {problem}");
    }
    println!(
        "Result: {}",
        if problems.is_empty() { "Pass" } else { "Fail" }
    );
    Ok(i32::from(!problems.is_empty()))
}

async fn visit(
    lab: &Entity<Lab>,
    window: AnyWindowHandle,
    isolation: Isolation,
    cx: &mut AsyncApp,
) -> Result<(Vec<String>, Vec<String>)> {
    let trap = Trap::set(match isolation {
        Isolation::Open => "open",
        Isolation::Sealed => "sealed",
    })?;
    show(lab, window, &trap.page(), isolation, cx)?;
    let messages = cx
        .update(|cx| {
            lab.read(cx)
                .visualizer
                .as_ref()
                .map(|view| view.messages.clone())
        })
        .context("the webview did not start")?;
    let started = Instant::now();
    let done = format!("{}=1", probe::DONE);
    while started.elapsed() < PROBE_LIMIT && !messages.borrow().contains(&done) {
        cx.background_executor()
            .timer(Duration::from_millis(50))
            .await;
    }
    cx.background_executor().timer(AFTER_DONE).await;
    let messages = messages.borrow().clone();
    Ok((messages, trap.hits()))
}

async fn follow_problems(
    lab: &Entity<Lab>,
    window: AnyWindowHandle,
    cx: &mut AsyncApp,
) -> Result<Option<String>> {
    let frame = |cx: &mut AsyncApp| {
        cx.update(|cx| {
            lab.read(cx)
                .visualizer
                .as_ref()
                .and_then(|view| view.frame_in_window())
        })
        .context("the webview is not in the window")
    };
    let before = frame(cx)?;
    cx.update_window(window, |_, window, _| {
        let old = window.bounds().size;
        window.resize(size(old.width - px(160.), old.height - px(90.)));
    })?;
    cx.background_executor()
        .timer(Duration::from_millis(700))
        .await;
    let after = frame(cx)?;
    println!(
        "webview size before the window resize {:.0}x{:.0}, after {:.0}x{:.0}",
        before.size.width, before.size.height, after.size.width, after.size.height
    );
    let narrower = before.size.width - after.size.width;
    let shorter = before.size.height - after.size.height;
    Ok((narrower < 60. || (shorter - 90.).abs() > 2.)
        .then(|| "the webview did not follow the window".to_owned()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(args: &[&str]) -> Result<Options> {
        Options::parse(args.iter().map(|arg| (*arg).to_owned()))
    }

    #[test]
    fn reads_the_gate_commands() -> Result<()> {
        assert_eq!(
            parse(&["--bench", "20"])?.mode,
            Mode::BenchList(Duration::from_secs(20))
        );
        let canvas = parse(&["--bench-canvas", "20", "--theme", "light"])?;
        assert_eq!(canvas.mode, Mode::BenchCanvas(Duration::from_secs(20)));
        assert_eq!((canvas.page, canvas.scheme), (Page::Flows, Scheme::Light));
        assert_eq!(parse(&["--probe-webview"])?.mode, Mode::ProbeWebview);
        Ok(())
    }

    #[test]
    fn refuses_what_it_does_not_know() {
        for args in [
            &["--bench"][..],
            &["--bench", "0"],
            &["--glass", "wood"],
            &["--fast"],
        ] {
            assert!(parse(args).is_err(), "{args:?} must be refused");
        }
    }
}
