mod common;

use common::{Fakes, Opened, open};
use gpui_kit::test::{TestEventExt as _, TestWindowExt as _};
use gpui_kit::{MouseButton, OwnedMenuItem, Pixels, Point, TestAppContext, point, px};
use pirap_domain::{LanguageCode, MenuOrder, RailMenu, Settings};
use pirap_text::Msg;
use pirap_ui::screens::leaving::model::{Leaving, Loss};
use pirap_ui::shared::{Command, Menu};

use RailMenu::{Environment, Flows, Git, History, LoadTest, Mcp, Nfts, Request};

const FIRST: [RailMenu; 8] = RailMenu::ALL;
const GIT_ON_TOP: [RailMenu; 8] = [
    Git,
    Request,
    Flows,
    Nfts,
    LoadTest,
    History,
    Environment,
    Mcp,
];

fn start<'a>(fakes: &Fakes, cx: &'a mut TestAppContext) -> Opened<'a> {
    start_with(fakes, Settings::default(), cx)
}

fn start_with<'a>(fakes: &Fakes, settings: Settings, cx: &'a mut TestAppContext) -> Opened<'a> {
    cx.update(|cx| cx.set_reduce_motion(true));
    let mut app = open(fakes, settings, cx);
    app.show("env-list");
    app
}

fn id(menu: RailMenu) -> (&'static str, usize) {
    ("menu", Menu::from(menu) as usize)
}

fn seen(app: &mut Opened<'_>) -> [RailMenu; 8] {
    let mut menus = FIRST;
    menus.sort_by_key(|menu| {
        let top = app.find(id(*menu)).bounds().top();
        (f32::from(top) * 100.) as i64
    });
    menus
}

fn saved(fakes: &Fakes) -> [RailMenu; 8] {
    fakes.saved().menu_order.into()
}

fn view_menu(app: &mut Opened<'_>) -> Vec<String> {
    let title = app.cx.update(|_, cx| Msg::MenuView.text(cx));
    app.cx.update(|_, cx| {
        let menus = cx.get_menus().unwrap_or_default();
        let view = menus.iter().find(|menu| menu.name == title);
        let items = view.expect("there is a View menu").items.iter();
        items
            .skip_while(|item| !matches!(item, OwnedMenuItem::Separator))
            .filter_map(|item| match item {
                OwnedMenuItem::Action { name, .. } => Some(name.to_string()),
                _ => None,
            })
            .collect()
    })
}

fn pick_from_view(app: &mut Opened<'_>, name: &str) {
    let action = app.cx.update(|_, cx| {
        let menus = cx.get_menus().unwrap_or_default();
        menus
            .iter()
            .flat_map(|menu| menu.items.iter())
            .find_map(|item| match item {
                OwnedMenuItem::Action {
                    name: shown,
                    action,
                    ..
                } if shown == name => Some(action.boxed_clone()),
                _ => None,
            })
            .expect("the item is in the menu bar")
    });
    app.cx
        .update(|window, cx| window.dispatch_action(action, cx));
    app.settle();
}

fn check(app: &mut Opened<'_>, fakes: &Fakes, wanted: [RailMenu; 8]) {
    assert_eq!(seen(app), wanted);
    assert_eq!(saved(fakes), wanted);
    let lowest = app.find(id(wanted[7])).bounds().bottom();
    let settings = app.find(("menu", Menu::Settings as usize)).bounds();
    assert!(settings.top() > lowest, "Settings stays last");
    let names = wanted.map(|menu| app.label(id(menu)));
    assert_eq!(view_menu(app), names);
    for (place, menu) in wanted.into_iter().enumerate() {
        app.press("cmd-,");
        assert_eq!(app.menu(), Menu::Settings);
        app.press(&format!("cmd-{}", place + 1));
        assert_eq!(app.menu(), Menu::from(menu), "cmd-{}", place + 1);
        app.press("cmd-,");
        pick_from_view(app, &names[place]);
        assert_eq!(app.menu(), Menu::from(menu), "{} in View", names[place]);
    }
}

fn middle(app: &mut Opened<'_>, menu: Menu) -> Point<Pixels> {
    app.find(("menu", menu as usize)).bounds().center()
}

