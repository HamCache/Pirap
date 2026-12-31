mod common;

use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use common::shop::{Shop, head};
use common::{Fakes, Opened, WorkInBackground, open, open_as_saved, open_backend, root};
use gpui_kit::TestAppContext;
use pirap_application::ports::{
    AppStore as _, Inspection, OpenWorkspace, StoreError, WatchEvent, Workspaces,
};
use pirap_application::testing::{
    CountingIds, LineCodec, MemoryDocuments, MemoryGit, MemoryWorkspace, MemoryWorkspaces,
};
use pirap_application::{App as Pirap, AppPorts};
use pirap_domain::{Settings, Timestamp, WorkspaceRoot};
use pirap_ui::desk::Backend;
use pirap_ui::shared::{Command, Menu};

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

const DAY: i64 = 24 * 60 * 60 * 1000;

fn opened_days_ago(days: i64) -> Settings {
    let mut settings = Settings::default();
    let opened_at = Timestamp::from_millis(common::NOW - days * DAY);
    settings.remember_workspace(root("/work/shop"), opened_at);
    settings
}

fn come_back(app: &mut Opened<'_>) {
    app.cx.deactivate_window();
    app.settle();
    app.cx.update(|window, _| window.activate_window());
    app.settle();
}

#[gpui_kit::test]
fn the_day_is_counted_again_when_the_user_comes_back(cx: &mut TestAppContext) {
    let settings = opened_days_ago(0);
    let fakes = Fakes::with(settings.clone());
    let mut app = open(&fakes, settings, cx);
    assert!(app.says("Today"));
    fakes.clock.advance_millis(3 * DAY);
    come_back(&mut app);
    assert!(app.says("3 days ago"), "{:?}", app.texts());
}

#[gpui_kit::test]
fn a_repaired_settings_file_brings_the_branches_too(cx: &mut TestAppContext) {
    let settings = opened_days_ago(1);
    let fakes = Fakes::with(settings.clone());
    add_on_main(&fakes, "/work/shop");
    fakes.app.break_the_settings();
    let mut app = open_as_saved(&fakes, cx);
    assert!(!app.says("shop"));
    fakes.save(&settings);
    come_back(&mut app);
    for text in ["shop", "main", "Yesterday"] {
        assert!(app.says(text), "{text}: {:?}", app.texts());
    }
}

fn add_on_main(fakes: &Fakes, path: &str) -> MemoryWorkspace {
    let git = MemoryGit::at(head("main"));
    let workspace = MemoryWorkspace::new(MemoryDocuments::default(), git);
    fakes.workspaces.add(root(path), workspace.clone());
    workspace
}

#[gpui_kit::test]
fn a_folder_that_is_gone_has_no_branch(cx: &mut TestAppContext) {
    let settings = opened_days_ago(1);
    let fakes = Fakes::with(settings.clone());
    add_on_main(&fakes, "/work/shop");
    let mut app = open(&fakes, settings, cx);
    assert!(app.says("main"));
    fakes.workspaces.remove(&root("/work/shop"));
    come_back(&mut app);
    assert!(app.says("shop"));
    assert!(!app.says("main"), "{:?}", app.texts());
}

const SLOW: &str = "/work/slow";

struct SlowFolder {
    folders: Arc<MemoryWorkspaces>,
    gate: Mutex<Option<(Sender<()>, Receiver<()>)>>,
}

impl SlowFolder {
    fn close_the_gate(&self) -> (Receiver<()>, Sender<()>) {
        let (start, has_started) = channel();
        let (ends, end) = channel();
        *self.gate.lock().expect("no test panics here") = Some((start, end));
        (has_started, ends)
    }
}

impl Workspaces for SlowFolder {
    fn folder_without_links(&self, root: &WorkspaceRoot) -> PathBuf {
        self.folders.folder_without_links(root)
    }

    fn inspect(&self, root: &WorkspaceRoot) -> Result<Inspection, StoreError> {
        if root.as_path() == Path::new(SLOW) {
            let gate = self.gate.lock().expect("no test panics here").take();
            if let Some((start, end)) = gate {
                let _ = start.send(());
                let _ = end.recv_timeout(Duration::from_secs(5));
            }
        }
        self.folders.inspect(root)
    }

    fn open(&self, root: &WorkspaceRoot) -> Result<OpenWorkspace, StoreError> {
        self.folders.open(root)
    }
}

fn come_back_during_work(app: &mut Opened<'_>) {
    app.cx.deactivate_window();
    app.cx.update(|window, _| window.activate_window());
}

#[gpui_kit::test]
fn a_slow_look_never_brings_an_older_branch_back(cx: &mut TestAppContext) {
    let mut settings = opened_days_ago(0);
    settings.remember_workspace(root(SLOW), Timestamp::from_millis(common::NOW));
    settings.remember_workspace(root("/work/shop"), Timestamp::from_millis(common::NOW));
    let fakes = Fakes::with(settings);
    let shop = add_on_main(&fakes, "/work/shop");
    add_on_main(&fakes, SLOW);
    let slow = Arc::new(SlowFolder {
        folders: fakes.workspaces.clone(),
        gate: Mutex::default(),
    });
    let started = Pirap::start(AppPorts {
        workspaces: slow.clone(),
        store: fakes.app.clone(),
        clock: fakes.clock.clone(),
        ids: Arc::new(CountingIds::default()),
        editor: fakes.editor.clone(),
        codec: Arc::new(LineCodec),
        files: fakes.files.clone(),
    });
    let backend = Backend {
        app: Arc::new(started),
        ..fakes.backend()
    };
    let mut app = open_backend(backend, cx);
    let (has_started, ends) = slow.close_the_gate();
    let work = [(); 3].map(|()| WorkInBackground::start(app.cx));
    come_back_during_work(&mut app);
    app.run_the_window_until("the first look waits", |_| has_started.try_recv().is_ok());
    shop.git.switch_to(head("feature"));
    come_back_during_work(&mut app);
    app.run_the_window_until("the second look ends", |app| {
        app.cx.update(|window, cx| {
            gpui_kit::test::TestWindowExt::render_frame(window, cx);
        });
        app.says("feature")
    });
    let _ = ends.send(());
    drop(work);
    app.settle();
    assert!(app.says("feature"), "{:?}", app.texts());
}

#[gpui_kit::test]
fn a_folder_left_while_it_opens_was_opened_today(cx: &mut TestAppContext) {
    let settings = opened_days_ago(3);
    let fakes = Fakes::with(settings.clone());
    fakes.add_workspace("/work/shop");
    fakes.add_workspace("/work/blog");
    let mut app = open(&fakes, settings, cx);
    let outbox = app.shell.read_with(app.cx, |shell, _| shell.outbox.clone());
    app.cx.update(|_, cx| {
        outbox.send(Command::OpenWorkspace(root("/work/shop")), cx);
        outbox.send(Command::InspectFolder("/work/blog".into()), cx);
    });
    app.settle();
    app.send(Command::LeaveInspection);
    let saved = fakes.saved().recent_workspaces;
    assert_eq!(saved[0].opened_at, Timestamp::from_millis(common::NOW));
    assert!(app.says("Today"), "{:?}", app.texts());
}

#[gpui_kit::test]
fn the_list_tells_the_day_a_folder_was_opened(cx: &mut TestAppContext) {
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
