mod common;

use std::path::PathBuf;

use common::shop::Shop;
use common::{Fakes, Opened, open, root};
use gpui_kit::TestAppContext;
use pirap_application::ports::{AppStore as _, WatchEvent};
use pirap_domain::{Settings, Timestamp};
use pirap_ui::model::{Command, Menu};

fn send(app: &mut Opened<'_>, command: Command) {
    let outbox = app.shell.read_with(app.cx, |shell, _| shell.outbox.clone());
    app.cx.update(|_, cx| outbox.send(command, cx));
    app.settle();
}

fn choose(app: &mut Opened<'_>, folder: &str) {
    app.click("choose-folder");
    let folder = PathBuf::from(folder);
    app.cx
        .simulate_path_prompt_response(move |_| Some(vec![folder]));
    app.settle();
}

#[gpui_kit::test]
fn a_chosen_folder_is_shown_before_it_is_opened(cx: &mut TestAppContext) {
    let fakes = Fakes::default();
    fakes.add_workspace("/work/shop");
    let mut app = open(&fakes, Settings::default(), cx);
    assert!(app.says("No workspace opened yet"));
    choose(&mut app, "/work/shop");
    assert!(app.says("shop"));
    assert!(!app.has("rail"));
    app.click("leave-folder");
    assert!(app.says("No workspace opened yet"));
    choose(&mut app, "/work/shop");
    app.click("open-workspace");
    assert!(app.has("rail"));
    assert_eq!(app.label("workspace"), "Workspace: shop");
    let recent = fakes
        .app
        .load_settings()
        .expect("the memory store always loads")
        .recent_workspaces;
    assert_eq!(recent.len(), 1);
    assert_eq!(recent[0].root, root("/work/shop"));
    assert_eq!(recent[0].opened_at, Timestamp::from_millis(common::NOW));
}

#[gpui_kit::test]
fn only_a_file_this_version_can_import_is_offered(cx: &mut TestAppContext) {
    let mut app = open(&Fakes::default(), Settings::default(), cx);
    app.show("ws-found");
    assert!(app.says("Found .env to import after opening"));
    let texts = app.texts();
    assert!(!texts.iter().any(|text| text.contains("openapi")));
}

#[gpui_kit::test]
fn the_list_tells_the_day_a_folder_was_opened(cx: &mut TestAppContext) {
    const DAY: i64 = 24 * 60 * 60 * 1000;
    let mut settings = Settings::default();
    for (days, path) in [(3, "/work/old"), (1, "/work/shop"), (0, "/work/new")] {
        let opened_at = Timestamp::from_millis(common::NOW - days * DAY);
        settings.remember_workspace(root(path), opened_at);
    }
    let mut app = open(&Fakes::with(settings.clone()), settings, cx);
    for age in ["Today", "Yesterday", "3 days ago"] {
        assert!(app.says(age), "{age}: {:?}", app.texts());
    }
    let labels = app.labels();
    assert!(
        labels.contains(&"shop, /work/shop, Yesterday".to_owned()),
        "{labels:?}"
    );
}

#[gpui_kit::test]
fn a_missing_folder_can_leave_the_list(cx: &mut TestAppContext) {
    let mut settings = Settings::default();
    settings.remember_workspace(root("/work/gone"), Timestamp::from_millis(common::NOW));
    let fakes = Fakes::with(settings.clone());
    let mut app = open(&fakes, settings, cx);
    app.click(("recent", 0_usize));
    assert!(app.says("Can't open gone"));
    app.click("forget");
    assert!(app.says("No workspace opened yet"));
    let kept = fakes
        .app
        .load_settings()
        .expect("the memory store always loads");
    assert!(kept.recent_workspaces.is_empty());
}

#[gpui_kit::test]
fn another_folder_can_be_refused_without_losing_the_open_one(cx: &mut TestAppContext) {
    let fakes = Fakes::default();
    fakes.add_workspace("/work/shop");
    let mut app = open(&fakes, Settings::default(), cx);
    send(&mut app, Command::OpenWorkspace(root("/work/shop")));
    app.press("cmd-o");
    app.cx
        .simulate_path_prompt_response(|_| Some(vec![PathBuf::from("/work/nowhere")]));
    app.settle();
    assert!(app.says("Can't open nowhere"));
    send(&mut app, Command::LeaveInspection);
    assert_eq!(app.label("workspace"), "Workspace: shop");
}

#[gpui_kit::test]
fn a_dropped_file_is_not_a_workspace(cx: &mut TestAppContext) {
    let mut app = open(&Fakes::default(), Settings::default(), cx);
    let file = std::env::current_exe().expect("a test has a file");
    send(&mut app, Command::InspectFolder(file));
    assert!(
        app.texts()
            .iter()
            .any(|text| text.ends_with("is not a folder. Drop a folder instead.")),
        "{:?}",
        app.texts()
    );
}

#[gpui_kit::test]
fn an_idle_window_does_not_draw(cx: &mut TestAppContext) {
    let mut app = open(&Fakes::default(), Settings::default(), cx);
    app.show("env-list");
    app.cx.run_until_parked();
    let shell = app.shell.clone();
    let drawn = std::rc::Rc::new(std::cell::Cell::new(0));
    let count = drawn.clone();
    app.cx.update(|_, cx| {
        cx.observe(&shell, move |_, _| count.set(count.get() + 1))
            .detach();
    });
    app.cx
        .executor()
        .advance_clock(std::time::Duration::from_secs(60));
    app.cx.run_until_parked();
    assert_eq!(drawn.get(), 0);
}

#[gpui_kit::test]
fn opening_another_workspace_closes_the_first(cx: &mut TestAppContext) {
    let shop = Shop::usual();
    let other = shop.fakes.add_workspace("/work/blog");
    let mut app = shop.open(Menu::Environment, cx);
    app.write_value(0, "http://localhost:4000");
    let changed = WatchEvent::DocumentsChanged(Vec::new());
    assert_eq!(shop.workspace.watcher.send(&changed), 1);
    app.send(Command::OpenWorkspace(other));
    assert_eq!(app.label("workspace"), "Workspace: blog");
    assert!(app.says("No environments yet"));
    assert_eq!(shop.workspace.watcher.send(&changed), 0);
    assert!(shop.has_draft("main", &common::shop::dev()));
}
