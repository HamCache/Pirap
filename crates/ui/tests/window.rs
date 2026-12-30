mod common;

use common::{Fakes, start};
use gpui_kit::{AppContext as _, Pixels, Size, TestAppContext, px, size};
use pirap_application::ports::AppStore as _;
use pirap_domain::{Settings, WindowPlace};
use pirap_ui::window::{Launch, open};

fn open_with(
    fakes: &Fakes,
    settings: Settings,
    launch: &Launch,
    cx: &mut TestAppContext,
) -> gpui_kit::AnyWindowHandle {
    cx.update(start);
    let opening = cx.update(|cx| open(fakes.backend(), settings, launch, cx));
    cx.run_until_parked();
    let (window, _) = cx
        .foreground_executor()
        .block_test(opening)
        .expect("a test window opens");
    cx.run_until_parked();
    window
}

fn seen(
    window: gpui_kit::AnyWindowHandle,
    cx: &mut TestAppContext,
) -> (Pixels, Pixels, Size<Pixels>) {
    let bounds = cx
        .update_window(window, |_, window, _| window.bounds())
        .expect("the window is open");
    (bounds.origin.x, bounds.origin.y, bounds.size)
}

fn saved(fakes: &Fakes) -> Option<WindowPlace> {
    fakes
        .app
        .load_settings()
        .expect("the memory store always loads")
        .window
}

fn placed(x: i32, y: i32) -> Settings {
    Settings {
        window: Some(WindowPlace {
            x,
            y,
            width: 1111,
            height: 777,
        }),
        ..Settings::default()
    }
}

#[gpui_kit::test]
fn the_window_opens_where_it_was(cx: &mut TestAppContext) {
    let fakes = Fakes::default();
    let window = open_with(&fakes, placed(140, 90), &Launch::default(), cx);
    assert_eq!(
        seen(window, cx),
        (px(140.), px(90.), size(px(1111.), px(777.)))
    );
}

#[gpui_kit::test]
fn a_place_on_a_missing_screen_is_not_used(cx: &mut TestAppContext) {
    let fakes = Fakes::default();
    let window = open_with(&fakes, placed(9000, 90), &Launch::default(), cx);
    let (x, _, room) = seen(window, cx);
    assert!(x < px(1900.));
    assert_eq!(room, size(px(980.), px(620.)));
}

#[gpui_kit::test]
fn the_place_is_saved_only_with_a_workspace(cx: &mut TestAppContext) {
    let fakes = Fakes::default();
    let window = open_with(&fakes, Settings::default(), &Launch::default(), cx);
    cx.simulate_window_resize(window, size(px(950.), px(600.)));
    cx.run_until_parked();
    assert_eq!(saved(&fakes), None);

    let fakes = Fakes::default();
    fakes.add_workspace("/work/shop");
    let launch = Launch {
        workspace: Some("/work/shop".into()),
        is_background: true,
    };
    let window = open_with(&fakes, Settings::default(), &launch, cx);
    cx.simulate_window_resize(window, size(px(1205.), px(705.)));
    cx.run_until_parked();
    let place = saved(&fakes).expect("the place is saved");
    assert_eq!((place.width, place.height), (1205, 705));
}
