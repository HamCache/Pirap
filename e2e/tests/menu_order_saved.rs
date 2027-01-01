mod support;
#[path = "../../packages/ui/tests/common/mod.rs"]
mod window;

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{TestAppContext, point, px};
use pirap_application::testing::{
    FakeUsage, ManualClock, RecordingBrowser, RecordingClipboard, send_ports,
};
use pirap_domain::{RailMenu, Theme, Timestamp, WorkspaceRoot};
use pirap_ui::desk::Backend;
use pirap_ui::shared::{Command, Menu};

use RailMenu::{Environment, Flows, Git, History, LoadTest, Mcp, Nfts, Request};
use support::{TestFolder, commit_all, files_below, git, start, write};
use window::pages::FakePages;
use window::{NOW, Opened, open_backend};

const DEV: &str = "pirap/environments/dev.yaml";
const SETTINGS: &str = "settings.yaml";
const GIT_THEN_MCP: [RailMenu; 8] = [
    Git,
    Mcp,
    Request,
    Flows,
    Nfts,
    LoadTest,
    History,
    Environment,
];

fn workspace(name: &str) -> TestFolder {
    let folder = TestFolder::new(name);
    git(folder.path(), &["init", "-q", "-b", "main"]);
    write(folder.path(), DEV, "pirap: 1\nvariables: []\n");
    drop(support::open(
        &start(TestFolder::new("other-app").path()),
        folder.path(),
    ));
    commit_all(folder.path(), "start");
    folder
}

fn root(folder: &TestFolder) -> WorkspaceRoot {
    WorkspaceRoot::new(folder.path()).expect("a test folder is absolute")
}

fn open<'a>(
    app_folder: &TestFolder,
    workspace: &TestFolder,
    cx: &'a mut TestAppContext,
) -> Opened<'a> {
    cx.executor().allow_parking();
    cx.update(|cx| cx.set_reduce_motion(true));
    let backend = Backend {
        app: Arc::new(start(app_folder.path())),
        clock: Arc::new(ManualClock::at(Timestamp::from_millis(NOW))),
        clipboard: Arc::new(RecordingClipboard::default()),
        browser: Arc::new(RecordingBrowser::default()),
        usage: Arc::new(FakeUsage::default()),
        sending: send_ports(),
        pages: Rc::new(FakePages::default()),
        draw_svg: Arc::new(pirap_ui::screens::request::draw_svg),
        settings_file: app_folder.join(SETTINGS),
        licences: None,
        version: "0.1.0".into(),
    };
    let mut app = open_backend(backend, cx);
    enter(&mut app, workspace);
    app
}

fn enter(app: &mut Opened<'_>, workspace: &TestFolder) {
    app.send(Command::OpenWorkspace(root(workspace)));
    let name = workspace.path().file_name().unwrap_or_default();
    let label = format!("Workspace: {}", name.to_string_lossy());
    app.run_the_window_until("the workspace opens", |app| {
        app.has("workspace") && app.label("workspace") == label
    });
    app.settle();
}

fn quit(app: Opened<'_>) {
    let desk = app.desk.clone();
    desk.update(app.cx, |desk, cx| desk.finish(cx));
    app.close();
}

fn id(menu: RailMenu) -> (&'static str, usize) {
    ("menu", Menu::from(menu) as usize)
}

fn seen(app: &mut Opened<'_>) -> [RailMenu; 8] {
    let mut menus = RailMenu::ALL;
    menus.sort_by_key(|menu| f32::from(app.find(id(*menu)).bounds().top()) as i64);
    let lowest = app.find(id(menus[7])).bounds().bottom();
    let settings = app.find(("menu", Menu::Settings as usize)).bounds();
    assert!(settings.top() > lowest, "Settings stays last");
    for (place, menu) in menus.into_iter().enumerate() {
        app.press("cmd-,");
        app.press(&format!("cmd-{}", place + 1));
        assert_eq!(app.menu(), Menu::from(menu));
    }
    menus
}

fn drag_to_the_top(app: &mut Opened<'_>, menu: RailMenu) {
    let from = app.find(id(menu)).bounds().center();
    app.cx
        .update(|window, cx| window.drag(from, point(px(40.), px(60.)), cx));
    app.settle();
}

fn content(folder: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let files = files_below(folder).into_iter();
    files
        .map(|file| {
            let bytes = fs::read(&file).expect("a file of the test is readable");
            (file, bytes)
        })
        .collect()
}