fn hold(app: &mut Opened<'_>, menu: RailMenu, to: Point<Pixels>) {
    let from = middle(app, menu.into());
    app.cx.update(|window, cx| {
        window.pointer_down(from, MouseButton::Left, cx);
        for step in 1..=6 {
            let at = from + (to - from) * (step as f32 / 6.);
            window.pointer_move(at, Some(MouseButton::Left), cx);
        }
    });
    app.settle();
}

fn let_go(app: &mut Opened<'_>, at: Point<Pixels>) {
    app.cx
        .update(|window, cx| window.pointer_up(at, MouseButton::Left, cx));
    app.settle();
}

fn drag(app: &mut Opened<'_>, menu: RailMenu, to: Point<Pixels>) {
    hold(app, menu, to);
    let_go(app, to);
}

fn said(app: &mut Opened<'_>) -> Option<String> {
    app.has("rail-said").then(|| {
        let value = app.find("rail-said").value().map(str::to_owned);
        value.expect("the words are the value")
    })
}

fn right_click(app: &mut Opened<'_>, menu: Menu) {
    app.cx
        .update(|window, cx| window.right_click(("menu", menu as usize), cx));
    app.settle();
}

#[gpui_kit::test]
fn a_menu_is_dragged_up_and_down(cx: &mut TestAppContext) {
    let fakes = Fakes::default();
    let mut app = start(&fakes, cx);
    check(&mut app, &fakes, FIRST);
    let above_flows = middle(&mut app, Menu::Flows) - point(px(0.), px(5.));
    drag(&mut app, Git, above_flows);
    let up = [
        Request,
        Git,
        Flows,
        Nfts,
        LoadTest,
        History,
        Environment,
        Mcp,
    ];
    check(&mut app, &fakes, up);

    let below_history = middle(&mut app, Menu::History) + point(px(0.), px(5.));
    drag(&mut app, Request, below_history);
    let down = [
        Git,
        Flows,
        Nfts,
        LoadTest,
        History,
        Request,
        Environment,
        Mcp,
    ];
    check(&mut app, &fakes, down);
}

#[gpui_kit::test]
fn a_menu_goes_to_the_top_and_to_the_end_but_not_below_settings(cx: &mut TestAppContext) {
    let fakes = Fakes::default();
    let mut app = start(&fakes, cx);
    drag(&mut app, Git, point(px(40.), px(3.)));
    check(&mut app, &fakes, GIT_ON_TOP);

    let below_the_last = middle(&mut app, Menu::Mcp) + point(px(0.), px(20.));
    drag(&mut app, Git, below_the_last);
    let at_the_end = [
        Request,
        Flows,
        Nfts,
        LoadTest,
        History,
        Environment,
        Mcp,
        Git,
    ];
    check(&mut app, &fakes, at_the_end);

    let settings = app.find(("menu", Menu::Settings as usize)).bounds();
    let past_settings = point(settings.center().x, settings.bottom() + px(2.));
    drag(&mut app, Request, past_settings);
    let past = [
        Flows,
        Nfts,
        LoadTest,
        History,
        Environment,
        Mcp,
        Git,
        Request,
    ];
    check(&mut app, &fakes, past);
}

#[gpui_kit::test]
fn the_line_shows_where_the_menu_lands(cx: &mut TestAppContext) {
    let fakes = Fakes::default();
    let mut app = start(&fakes, cx);
    let line = |app: &mut Opened<'_>| {
        app.has("rail-line")
            .then(|| app.find("rail-line").bounds().center().y)
    };
    let place = |app: &mut Opened<'_>, menu| app.find(id(menu)).bounds();
    let (flows, request) = (place(&mut app, Flows), place(&mut app, Request));
    hold(&mut app, Git, flows.center() - point(px(0.), px(5.)));
    let shown = line(&mut app).expect("the line is there");
    assert!(shown > request.bottom() && shown < flows.top(), "{shown}");
    assert_eq!(saved(&fakes), FIRST);

    let last = place(&mut app, Mcp);
    let at = last.center() + point(px(0.), px(5.));
    app.cx
        .update(|window, cx| window.pointer_move(at, Some(MouseButton::Left), cx));
    app.settle();
    assert!(line(&mut app).expect("the line is there") > last.bottom());

    for nowhere in [
        last.center() - point(px(0.), px(40.)),
        point(px(-9.), px(200.)),
    ] {
        app.cx
            .update(|window, cx| window.pointer_move(nowhere, Some(MouseButton::Left), cx));
        app.settle();
        assert_eq!(line(&mut app), None, "{nowhere:?} changes nothing");
    }
    let_go(&mut app, last.center() - point(px(0.), px(40.)));
    assert!(!app.has("rail-line"));
    check(&mut app, &fakes, FIRST);
}

