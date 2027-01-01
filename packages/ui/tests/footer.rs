mod common;

use std::io::ErrorKind;
use std::sync::Arc;

use common::shop::{Shop, dev, no_git};
use common::{Fakes, Opened, open, start};
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{Bounds, Modifiers, Pixels, TestAppContext, VisualTestContext, point, px, size};
use pirap_application::ports::{BrowserError, ChangesError, SwitchRefusal};
use pirap_application::testing::RecordingBrowser;
use pirap_domain::{BranchInfo, LanguageCode, RawText, Settings, WindowPlace};
use pirap_ui::dev::states::{STATES, branch_name, commit, is_chooser};
use pirap_ui::screens::leaving::model::{Leaving, Loss};
use pirap_ui::screens::settings::model::SettingsPage;
use pirap_ui::shared::{Command, Menu};
use pirap_ui::shell::{FOOTER_HEIGHT, TOP_BAR_HEIGHT};
use pirap_ui::window::{self, FULL, Launch, SMALLEST};

const LANGUAGES: [&str; 2] = ["en", "th"];
const SIZES: [(f32, f32); 2] = [FULL, SMALLEST];
const LONG: usize = 200;

fn in_language(code: &str) -> Settings {
    Settings {
        language: LanguageCode::parse(code).expect("the code is valid"),
        ..Settings::default()
    }
}

fn of_the_workspace(key: &str) -> String {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../Cargo.toml");
    let manifest = std::fs::read_to_string(path).expect("the workspace has a manifest");
    let (_, package) = manifest
        .split_once("[workspace.package]")
        .expect("the workspace has a package table");
    let start = format!("{key} = \"");
    let line = package.lines().find_map(|line| line.strip_prefix(&start));
    let value = line.and_then(|line| line.strip_suffix('"'));
    value.expect("the key has a text").to_owned()
}

fn resize(app: &mut Opened<'_>, (width, height): (f32, f32)) {
    let window = app.cx.update(|window, _| window.window_handle());
    app.cx
        .simulate_window_resize(window, size(px(width), px(height)));
    app.settle();
}

fn press_at(app: &mut Opened<'_>, x: f32, y: f32) {
    app.cx
        .simulate_click(point(px(x), px(y)), Modifiers::default());
    app.settle();
}

fn press_the_middle(app: &mut Opened<'_>, place: Bounds<Pixels>) {
    app.cx.simulate_click(place.center(), Modifiers::default());
    app.settle();
}

fn tab_to(app: &mut Opened<'_>, id: &'static str) {
    for _ in 0..80 {
        app.press("tab");
        if app.is_focused(id) {
            return;
        }
    }
    panic!("Tab does not reach {id}");
}

fn page(app: &mut Opened<'_>) -> SettingsPage {
    app.shell
        .read_with(app.cx, |shell, cx| shell.settings.read(cx).page())
}

fn go_to_history_settings(app: &mut Opened<'_>) {
    let settings = app
        .shell
        .read_with(app.cx, |shell, _| shell.settings.clone());
    settings.update(app.cx, |settings, cx| {
        settings.show(SettingsPage::History, cx);
    });
    app.settle();
}

fn shop_with_two_branches() -> Shop {
    let shop = Shop::usual();
    let branches = ["main", "work"].map(|name| BranchInfo {
        name: branch_name(name),
        tip: commit("a41c9e2"),
    });
    shop.workspace.git.set_history(branches.into(), Vec::new());
    shop
}

fn blocks_the_app(app: &mut Opened<'_>) -> bool {
    app.shell.read_with(app.cx, |shell, cx| shell.has_modal(cx))
}