#[gpui_kit::test]
fn the_order_is_the_same_after_a_restart_and_in_another_workspace(cx: &mut TestAppContext) {
    let app_folder = TestFolder::new("app");
    let (first, second) = (workspace("first"), workspace("second"));
    let mut app = open(&app_folder, &first, cx);
    assert_eq!(seen(&mut app), RailMenu::ALL);
    assert!(!written(&app_folder).contains("menu_order"));
    let before = [&first, &second].map(|folder| content(folder.path()));

    drag_to_the_top(&mut app, Mcp);
    drag_to_the_top(&mut app, Git);
    app.run_the_window_until("the order is on disk", |_| {
        written(&app_folder).contains("menu_order:\n- git\n- mcp\n- request\n")
    });
    assert_eq!(seen(&mut app), GIT_THEN_MCP);
    let after = [&first, &second].map(|folder| content(folder.path()));
    assert_eq!(before, after, "the order is not a file of the workspace");

    enter(&mut app, &second);
    assert_eq!(seen(&mut app), GIT_THEN_MCP);
    quit(app);

    for folder in [&first, &second] {
        let mut again = open(&app_folder, folder, cx);
        assert_eq!(seen(&mut again), GIT_THEN_MCP);
        quit(again);
        let status = git(folder.path(), &["status", "--short"]);
        assert_eq!(String::from_utf8_lossy(&status), "");
        for (file, bytes) in content(folder.path()) {
            let text = String::from_utf8_lossy(&bytes).into_owned();
            assert!(!text.contains("menu_order"), "{}", file.display());
        }
    }
}

fn written(app_folder: &TestFolder) -> String {
    fs::read_to_string(app_folder.join(SETTINGS)).unwrap_or_default()
}

#[gpui_kit::test]
fn every_settings_file_gives_eight_menus_once(cx: &mut TestAppContext) {
    let folder = workspace("read");
    let without_flows_and_git = [
        Mcp,
        Flows,
        Environment,
        History,
        LoadTest,
        Nfts,
        Git,
        Request,
    ];
    for (name, order, wanted) in [
        ("no order", "", RailMenu::ALL),
        (
            "a name twice",
            "menu_order: [git, mcp, git, request, flows, mcp, nfts, load_test, history, environment]\n",
            GIT_THEN_MCP,
        ),
        (
            "an unknown name",
            "menu_order: [git, teams, mcp, settings, 7, request, flows, nfts, load_test, history, environment]\n",
            GIT_THEN_MCP,
        ),
        (
            "missing menus",
            "menu_order: [mcp, environment, history, load_test, nfts, request]\n",
            without_flows_and_git,
        ),
        ("an empty list", "menu_order: []\n", RailMenu::ALL),
        ("no list", "menu_order:\n", RailMenu::ALL),
    ] {
        let app_folder = TestFolder::new("app");
        let text = format!("pirap: 1\ntheme: dark\nsidebar_width: 301\n{order}");
        write(app_folder.path(), SETTINGS, &text);
        let mut app = open(&app_folder, &folder, cx);
        assert_eq!(seen(&mut app), wanted, "{name}");
        let settings = app.desk.read_with(app.cx, |desk, _| desk.settings());
        assert_eq!(settings.sidebar_width.pixels(), 301, "{name}");
        drag_to_the_top(&mut app, wanted[7]);
        quit(app);

        let mut moved = wanted;
        moved.rotate_right(1);
        let mut again = open(&app_folder, &folder, cx);
        assert_eq!(seen(&mut again), moved, "{name}");
        quit(again);
        assert!(
            written(&app_folder).contains("sidebar_width: 301"),
            "{name}"
        );
    }
}

#[gpui_kit::test]
fn a_menu_of_a_newer_pirap_keeps_its_place(cx: &mut TestAppContext) {
    let (app_folder, folder) = (TestFolder::new("app"), workspace("newer"));
    let first = "menu_order:\n- request\n- teams\n- flows\n- nfts\n- load_test\n- history\n- environment\n- git\n- mcp\n- later\n";
    write(app_folder.path(), SETTINGS, &format!("pirap: 1\n{first}"));
    let mut app = open(&app_folder, &folder, cx);
    assert_eq!(seen(&mut app), RailMenu::ALL);
    app.send(Command::SwitchTheme(Theme::Dark));
    app.run_the_window_until("the theme is on disk", |_| {
        written(&app_folder).contains("theme: dark")
    });
    assert!(written(&app_folder).contains(first));

    drag_to_the_top(&mut app, Git);
    app.run_the_window_until("the order is on disk", |_| {
        written(&app_folder).contains("menu_order:\n- git\n")
    });
    let moved = "menu_order:\n- git\n- teams\n- request\n- flows\n- nfts\n- load_test\n- history\n- environment\n- mcp\n- later\n";
    assert!(
        written(&app_folder).contains(moved),
        "{}",
        written(&app_folder)
    );
    quit(app);
}
