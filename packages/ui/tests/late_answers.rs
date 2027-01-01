mod common;

use std::num::NonZeroU32;
use std::path::PathBuf;

use common::shop::{Shop, dev, env_file, staging};
use common::{Opened, root};
use gpui_kit::TestAppContext;
use gpui_kit::test::TestWindowExt as _;
use pirap_application::ports::{ExternalFileError, StoreError, WatchEvent};
use pirap_application::testing::{MemoryDocuments, MemoryGit, MemoryWorkspace};
use pirap_domain::env_file::ExportFormat;
use pirap_domain::{HistoryLimits, WorkspaceRoot};
use pirap_ui::screens::environment::model::EnvironmentNotice;
use pirap_ui::screens::settings::model::{SettingsModel, Stored};
use pirap_ui::shared::{Command, Menu};

const STAGING: &str = "https://staging.test";
const LOG: usize = 1;
const WAITS: &str = "dev is not saved yet. Open it to answer a question first.";

fn send(app: &mut Opened<'_>, command: Command) {
    let outbox = app.shell.read_with(app.cx, |shell, _| shell.outbox.clone());
    app.cx.update(|_, cx| outbox.send(command, cx));
}

fn go_to(app: &mut Opened<'_>, menu: Menu) {
    let shell = app.shell.clone();
    app.cx
        .update(|_, cx| shell.update(cx, |shell, cx| shell.show(menu, cx)));
}

fn is_free(app: &mut Opened<'_>) -> bool {
    let shell = app.shell.clone();
    !app.has("modal-panel") && !shell.read_with(app.cx, |shell, cx| shell.has_modal(cx))
}

fn notice(app: &mut Opened<'_>) -> Option<EnvironmentNotice> {
    let shell = app.shell.clone();
    let screen = shell.read_with(app.cx, |shell, _| shell.environment.clone());
    screen.read_with(app.cx, |screen, _| screen.model.notice.clone())
}

fn settings(app: &mut Opened<'_>) -> SettingsModel {
    let shell = app.shell.clone();
    let screen = shell.read_with(app.cx, |shell, _| shell.settings.clone());
    screen.read_with(app.cx, |screen, _| screen.model.clone())
}

fn click_before_the_answers(app: &mut Opened<'_>, id: &'static str) {
    app.cx.update(|window, cx| {
        window.render_frame(cx);
        window.click(id, cx);
    });
}

fn with_history(cx: &mut TestAppContext) -> (Shop, WorkspaceRoot, Opened<'_>) {
    let shop = Shop::usual();
    let blog = shop.fakes.add_workspace("/work/blog");
    let mut app = shop.open(Menu::Environment, cx);
    app.write_value(LOG, "debug");
    app.click("save");
    app.click(("menu", Menu::Settings as usize));
    app.click(("settings-page", 1_usize));
    app.pick("clearing", 3);
    assert!(settings(&mut app).clears.is_some_and(|it| it.entries > 0));
    (shop, blog, app)
}

fn with_a_value_to_ask_about(cx: &mut TestAppContext) -> (Shop, Opened<'_>) {
    let shop = Shop::usual();
    let mut app = shop.open(Menu::Environment, cx);
    app.write_value(LOG, "sk_live_51demoNOTREAL00000000");
    (shop, app)
}

fn export_dev(file: &str) -> Command {
    Command::Export {
        document: dev(),
        format: ExportFormat::Dotenv,
        with_secrets: false,
        file: PathBuf::from(file),
    }
}