#[gpui_kit::test]
fn a_drop_outside_the_window_changes_nothing(cx: &mut TestAppContext) {
    let fakes = Fakes::default();
    let mut app = start(&fakes, cx);
    for outside in [
        point(px(40.), px(-1.)),
        point(px(40.), px(801.)),
        point(px(-1.), px(100.)),
        point(px(1281.), px(100.)),
    ] {
        drag(&mut app, Git, outside);
        assert_eq!(app.menu(), Menu::Environment);
        assert_eq!(said(&mut app), None);
        check(&mut app, &fakes, FIRST);
        app.click(id(Environment));
    }
}

#[gpui_kit::test]
fn escape_ends_a_drag_and_the_release_after_it_does_nothing(cx: &mut TestAppContext) {
    let fakes = Fakes::default();
    let mut app = start(&fakes, cx);
    let top = middle(&mut app, Menu::Request);
    let before = middle(&mut app, Menu::Git);
    hold(&mut app, Git, top);
    assert_ne!(middle(&mut app, Menu::Git), before);
    app.press("escape");
    assert_eq!(middle(&mut app, Menu::Git), before);
    app.cx
        .update(|window, cx| window.pointer_move(before, Some(MouseButton::Left), cx));
    let_go(&mut app, before);
    assert_eq!(app.menu(), Menu::Environment, "the release is not a click");
    check(&mut app, &fakes, FIRST);
    app.click(id(Git));
    assert_eq!(app.menu(), Menu::Git, "the next click counts again");
}

#[gpui_kit::test]
fn four_pixels_are_a_click_and_five_are_a_drag(cx: &mut TestAppContext) {
    let fakes = Fakes::default();
    let mut app = start(&fakes, cx);
    for by in [-4., 4.] {
        app.click(id(Environment));
        let from = middle(&mut app, Menu::Git);
        let near = from + point(px(0.), px(by));
        hold(&mut app, Git, near);
        assert_eq!(middle(&mut app, Menu::Git), from, "the menu keeps still");
        let_go(&mut app, near);
        assert_eq!(app.menu(), Menu::Git, "{by} is a click");
        check(&mut app, &fakes, FIRST);

        app.click(id(Environment));
        let far = from + point(px(0.), px(by * 1.25));
        hold(&mut app, Git, far);
        assert_eq!(middle(&mut app, Menu::Git), far, "the menu follows");
        let_go(&mut app, far);
        assert_eq!(app.menu(), Menu::Environment, "a drag is not a click");
        check(&mut app, &fakes, FIRST);
    }
}

#[gpui_kit::test]
fn a_lost_release_leaves_the_menu_in_its_place(cx: &mut TestAppContext) {
    let fakes = Fakes::default();
    let mut app = start(&fakes, cx);
    let (top, before) = (middle(&mut app, Menu::Request), middle(&mut app, Menu::Git));
    hold(&mut app, Git, top);
    app.cx
        .update(|window, cx| window.pointer_move(top, None, cx));
    app.settle();
    assert_eq!(middle(&mut app, Menu::Git), before);
    let_go(&mut app, top);
    check(&mut app, &fakes, FIRST);
}