#[gpui_kit::test]
fn every_menu_has_the_footer_and_the_rail_stays_above_it(cx: &mut TestAppContext) {
    let version = format!("v{}", of_the_workspace("version"));
    for language in LANGUAGES {
        for (width, height) in SIZES {
            let mut app = open(&Fakes::default(), in_language(language), cx);
            app.show("env-list");
            resize(&mut app, (width, height));
            for menu in Menu::ALL {
                let place = format!("{language} {width} {menu:?}");
                app.click(("menu", menu as usize));
                assert_eq!(app.menu(), menu);
                let footer = app.find("footer").bounds();
                assert_eq!(footer.left(), px(0.), "{place}");
                assert_eq!(footer.bottom_right(), point(px(width), px(height)));
                assert_eq!(footer.size.height, px(FOOTER_HEIGHT), "{place}");
                let [branch, github, number] =
                    ["branch", "github", "version"].map(|id| app.find(id).bounds());
                for button in [branch, github, number] {
                    assert!(footer.contains(&button.origin), "{place}: {button:?}");
                    assert!(footer.contains(&button.bottom_right()), "{place}");
                }
                assert!(branch.right() <= github.left(), "{place}");
                assert!(github.right() < px(width / 2.), "{place}");
                assert!(number.left() > px(width / 2.), "{place}");
                assert!(app.says(&version), "{place}: {:?}", app.texts());

                let rail = app.find("rail").bounds();
                assert!(rail.bottom() <= footer.top(), "{place}: {rail:?}");
                let mut above = px(TOP_BAR_HEIGHT);
                for item in Menu::ALL {
                    let item = app.find(("menu", item as usize)).bounds();
                    assert!(item.top() >= above, "{place}: {item:?}");
                    above = item.bottom();
                }
                assert!(above <= rail.bottom(), "{place}: {above:?}");
            }
            app.close();
        }
    }
}

