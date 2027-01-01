mod common;

use std::path::PathBuf;

use common::shop::{SHOP, Shop, dev, head, values};
use common::{Opened, root};
use gpui_kit::TestAppContext;
use gpui_kit::test::TestWindowExt as _;
use pirap_application::ports::{DocumentStore as _, StoreError, WatchEvent};
use pirap_application::testing::{MemoryDocuments, MemoryGit, MemoryWorkspace};
use pirap_ui::shared::{Command, Menu};

const TYPED: &str = "typed-by-user";
const BASE_URL: usize = 0;
const OTHER: &str = "/work/other";
const QUIT: &str = "Quit without your latest changes?";
const LOST: &str = "Pirap could not write your drafts, because the disk is full. If you leave now, your latest changes are lost.";
const NO_NAME: &str =
    "Text you typed in dev is not in your draft yet, because its variable has no name it can use.";

fn with_a_full_disk(cx: &mut TestAppContext) -> (Shop, Opened<'_>) {
    let shop = Shop::usual();
    shop.fakes.add_workspace(OTHER);
    let mut app = shop.open(Menu::Environment, cx);
    fill_the_disk(&shop, true);
    app.click(("variable-value", BASE_URL));
    app.replace(TYPED);
    (shop, app)
}

fn fill_the_disk(shop: &Shop, is_full: bool) {
    let documents = &shop.workspace.documents;
    documents.refuse_drafts(is_full.then_some(StoreError::DiskFull));
}

fn is_in_the_draft(shop: &Shop) -> bool {
    let documents = &shop.workspace.documents;
    let draft = documents.load_draft(&head("main").branch, &dev());
    let draft = draft.expect("the drafts can be read");
    draft.is_some_and(|loaded| format!("{:?}", loaded.draft.document).contains(TYPED))
}

fn is_asked(app: &mut Opened<'_>, title: &str, about: &str) -> bool {
    app.says(title) && app.says(about) && app.is_focused("stay-here")
}

fn is_in(app: &mut Opened<'_>, folder: &str) -> bool {
    let shell = app.shell.clone();
    let shown = shell.read_with(app.cx, |shell, _| shell.workspace.root.clone());
    shown == Some(root(folder)) && app.has("rail")
}

fn has_a_window(app: &Opened<'_>) -> bool {
    !app.cx.windows().is_empty()
}

fn leave_anyway(app: &mut Opened<'_>) {
    app.press("tab");
    assert!(app.is_focused("leave-anyway"));
    app.cx.update(|window, cx| window.press("enter", cx));
    app.cx.run_until_parked();
}