#[gpui_kit::test]
fn option_and_the_arrows_move_the_focused_menu(cx: &mut TestAppContext) {
    let fakes = Fakes::default();
    let mut app = start(&fakes, cx);
    app.click(id(Git));
    app.press("alt-up");
    let up = [
        Request,
        Flows,
        Nfts,
        LoadTest,
        History,
        Git,
        Environment,
        Mcp,
    ];
    assert_eq!(said(&mut app).as_deref(), Some("Git is now 6 of 8"));
    assert!(app.is_focused(id(Git)));
    check(&mut app, &fakes, up);

    app.click(id(Git));
    app.press("alt-down");
    app.press("alt-down");
    app.press("alt-down");
    let down = [
        Request,
        Flows,
        Nfts,
        LoadTest,
        History,
        Environment,
        Mcp,
        Git,
    ];
    assert_eq!(said(&mut app).as_deref(), Some("Git is now 8 of 8"));
    assert!(app.is_focused(id(Git)));
    app.press("up");
    app.press("shift-alt-up");
    check(&mut app, &fakes, down);

    app.click(id(Git));
    for _ in 0..9 {
        app.press("alt-up");
    }
    assert_eq!(said(&mut app).as_deref(), Some("Git is now 1 of 8"));
    check(&mut app, &fakes, GIT_ON_TOP);

    app.click(("menu", Menu::Settings as usize));
    app.press("alt-up");
    check(&mut app, &fakes, GIT_ON_TOP);
}

#[gpui_kit::test]
fn the_right_click_menu_moves_a_menu_and_brings_back_the_first_order(cx: &mut TestAppContext) {
    let fakes = Fakes::default();
    let mut app = start(&fakes, cx);
    for by_keyboard in [false, true] {
        let pick = |app: &mut Opened<'_>, menu: RailMenu, item: &'static str, down: usize| {
            right_click(app, menu.into());
            assert_eq!(app.label("menu"), "Arrange menus");
            if by_keyboard {
                for _ in 0..down {
                    app.press("down");
                }
                app.press("enter");
            } else {
                app.click(item);
            }
            assert!(!app.has("menu"));
            assert!(app.is_focused(id(menu)));
        };
        pick(&mut app, Flows, "menu-move-up", 0);
        let up = [
            Flows,
            Request,
            Nfts,
            LoadTest,
            History,
            Environment,
            Git,
            Mcp,
        ];
        assert_eq!(said(&mut app).as_deref(), Some("Flows is now 1 of 8"));
        check(&mut app, &fakes, up);
        pick(&mut app, Git, "menu-move-down", 1);
        let down = [
            Flows,
            Request,
            Nfts,
            LoadTest,
            History,
            Environment,
            Mcp,
            Git,
        ];
        assert_eq!(said(&mut app).as_deref(), Some("Git is now 8 of 8"));
        check(&mut app, &fakes, down);
        pick(&mut app, Nfts, "menu-reset-order", 2);
        assert_eq!(said(&mut app).as_deref(), Some("Order reset"));
        check(&mut app, &fakes, FIRST);
    }
}

#[gpui_kit::test]
fn a_command_that_cannot_work_is_off(cx: &mut TestAppContext) {
    let fakes = Fakes::default();
    let mut app = start(&fakes, cx);
    right_click(&mut app, Menu::Request);
    app.click("menu-move-up");
    assert!(app.has("menu"), "the first menu cannot go up");
    app.press("enter");
    assert_eq!(said(&mut app).as_deref(), Some("Request is now 2 of 8"));
    right_click(&mut app, Menu::Mcp);
    app.click("menu-move-down");
    assert!(app.has("menu"), "the last menu cannot go down");
    app.press("escape");
    assert!(!app.has("menu"));
    assert!(app.is_focused(id(Mcp)));
    right_click(&mut app, Menu::Settings);
    assert!(!app.has("menu"), "Settings has no place to change");
}

#[gpui_kit::test]
fn the_right_click_menu_opens_from_the_keyboard(cx: &mut TestAppContext) {
    let fakes = Fakes::default();
    let mut app = start(&fakes, cx);
    for keys in ["ctrl-enter", "shift-f10"] {
        app.click(id(Environment));
        app.press("tab");
        assert!(app.is_focused(id(Git)));
        app.press(keys);
        assert!(app.has("menu"), "{keys}");
        assert_eq!(app.menu(), Menu::Environment);
        app.press("escape");
        assert!(app.is_focused(id(Git)));
        app.press(keys);
        app.press("enter");
        assert!(app.is_focused(id(Git)));
        assert_eq!(seen(&mut app)[5], Git, "{keys}");
        app.press("alt-down");
        check(&mut app, &fakes, FIRST);
    }
    app.click(id(Environment));
    app.press("tab");
    app.press("enter");
    assert_eq!(app.menu(), Menu::Git);
}