#[gpui_kit::test]
fn the_user_is_brought_to_the_question_of_a_save(cx: &mut TestAppContext) {
    type Elsewhere = fn(&mut Opened<'_>);
    let places: [Elsewhere; 2] = [
        |app| go_to(app, Menu::History),
        |app| send(app, Command::ShowEnvironment(staging())),
    ];
    for leave in places {
        let (_shop, mut app) = with_a_value_to_ask_about(cx);
        send(&mut app, Command::SaveEnvironment(dev()));
        leave(&mut app);
        app.settle();
        assert_eq!(app.menu(), Menu::Environment);
        assert!(app.is_focused("label-and-save"));
        assert!(!app.says(STAGING));
        app.click("leave-guard");
        assert!(is_free(&mut app));
        app.close();
    }
}

#[gpui_kit::test]
fn the_question_waits_while_the_user_is_busy(cx: &mut TestAppContext) {
    type Work = fn(&mut Opened<'_>);
    let works: [(Work, Work); 3] = [
        (
            |app| {
                send(app, Command::ShowEnvironment(staging()));
                send(app, Command::AskToDelete(staging()));
            },
            |app| app.click("leave-delete"),
        ),
        (
            |app| send(app, Command::InspectFolder(PathBuf::from("/work/other"))),
            |app| app.click("leave-folder"),
        ),
        (
            |app| {
                send(app, Command::ShowEnvironment(staging()));
                click_before_the_answers(app, "new-environment");
            },
            |app| app.press("escape"),
        ),
    ];
    for (index, (start, end)) in works.into_iter().enumerate() {
        let (shop, mut app) = with_a_value_to_ask_about(cx);
        shop.fakes.add_workspace("/work/other");
        start(&mut app);
        app.settle();
        app.send(Command::SaveEnvironment(dev()));
        assert!(!app.has("label-and-save"), "work {index}");
        assert_eq!(app.label("toast"), WAITS, "work {index}");
        end(&mut app);
        app.click(("environment", 0_usize));
        assert!(app.is_focused("label-and-save"), "work {index}");
        assert!(!app.has("toast"), "work {index}");
        app.close();
    }
}

#[gpui_kit::test]
fn an_answer_is_shown_where_it_belongs(cx: &mut TestAppContext) {
    let shop = Shop::usual();
    let mut app = shop.open(Menu::Environment, cx);
    app.write_value(LOG, "debug");
    send(&mut app, Command::SaveEnvironment(dev()));
    send(&mut app, Command::ShowEnvironment(staging()));
    app.settle();
    assert!(app.says(STAGING));
    assert_eq!(notice(&mut app), None);
    app.send(Command::ShowEnvironment(dev()));
    assert!(matches!(
        notice(&mut app),
        Some(EnvironmentNotice::Saved(_))
    ));
}

#[gpui_kit::test]
fn a_question_about_another_branch_is_dropped(cx: &mut TestAppContext) {
    let (shop, mut app) = with_a_value_to_ask_about(cx);
    app.click("save");
    assert!(app.is_focused("label-and-save"));
    shop.switch_git_to("feature");
    app.settle();
    assert!(is_free(&mut app));
}

#[gpui_kit::test]
fn an_export_that_was_left_opens_nothing(cx: &mut TestAppContext) {
    let shop = Shop::usual();
    let mut app = shop.open(Menu::Environment, cx);
    let prepare = Command::PrepareExport {
        document: dev(),
        format: ExportFormat::Dotenv,
        with_secrets: false,
    };
    send(&mut app, prepare);
    go_to(&mut app, Menu::History);
    app.settle();
    assert!(is_free(&mut app));
    app.press("cmd-6");
    assert_eq!(app.menu(), Menu::Environment);
    assert!(is_free(&mut app));
}

#[gpui_kit::test]
fn an_export_that_fails_after_cancel_is_told(cx: &mut TestAppContext) {
    let shop = Shop::usual();
    let mut app = shop.open(Menu::Environment, cx);
    app.click("export");
    shop.fakes.files.fail_next(ExternalFileError::DiskFull);
    send(&mut app, export_dev("/out/dev.env"));
    send(&mut app, Command::LeaveExport);
    app.settle();
    let told = "The disk that holds /out is full. No file was created. Choose another folder.";
    assert_eq!(app.label("toast"), told);
}

#[gpui_kit::test]
fn a_late_export_leaves_the_next_one_open(cx: &mut TestAppContext) {
    for fails in [false, true] {
        let shop = Shop::usual();
        let mut app = shop.open(Menu::Environment, cx);
        app.click("export");
        if fails {
            shop.fakes.files.fail_next(ExternalFileError::DiskFull);
        }
        send(&mut app, export_dev("/out/dev.env"));
        send(&mut app, Command::LeaveExport);
        click_before_the_answers(&mut app, "export");
        app.settle();
        assert!(app.has("choose-destination"), "fails: {fails}");
        assert!(!app.has("export-problem"), "fails: {fails}");
        assert_eq!(app.has("toast"), fails);
        app.close();
    }
}

#[gpui_kit::test]
fn a_question_before_a_delete_is_dropped_when_the_user_left(cx: &mut TestAppContext) {
    let shop = Shop::usual();
    let mut app = shop.open(Menu::Environment, cx);
    send(&mut app, Command::AskToDelete(staging()));
    go_to(&mut app, Menu::History);
    app.settle();
    assert!(is_free(&mut app));
    app.press("cmd-6");
    assert!(is_free(&mut app));
}

#[gpui_kit::test]
fn the_folder_chooser_covers_no_question(cx: &mut TestAppContext) {
    let (shop, mut app) = with_a_value_to_ask_about(cx);
    shop.fakes.add_workspace("/work/other");
    send(
        &mut app,
        Command::InspectFolder(PathBuf::from("/work/other")),
    );
    app.settle();
    assert!(app.has("leave-folder"));
    app.send(Command::SaveEnvironment(dev()));
    assert!(is_free(&mut app));
    app.click("leave-folder");
    assert!(app.is_focused("label-and-save"));
}

#[gpui_kit::test]
fn cancel_drops_a_folder_that_is_still_opening(cx: &mut TestAppContext) {
    let shop = Shop::usual();
    let blog = root("/work/blog");
    let git = MemoryGit::without_repository();
    let workspace = MemoryWorkspace::new(MemoryDocuments::default(), git);
    shop.fakes.workspaces.add(blog.clone(), workspace.clone());
    let mut app = shop.open(Menu::Environment, cx);
    app.send(Command::InspectFolder(blog.as_path().to_owned()));
    send(&mut app, Command::OpenWorkspace(blog.clone()));
    click_before_the_answers(&mut app, "leave-folder");
    app.settle();
    assert_eq!(app.label("workspace"), "Workspace: shop");
    assert!(app.has("rail"));
    assert_eq!(workspace.watcher.send(&WatchEvent::RefsChanged), 0);

    app.send(Command::OpenWorkspace(blog));
    assert_eq!(app.label("workspace"), "Workspace: blog");
}

#[gpui_kit::test]
fn the_folder_that_was_chosen_last_is_the_one_shown(cx: &mut TestAppContext) {
    let shop = Shop::usual();
    let blog = shop.fakes.add_workspace("/work/blog");
    let other = shop.fakes.add_workspace("/work/other");
    let mut app = shop.open(Menu::Environment, cx);
    send(&mut app, Command::OpenWorkspace(blog));
    send(&mut app, Command::InspectFolder(other.as_path().to_owned()));
    app.settle();
    assert!(app.has("leave-folder"));
    app.click("leave-folder");
    assert_eq!(app.label("workspace"), "Workspace: shop");
}

#[gpui_kit::test(iterations = 60)]
fn a_new_limit_is_asked_about_in_the_workspace_on_screen(cx: &mut TestAppContext) {
    let (shop, blog, mut app) = with_history(cx);
    shop.fakes.clock.advance_millis(3 * 86_400_000);
    app.click("history-days");
    app.replace("1");
    send(&mut app, Command::OpenWorkspace(blog));
    app.cx.simulate_keystrokes("enter");
    app.settle();
    let model = settings(&mut app);
    assert_eq!(model.workspace.as_deref(), Some("blog"));
    assert_eq!(model.lower, None);
    let days = app.find("history-days").value().map(str::to_owned);
    assert_eq!(days, Some(model.limits.days.to_string()));
}

#[gpui_kit::test]
fn a_question_before_clearing_ends_with_its_workspace(cx: &mut TestAppContext) {
    let (_shop, blog, mut app) = with_history(cx);
    send(&mut app, Command::OpenWorkspace(blog));
    click_before_the_answers(&mut app, "clear-history");
    app.settle();
    assert_eq!(app.label("workspace"), "Workspace: blog");
    assert!(is_free(&mut app));
}

#[gpui_kit::test]
fn the_history_of_the_next_workspace_is_measured(cx: &mut TestAppContext) {
    let (shop, blog, mut app) = with_history(cx);
    let before = settings(&mut app);
    app.send(Command::OpenWorkspace(blog));
    assert_eq!(settings(&mut app).clears, Some(Stored::default()));
    app.send(Command::OpenWorkspace(shop.root.clone()));
    let after = settings(&mut app);
    assert_eq!((after.stored, after.clears), (before.stored, before.clears));
}

#[gpui_kit::test]
fn one_question_is_on_screen_at_a_time(cx: &mut TestAppContext) {
    let (_shop, mut app) = with_a_value_to_ask_about(cx);
    app.click("export");
    app.send(Command::SaveEnvironment(dev()));
    assert!(app.has("choose-destination"));
    assert!(!app.has("label-and-save"));
    app.click("leave-export");
    assert!(app.is_focused("label-and-save"));
}

#[gpui_kit::test]
fn a_save_that_fails_elsewhere_is_told(cx: &mut TestAppContext) {
    let shop = Shop::usual();
    let mut app = shop.open(Menu::Environment, cx);
    app.write_value(LOG, "debug");
    shop.workspace.documents.fail_next(StoreError::DiskFull);
    send(&mut app, Command::SaveEnvironment(dev()));
    send(&mut app, Command::ShowEnvironment(staging()));
    app.settle();
    assert!(app.says(STAGING));
    assert!(app.has("toast"));
}

#[gpui_kit::test(iterations = 60)]
fn a_save_of_another_branch_is_not_told_here(cx: &mut TestAppContext) {
    let shop = Shop::usual();
    let mut app = shop.open(Menu::Environment, cx);
    app.write_value(LOG, "debug");
    send(&mut app, Command::SaveEnvironment(dev()));
    shop.switch_git_to("feature");
    app.settle();
    assert_eq!(notice(&mut app), None);
}

#[gpui_kit::test(iterations = 60)]
fn what_was_deleted_is_told_in_its_own_workspace(cx: &mut TestAppContext) {
    let (shop, blog, mut app) = with_history(cx);
    shop.fakes.clock.advance_millis(3 * 86_400_000);
    let limits = HistoryLimits {
        days: NonZeroU32::MIN,
        ..HistoryLimits::default()
    };
    send(&mut app, Command::OpenWorkspace(blog));
    send(&mut app, Command::LowerLimits(limits));
    app.settle();
    let model = settings(&mut app);
    assert_eq!(model.workspace.as_deref(), Some("blog"));
    assert_eq!(model.cleared, None);
}

#[gpui_kit::test]
fn a_late_import_leaves_the_next_one_open(cx: &mut TestAppContext) {
    let shop = Shop::usual();
    let mut app = shop.open(Menu::Environment, cx);
    shop.fakes.files.put(env_file(), "PORT=4000");
    app.click("import");
    assert!(app.says("Import 1 variable"));
    send(&mut app, Command::Import);
    send(&mut app, Command::LeaveImport);
    click_before_the_answers(&mut app, "import");
    app.settle();
    assert!(app.has("leave-import"));
    assert_eq!(shop.on_disk(&dev()).len(), 3);
}

#[gpui_kit::test]
fn a_branch_switch_under_save_and_close_keeps_the_tab_of_the_other_branch(cx: &mut TestAppContext) {
    use common::requests::{in_orders, open_requests, shop};
    let shop = shop();
    let list = in_orders("list");
    let mut app = open_requests(&shop, cx);
    app.click_row("Orders");
    let row = app.row("List");
    app.click_twice(("request", row));
    shop.switch_git_to("feature");
    app.settle();
    let row = app.row("List");
    app.click_twice(("request", row));
    shop.switch_git_to("main");
    app.settle();
    app.change_url("http://shop.test/mine");
    app.press("cmd-w");
    click_before_the_answers(&mut app, "save-and-close");
    let documents = shop.workspace.documents.clone();
    let is_written = || {
        use pirap_application::ports::DocumentStore as _;
        let stored = documents
            .load(&list)
            .expect("the request is there")
            .document;
        matches!(stored, pirap_domain::Document::Request(kept) if kept.url.ends_with("/mine"))
    };
    while !is_written() {
        assert!(app.cx.background_executor.tick(), "nothing writes the file");
    }
    shop.switch_git_to("feature");
    app.settle();
    assert_eq!(app.tabs(), ["GET List*"]);
}