fn ways_to_quit() -> [fn(&mut Opened<'_>); 3] {
    [
        |app| app.press("cmd-q"),
        |app| app.press("cmd-w"),
        |app| {
            let closes = app.cx.simulate_close();
            app.settle();
            assert!(!closes);
        },
    ]
}

#[gpui_kit::test]
fn another_workspace_waits_until_the_drafts_are_written(cx: &mut TestAppContext) {
    let (shop, mut app) = with_a_full_disk(cx);
    app.send(Command::OpenWorkspace(root(OTHER)));
    let title = "Leave shop without your latest changes?";
    assert!(is_asked(&mut app, title, LOST), "{:?}", app.texts());
    assert!(!is_in(&mut app, OTHER));

    app.click("stay-here");
    assert!(is_in(&mut app, SHOP));
    assert!(app.says(TYPED));
    assert!(!app.has("modal-panel"));

    fill_the_disk(&shop, false);
    app.send(Command::OpenWorkspace(root(OTHER)));
    assert!(is_in(&mut app, OTHER), "{:?}", app.texts());
    assert!(!app.has("modal-panel"));
    assert!(is_in_the_draft(&shop));
}

#[gpui_kit::test]
fn the_user_can_leave_the_changes_behind(cx: &mut TestAppContext) {
    let (shop, mut app) = with_a_full_disk(cx);
    app.send(Command::OpenWorkspace(root(OTHER)));
    app.click("leave-anyway");
    assert!(is_in(&mut app, OTHER));
    assert!(!app.has("modal-panel"));
    fill_the_disk(&shop, false);
    assert!(!is_in_the_draft(&shop));
}

#[gpui_kit::test]
fn the_app_asks_before_it_quits_over_unwritten_drafts(cx: &mut TestAppContext) {
    for (index, quit) in ways_to_quit().into_iter().enumerate() {
        let (_shop, mut app) = with_a_full_disk(cx);
        quit(&mut app);
        assert!(is_asked(&mut app, QUIT, LOST), "way {index}");
        assert!(has_a_window(&app));
        app.click("stay-here");
        assert!(app.says(TYPED), "way {index}");
        assert!(!app.has("modal-panel"), "way {index}");
        app.press("cmd-q");
        leave_anyway(&mut app);
        assert!(!has_a_window(&app), "way {index}");
    }
}

#[gpui_kit::test]
fn the_app_quits_at_once_when_the_drafts_are_written(cx: &mut TestAppContext) {
    for key in ["cmd-q", "cmd-w"] {
        let shop = Shop::usual();
        let mut app = shop.open(Menu::Environment, cx);
        app.click(("variable-value", BASE_URL));
        app.replace(TYPED);
        app.cx.simulate_keystrokes(key);
        assert!(!has_a_window(&app), "{key}");
        assert!(is_in_the_draft(&shop), "{key}");
    }
    let shop = Shop::usual();
    let app = shop.open(Menu::Environment, cx);
    assert!(app.cx.simulate_close());
    app.close();
}

#[gpui_kit::test]
fn a_row_without_a_name_is_not_lost_when_the_app_quits(cx: &mut TestAppContext) {
    let shop = Shop::usual();
    shop.fakes.add_workspace(OTHER);
    let mut app = shop.open(Menu::Environment, cx);
    app.click("add-variable");
    app.press("tab");
    app.write(TYPED);
    app.press("cmd-q");
    assert!(is_asked(&mut app, QUIT, NO_NAME), "{:?}", app.texts());
    app.click("stay-here");
    assert!(app.has("new-variable-name"));

    app.send(Command::OpenWorkspace(root(OTHER)));
    assert!(is_in(&mut app, OTHER), "the row waits in its workspace");
    app.press("cmd-q");
    assert!(is_asked(&mut app, QUIT, NO_NAME), "{:?}", app.texts());
}

#[gpui_kit::test]
fn a_failure_that_loses_no_text_asks_nothing(cx: &mut TestAppContext) {
    let shop = Shop::usual();
    shop.fakes.add_workspace(OTHER);
    let mut app = shop.open(Menu::Environment, cx);
    app.write_value(BASE_URL, TYPED);
    fill_the_disk(&shop, true);
    app.click("save");
    app.send(Command::OpenWorkspace(root(OTHER)));
    assert!(is_in(&mut app, OTHER));
    assert!(!app.has("modal-panel"));
}

#[gpui_kit::test]
fn the_question_lies_over_another_question(cx: &mut TestAppContext) {
    let (_shop, mut app) = with_a_full_disk(cx);
    app.press("enter");
    app.click(("environment-menu", 1_usize));
    app.click("menu-delete");
    assert!(app.is_focused("leave-delete"));
    app.press("cmd-q");
    assert!(app.is_focused("stay-here"));
    app.click("stay-here");
    assert!(app.is_focused("leave-delete"));
}

#[gpui_kit::test]
fn a_row_that_is_refused_when_the_app_quits_opens_again(cx: &mut TestAppContext) {
    let shop = Shop::usual();
    let mut app = shop.open(Menu::Environment, cx);
    app.click("add-variable");
    app.write("stripe");
    app.press("tab");
    app.write(TYPED);
    let with_the_name = [("base_url", "http://localhost:3000"), ("stripe", "theirs")];
    shop.edit_outside(&dev(), values(&with_the_name));
    app.settle();
    app.press("cmd-q");
    assert!(is_asked(&mut app, QUIT, NO_NAME), "{:?}", app.texts());
    app.click("stay-here");
    let name = app.find("new-variable-name");
    assert_eq!(name.value(), Some("stripe"));
}

#[gpui_kit::test]
fn staying_leads_out_of_the_chooser(cx: &mut TestAppContext) {
    let (_shop, mut app) = with_a_full_disk(cx);
    app.press("cmd-o");
    app.cx
        .simulate_path_prompt_response(|_| Some(vec![PathBuf::from(OTHER)]));
    app.settle();
    app.click("open-workspace");
    assert!(app.is_focused("stay-here"));
    app.click("stay-here");
    assert!(is_in(&mut app, SHOP));
}

#[gpui_kit::test]
fn a_second_try_quits_when_there_is_room_again(cx: &mut TestAppContext) {
    let (shop, mut app) = with_a_full_disk(cx);
    app.send(Command::OpenWorkspace(root(OTHER)));
    app.press("cmd-q");
    assert!(is_asked(&mut app, QUIT, LOST));
    fill_the_disk(&shop, false);
    app.cx.simulate_keystrokes("cmd-q");
    assert!(!has_a_window(&app));
    assert!(is_in_the_draft(&shop));
}

#[gpui_kit::test]
fn a_workspace_that_was_not_entered_is_closed(cx: &mut TestAppContext) {
    let shop = Shop::usual();
    let folders = [root("/work/one"), root("/work/two")];
    let others = folders.clone().map(|folder| {
        let workspace =
            MemoryWorkspace::new(MemoryDocuments::default(), MemoryGit::without_repository());
        shop.fakes.workspaces.add(folder, workspace.clone());
        workspace
    });
    let listening = || {
        others
            .each_ref()
            .map(|other| other.watcher.send(&WatchEvent::RefsChanged))
    };
    let mut app = shop.open(Menu::Environment, cx);
    fill_the_disk(&shop, true);
    app.click(("variable-value", BASE_URL));
    app.replace(TYPED);
    let [one, two] = folders;
    app.send(Command::OpenWorkspace(one));
    assert_eq!(listening(), [1, 0]);
    app.send(Command::OpenWorkspace(two));
    assert_eq!(listening(), [0, 1]);
    app.click("stay-here");
    assert_eq!(listening(), [0, 0]);
}

#[gpui_kit::test]
fn a_name_that_is_not_used_yet_is_not_lost_when_the_app_quits(cx: &mut TestAppContext) {
    let about = "The name you typed, extra, is not used yet. Press Enter in its field to use it.";
    let shop = Shop::usual();
    shop.fakes.add_workspace(OTHER);
    let mut app = shop.open(Menu::Environment, cx);
    app.click("new-environment");
    app.write("extra");
    app.press("cmd-q");
    assert!(is_asked(&mut app, QUIT, about), "{:?}", app.texts());
    app.click("stay-here");
    assert!(app.is_focused("environment-name"));
    app.send(Command::OpenWorkspace(root(OTHER)));
    assert!(is_in(&mut app, OTHER));
    app.press("cmd-q");
    assert!(is_asked(&mut app, QUIT, about), "{:?}", app.texts());
    leave_anyway(&mut app);
    assert!(!has_a_window(&app));
}

#[gpui_kit::test]
fn a_name_field_that_was_only_opened_asks_nothing(cx: &mut TestAppContext) {
    for item in [
        None,
        Some("menu-rename-environment"),
        Some("menu-duplicate"),
    ] {
        let shop = Shop::usual();
        let mut app = shop.open(Menu::Environment, cx);
        match item {
            None => app.click("new-environment"),
            Some(item) => {
                app.click(("environment-menu", 0_usize));
                app.click(item);
            }
        }
        assert!(app.is_focused("environment-name"), "{item:?}");
        app.cx.simulate_keystrokes("cmd-q");
        assert!(!has_a_window(&app), "{item:?}");
    }
}