#[gpui_kit::test]
fn a_menu_opened_from_the_keyboard_is_the_one_in_that_place(cx: &mut TestAppContext) {
    let fakes = Fakes::default();
    let settings = Settings {
        menu_order: MenuOrder::FIRST.moved(Git, 0),
        ..Settings::default()
    };
    let mut app = start_with(&fakes, settings, cx);
    check(&mut app, &fakes, GIT_ON_TOP);
}

fn ask_to_leave(app: &mut Opened<'_>, loses: Option<Loss>) {
    let shell = app.shell.clone();
    let leaving = loses.map(|loses| Leaving {
        workspace: None,
        loses,
    });
    app.cx.update(|window, cx| {
        shell.update(cx, |shell, cx| shell.ask_to_leave(leaving, window, cx));
    });
    app.settle();
}

#[gpui_kit::test]
fn a_question_stops_a_drag_and_closes_the_right_click_menu(cx: &mut TestAppContext) {
    let fakes = Fakes::default();
    let mut app = start(&fakes, cx);
    let (top, before) = (middle(&mut app, Menu::Request), middle(&mut app, Menu::Git));
    right_click(&mut app, Menu::Git);
    ask_to_leave(&mut app, Some(Loss::RunningCommit));
    assert!(app.has("modal-panel") && !app.has("menu"));
    ask_to_leave(&mut app, None);

    hold(&mut app, Git, top);
    ask_to_leave(&mut app, Some(Loss::RunningCommit));
    assert_eq!(middle(&mut app, Menu::Git), before);
    let_go(&mut app, top);
    ask_to_leave(&mut app, None);
    check(&mut app, &fakes, FIRST);
}

#[gpui_kit::test]
fn an_order_that_is_read_again_replaces_the_one_on_screen(cx: &mut TestAppContext) {
    let fakes = Fakes::default();
    let mut app = start(&fakes, cx);
    fakes.save(&Settings {
        menu_order: MenuOrder::FIRST.moved(Git, 0),
        ..Settings::default()
    });
    app.send(Command::ReadSettingsAgain);
    check(&mut app, &fakes, GIT_ON_TOP);
}

#[gpui_kit::test]
fn the_new_place_is_told_in_the_language_of_the_app(cx: &mut TestAppContext) {
    let fakes = Fakes::default();
    let settings = Settings {
        language: LanguageCode::parse("th").expect("the code is valid"),
        ..Settings::default()
    };
    let mut app = start_with(&fakes, settings, cx);
    assert_eq!(said(&mut app), None);
    let top = middle(&mut app, Menu::Request) - point(px(0.), px(5.));
    drag(&mut app, Git, top);
    assert_eq!(said(&mut app).as_deref(), Some("Git อยู่ลำดับ 1 จาก 8"));
    check(&mut app, &fakes, GIT_ON_TOP);
}

#[gpui_kit::test]
fn the_menus_slide_to_their_new_places(cx: &mut TestAppContext) {
    let fakes = Fakes::default();
    let mut app = start(&fakes, cx);
    app.cx.update(|_, cx| cx.set_reduce_motion(false));
    let before = middle(&mut app, Menu::Git);
    let after = middle(&mut app, Menu::Environment);
    app.click(id(Git));
    app.press("alt-up");
    assert_eq!(middle(&mut app, Menu::Git), before);
    app.cx
        .executor()
        .advance_clock(std::time::Duration::from_millis(80));
    app.settle();
    let halfway = middle(&mut app, Menu::Git);
    assert!(halfway.y > after.y && halfway.y < before.y, "{halfway:?}");
    app.cx
        .executor()
        .advance_clock(std::time::Duration::from_millis(80));
    app.settle();
    assert_eq!(middle(&mut app, Menu::Git), after);
}