#[gpui_kit::test]
fn every_way_to_the_settings_works_and_shows_where_the_user_is(cx: &mut TestAppContext) {
    let settings = ("menu", Menu::Settings as usize);
    type Way = fn(&mut Opened<'_>);
    let ways: [(&str, Way); 5] = [
        ("the rail", |app| {
            app.click(("menu", Menu::Settings as usize))
        }),
        ("the version", |app| app.click("version")),
        ("the version with the keyboard", |app| {
            tab_to(app, "version");
            app.press("enter");
        }),
        ("the version with space", |app| {
            tab_to(app, "version");
            app.press("space");
        }),
        ("the shortcut", |app| app.press("cmd-,")),
    ];
    for language in LANGUAGES {
        for place in SIZES {
            for (name, go) in ways {
                let mut app = open(&Fakes::default(), in_language(language), cx);
                app.show("env-list");
                resize(&mut app, place);
                assert_ne!(app.find(settings).selected(), Some(true), "{name}");
                go(&mut app);
                assert_eq!(app.menu(), Menu::Settings, "{name}");
                assert_eq!(app.find(settings).selected(), Some(true), "{name}");
                app.close();
            }
        }
    }
}

#[gpui_kit::test]
fn the_version_opens_the_general_page_also_from_another_one(cx: &mut TestAppContext) {
    let mut app = open(&Fakes::default(), Settings::default(), cx);
    app.show("set-general");
    go_to_history_settings(&mut app);
    assert_eq!(page(&mut app), SettingsPage::History);
    app.click("version");
    assert_eq!(page(&mut app), SettingsPage::General);
    let version = of_the_workspace("version");
    assert_eq!(
        app.label("version"),
        format!("v{version}. Open version details")
    );
}

#[gpui_kit::test]
fn the_github_button_opens_the_repository_once_for_each_press(cx: &mut TestAppContext) {
    let repository = of_the_workspace("repository");
    for (language, label) in [
        ("en", "Open Pirap on GitHub"),
        ("th", "เปิด Pirap บน GitHub"),
    ] {
        for state in ["env-list", "ws-recent"] {
            for place in SIZES {
                let fakes = Fakes::default();
                let mut app = open(&fakes, in_language(language), cx);
                app.show(state);
                resize(&mut app, place);
                assert_eq!(app.label("github"), label);
                app.click("github");
                assert_eq!(fakes.browser.opened(), [repository.as_str()], "{state}");
                tab_to(&mut app, "github");
                app.press("enter");
                app.press("space");
                assert_eq!(fakes.browser.opened(), [repository.as_str(); 3], "{state}");
                assert!(!app.has("toast"));
                app.close();
            }
        }
    }
}

#[gpui_kit::test]
fn a_browser_that_does_not_open_is_told(cx: &mut TestAppContext) {
    let fakes = Fakes {
        browser: Arc::new(RecordingBrowser::that_fails(BrowserError(ErrorKind::Other))),
        ..Fakes::default()
    };
    let mut app = open(&fakes, Settings::default(), cx);
    app.show("env-list");
    app.click("github");
    assert_eq!(app.label("toast"), "The browser did not open");
    let toast = app.find("toast").bounds();
    assert!(toast.bottom() < app.find("footer").bounds().top());
}

#[gpui_kit::test]
fn the_chooser_has_only_the_github_button_and_a_plain_version(cx: &mut TestAppContext) {
    let version = format!("v{}", of_the_workspace("version"));
    let states = STATES.iter().filter(|state| is_chooser(state));
    for state in states {
        for language in LANGUAGES {
            let mut app = open(&Fakes::default(), in_language(language), cx);
            app.show(state);
            assert!(app.has("footer") && app.has("github"), "{state}");
            assert!(!app.has("branch") && !app.has("version"), "{state}");
            assert!(app.says(&version), "{state}");
            app.press("cmd-,");
            assert!(!app.has("rail"), "{state}");
            app.close();
        }
    }
}

#[gpui_kit::test]
fn nothing_in_the_footer_can_be_pressed_through_a_modal(cx: &mut TestAppContext) {
    for state in ["env-leak", "env-delete", "env-unwritten", "branch"] {
        let fakes = Fakes::default();
        let mut app = open(&fakes, Settings::default(), cx);
        app.show("env-list");
        let places = ["branch", "github", "version"].map(|id| app.find(id).bounds());
        app.show(state);
        let (menu, before) = (app.menu(), app.texts());
        assert!(blocks_the_app(&mut app), "{state}");
        for place in places {
            press_the_middle(&mut app, place);
            assert_eq!(app.menu(), menu, "{state}");
            assert_eq!(app.texts(), before, "{state}");
        }
        for _ in 0..30 {
            app.press("tab");
            for id in ["branch", "github", "version"] {
                assert!(!app.is_focused(id), "{state}: Tab reaches {id}");
            }
        }
        assert_eq!(fakes.browser.opened(), Vec::<String>::new(), "{state}");
        app.close();
    }
}

fn opened_at(place: WindowPlace, language: &str, cx: &mut TestAppContext) -> Bounds<Pixels> {
    cx.update(start);
    let fakes = Fakes::default();
    fakes.add_workspace("/work/shop");
    fakes.save(&Settings {
        window: Some(place),
        ..in_language(language)
    });
    let launch = Launch {
        workspace: Some("/work/shop".into()),
        ..Launch::default()
    };
    let opening = cx.update(|cx| window::open(fakes.backend(), &launch, cx));
    cx.run_until_parked();
    let opened = cx.foreground_executor().block_test(opening);
    let (window, desk) = opened.expect("a test window opens");
    let cx = VisualTestContext::from_window(window, cx).into_mut();
    let shell = desk.read_with(cx, |desk, _| desk.shell.clone());
    let mut app = Opened { desk, shell, cx };
    app.settle();
    let bounds = app.cx.update(|window, _| window.bounds());
    let settings = app.find(("menu", Menu::Settings as usize)).bounds();
    assert!(settings.bottom() <= app.find("footer").bounds().top());
    app.close();
    bounds
}

#[gpui_kit::test]
fn a_smaller_window_of_an_older_version_opens_at_the_new_smallest_size(cx: &mut TestAppContext) {
    for language in LANGUAGES {
        let place = |y, width, height| WindowPlace {
            x: 100,
            y,
            width,
            height,
        };
        let bounds = opened_at(place(80, 900, 600), language, cx);
        assert_eq!(bounds.size, size(px(900.), px(624.)));
        assert_eq!(bounds.origin, point(px(100.), px(80.)));
        let wide = opened_at(place(80, 1111, 610), language, cx);
        assert_eq!(wide.size, size(px(1111.), px(624.)));
        let screen = cx.update(|cx| cx.displays()[0].bounds());
        let y = f32::from(screen.bottom()) as i32 - 600;
        let low = opened_at(place(y, 900, 600), language, cx);
        assert_eq!(low.bottom(), screen.bottom());
    }
}

#[gpui_kit::test]
fn the_branch_window_closes_only_with_its_button(cx: &mut TestAppContext) {
    for language in LANGUAGES {
        for (width, height) in SIZES {
            let mut app = shop_with_two_branches().open(Menu::Environment, cx);
            app.send(Command::SwitchLanguage(in_language(language).language));
            resize(&mut app, (width, height));
            tab_to(&mut app, "branch");
            app.press("enter");
            assert!(app.has("branch-panel") && blocks_the_app(&mut app));
            assert!(app.is_focused("search-branches"));
            let panel = app.find("modal-panel").bounds();
            let middle = point(px(width / 2.), px(height / 2.));
            assert!((panel.center() - middle).magnitude() < 1., "{panel:?}");
            assert!(panel.left() >= px(16.) && panel.top() >= px(16.));

            for key in ["escape", "cmd-1", "cmd-,", "cmd-b", "cmd-o"] {
                app.press(key);
                assert!(app.has("branch-panel"), "{key} closed the window");
                assert_eq!(app.menu(), Menu::Environment, "{key}");
            }
            assert!(!app.cx.did_prompt_for_paths());
            for (x, y) in [(5., 5.), (width - 5., height - 5.), (width / 2., 8.)] {
                press_at(&mut app, x, y);
                assert!(app.has("branch-panel"), "the backdrop closed the window");
            }
            assert!(app.is_focused("search-branches"));

            tab_to(&mut app, "close-branches");
            app.press("enter");
            assert!(!app.has("branch-panel") && !blocks_the_app(&mut app));
            assert!(app.is_focused("branch"));
            app.click("branch");
            app.click("close-branches");
            assert!(!app.has("branch-panel"));
            assert!(app.is_focused("branch"));
            app.press("cmd-1");
            assert_eq!(app.menu(), Menu::Request);
            app.close();
        }
    }
}

#[gpui_kit::test]
fn a_switch_that_worked_closes_the_window(cx: &mut TestAppContext) {
    let shop = shop_with_two_branches();
    let mut app = shop.open(Menu::Environment, cx);
    app.click("branch");
    app.click(("branch", 1_usize));
    app.click("switch-branch");
    assert_eq!(shop.workspace.changes.switches(), [branch_name("work")]);
    assert_eq!(app.label("branch"), "Branch: work");
    assert!(!app.has("branch-panel") && !blocks_the_app(&mut app));
    assert!(app.is_focused("branch"));
}

#[gpui_kit::test]
fn a_refused_switch_leaves_the_window_open_with_its_reason(cx: &mut TestAppContext) {
    let shop = shop_with_two_branches();
    let mut app = shop.open(Menu::Environment, cx);
    app.click("branch");
    app.click(("branch", 1_usize));
    let why = SwitchRefusal::NotCommitted(vec!["src/main.rs".to_owned()]);
    let output = RawText::new("fatal: no");
    let refusal = ChangesError::SwitchRefused { why, output };
    shop.workspace.changes.fail_next_write(refusal);
    app.click("switch-branch");
    assert!(app.has("branch-panel") && blocks_the_app(&mut app));
    let reason = "git did not switch, because it would overwrite files that are not committed";
    assert_eq!(app.label("switch-problem"), reason);
    assert!(app.says("src/main.rs") && app.says("fatal: no"));
    app.press("escape");
    assert!(app.has("switch-problem"));
    app.click("close-branches");
    assert!(app.is_focused("branch"));
    assert_eq!(app.label("branch"), "Branch: main");
}

#[gpui_kit::test]
fn the_way_to_the_git_menu_closes_the_window(cx: &mut TestAppContext) {
    let mut app = open(&Fakes::default(), Settings::default(), cx);
    app.show("branch");
    app.click("open-git");
    assert!(!app.has("branch-panel") && !blocks_the_app(&mut app));
    assert_eq!(app.menu(), Menu::Git);
}

#[gpui_kit::test]
fn a_late_question_of_an_environment_takes_the_place_of_the_window(cx: &mut TestAppContext) {
    let questions = [
        (Command::SaveEnvironment(dev()), "label-and-save"),
        (Command::AskToDelete(dev()), "leave-delete"),
    ];
    for (command, answer) in questions {
        let shop = shop_with_two_branches();
        let mut app = shop.open(Menu::Environment, cx);
        app.write_value(1, "sk_live_51demoNOTREAL00000000");
        let outbox = app.shell.read_with(app.cx, |shell, _| shell.outbox.clone());
        app.cx.update(|window, cx| {
            outbox.send(command, cx);
            window.render_frame(cx);
            window.click("branch", cx);
            window.render_frame(cx);
            assert!(window.try_find("branch-panel").is_some());
        });
        app.settle();
        assert!(!app.has("branch-panel"), "{answer}");
        assert!(app.is_focused(answer), "{answer}");
        app.close();
    }
}

#[gpui_kit::test]
fn a_folder_without_git_says_so_and_can_start_it(cx: &mut TestAppContext) {
    let shop = Shop::usual();
    shop.workspace.git.switch_to(no_git());
    let mut app = shop.open(Menu::Environment, cx);
    assert_eq!(app.label("branch"), "Branch: No git");
    app.click("branch");
    assert!(app.says("This folder has no git repository"));
    assert!(app.has("close-branches"));
    tab_to(&mut app, "git-init");
    app.press("enter");
    assert_eq!(shop.workspace.changes.inits(), 1);
    assert_eq!(app.label("branch"), "Branch: main");
    assert!(app.has("branch-panel"));
    assert!(
        app.is_focused("search-branches"),
        "the focus left the window"
    );
}

#[gpui_kit::test]
fn another_workspace_or_the_chooser_puts_the_window_away(cx: &mut TestAppContext) {
    let shop = shop_with_two_branches();
    let other = shop.fakes.add_workspace("/work/other");
    let mut app = shop.open(Menu::Environment, cx);
    app.click("branch");
    app.send(Command::OpenWorkspace(other));
    assert!(app.says("other"), "{:?}", app.texts());
    assert!(!app.has("branch-panel") && !blocks_the_app(&mut app));

    app.click("branch");
    app.send(Command::InspectFolder("/work/shop".into()));
    assert!(!app.has("rail") && !blocks_the_app(&mut app));
    app.click("leave-folder");
    assert!(app.has("rail") && !app.has("branch-panel"));
}

#[gpui_kit::test]
fn a_long_branch_name_pushes_nothing_away(cx: &mut TestAppContext) {
    for language in LANGUAGES {
        for (width, height) in SIZES {
            let mut app = open(&Fakes::default(), in_language(language), cx);
            app.show("footer-long");
            resize(&mut app, (width, height));
            let label = app.label("branch");
            assert_eq!(label.chars().count(), "Branch: ".len() + LONG, "{label}");
            let footer = app.find("footer").bounds();
            let [branch, github, version] =
                ["branch", "github", "version"].map(|id| app.find(id).bounds());
            assert!(branch.size.width <= px(280.), "{branch:?}");
            assert!(branch.size.height < footer.size.height, "{branch:?}");
            assert!(branch.right() <= github.left(), "{branch:?} {github:?}");
            assert!(github.size.width >= px(30.), "{github:?}");
            assert!(version.right() <= px(width), "{version:?}");

            app.click("branch");
            let panel = app.find("modal-panel").bounds();
            let close = app.find("close-branches").bounds();
            assert_eq!(close.size, size(px(30.), px(30.)));
            assert!(close.right() < panel.right(), "{close:?} {panel:?}");
            app.close();
        }
    }
}

#[gpui_kit::test]
fn the_question_before_leaving_stands_over_the_branch_window(cx: &mut TestAppContext) {
    let mut app = open(&Fakes::default(), Settings::default(), cx);
    app.show("branch");
    let shell = app.shell.clone();
    let ask = |leaving: Option<Leaving>, app: &mut Opened<'_>| {
        app.cx.update(|window, cx| {
            shell.update(cx, |shell, cx| shell.ask_to_leave(leaving, window, cx));
        });
        app.settle();
    };
    let question = Leaving {
        workspace: None,
        loses: Loss::DiskFull,
    };
    ask(Some(question), &mut app);
    for _ in 0..6 {
        app.press("tab");
        assert!(!app.is_focused("search-branches"));
        assert!(!app.is_focused("close-branches"));
    }
    ask(None, &mut app);
    assert!(app.is_focused("search-branches"));
}
