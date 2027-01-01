mod common;

use common::shop::{SHOP, Shop, dev, head, staging};
use common::{Opened, WorkInBackground};
use gpui_kit::TestAppContext;
use gpui_kit::test::TestWindowExt as _;
use pirap_application::ports::{ChangesError, NotPrivate, StoreError};
use pirap_domain::{BranchKey, Head};
use pirap_ui::dev::states::{commit, root};
use pirap_ui::screens::git::model::{FilePath, GitPlace, Side};
use pirap_ui::shared::{Command, Menu};

const DEV: &str = "pirap/environments/dev.yaml";
const STAGING: &str = "pirap/environments/staging.yaml";
const MESSAGE: &str = "feat(env): add staging";
const LOCKED: &str = "Another git program is working here";
const PROBLEM: (&str, usize) = ("git-problem", 0);

fn shop() -> Shop {
    let shop = Shop::usual();
    let changes = &shop.workspace.changes;
    changes.put_committed(DEV, "name: dev\nport: 3000");
    changes.put_staged(DEV, Some("name: dev\nport: 8080"));
    changes.put_on_disk(STAGING, Some("name: staging"));
    shop
}

fn here() -> GitPlace {
    GitPlace {
        root: root(SHOP),
        branch: head("main").branch,
    }
}

fn stage(path: &'static str) -> Command {
    Command::MoveFiles {
        place: here(),
        from: Side::Unstaged,
        files: vec![FilePath::new(path)],
    }
}

fn commit_command() -> Command {
    Command::Commit {
        place: here(),
        message: MESSAGE.to_owned(),
        is_confirmed: false,
    }
}

fn send_at_once(app: &mut Opened<'_>, commands: impl IntoIterator<Item = Command>) {
    let shell = app.shell.clone();
    let outbox = shell.read_with(app.cx, |shell, _| shell.outbox.clone());
    for command in commands {
        app.cx.update(|_, cx| outbox.send(command, cx));
    }
}

fn write_a_message(app: &mut Opened<'_>) {
    app.click("commit-message");
    app.write(MESSAGE);
}

fn open_with_a_stage_that_fails<'a>(shop: &Shop, cx: &'a mut TestAppContext) -> Opened<'a> {
    let mut app = shop.open(Menu::Git, cx);
    write_a_message(&mut app);
    shop.workspace
        .changes
        .fail_next_write(ChangesError::IndexLocked);
    app
}

#[gpui_kit::test]
fn a_commit_behind_a_stage_that_fails_is_not_made(cx: &mut TestAppContext) {
    let shop = shop();
    let changes = shop.workspace.changes.clone();
    let mut app = open_with_a_stage_that_fails(&shop, cx);
    send_at_once(&mut app, [stage(STAGING), commit_command()]);
    app.settle();
    assert_eq!(changes.commit_messages(), Vec::<String>::new());
    assert_eq!(app.label(PROBLEM), LOCKED);

    app.click("commit-changes");
    assert_eq!(changes.commit_messages(), [MESSAGE]);
    assert!(!app.has(PROBLEM));
}

#[gpui_kit::test]
fn a_quit_stays_when_the_stage_before_its_commit_fails(cx: &mut TestAppContext) {
    let shop = shop();
    let mut app = open_with_a_stage_that_fails(&shop, cx);
    let commands = [stage(STAGING), commit_command(), Command::LeaveApp];
    send_at_once(&mut app, commands);
    app.cx.run_until_parked();
    assert_eq!(app.cx.windows().len(), 1);
    app.settle();
    assert!(!app.has("modal-panel"));
    assert_eq!(app.label(PROBLEM), LOCKED);
    assert!(shop.workspace.changes.commit_messages().is_empty());
}

#[gpui_kit::test]
fn the_first_failure_stays_while_the_next_files_are_staged(cx: &mut TestAppContext) {
    let shop = shop();
    let changes = shop.workspace.changes.clone();
    changes.put_on_disk(DEV, Some("name: dev\nport: 9090"));
    let mut app = open_with_a_stage_that_fails(&shop, cx);
    send_at_once(&mut app, [stage(STAGING), stage(DEV)]);
    app.settle();
    assert_eq!(app.label(PROBLEM), LOCKED);
    assert_eq!(app.label(("file-row", 0_usize)), "Staged Changes, 1 file");
    assert_eq!(app.label(("file-row", 2_usize)), "Changes, 1 file");

    send_at_once(&mut app, [stage(STAGING)]);
    app.settle();
    assert!(!app.has(PROBLEM));
    assert_eq!(app.label(("file-row", 0_usize)), "Staged Changes, 2 files");
}

fn wait_with_a_commit_behind_a_stage<'a>(
    shop: &Shop,
    message: &str,
    cx: &'a mut TestAppContext,
) -> (Opened<'a>, WorkInBackground) {
    shop.fakes.add_workspace("/work/bank");
    let changes = shop.workspace.changes.clone();
    changes.start_a_long_hook();
    let mut app = shop.open(Menu::Git, cx);
    app.click("commit-message");
    app.write(message);
    let work = WorkInBackground::start(app.cx);
    send_at_once(&mut app, [stage(STAGING), commit_command()]);
    app.wait_until("the stage runs", |_| changes.waits_for_the_hook());
    let bank = Command::OpenWorkspace(root("/work/bank"));
    send_at_once(&mut app, [bank, Command::LeaveApp]);
    (app, work)
}

#[gpui_kit::test]
fn a_quit_goes_on_when_a_workspace_drops_its_commit(cx: &mut TestAppContext) {
    let shop = shop();
    let changes = shop.workspace.changes.clone();
    let (mut app, work) = wait_with_a_commit_behind_a_stage(&shop, "", cx);
    app.wait_until("the window closes", |app| {
        app.cx.run_until_parked();
        app.cx.windows().is_empty()
    });
    changes.end_the_long_hook();
    drop(work);
    assert!(changes.commit_messages().is_empty());
}

#[gpui_kit::test]
fn a_quit_asks_about_the_message_of_a_dropped_commit(cx: &mut TestAppContext) {
    let shop = shop();
    let changes = shop.workspace.changes.clone();
    let (mut app, work) = wait_with_a_commit_behind_a_stage(&shop, MESSAGE, cx);
    app.wait_until("the message is asked about", |app| {
        app.settle();
        app.texts()
            .iter()
            .any(|text| text.starts_with("You typed a commit message for main in shop"))
    });
    assert!(!app.says("A commit is still running"));
    send_at_once(&mut app, [Command::LeaveAnyway]);
    assert!(app.cx.windows().is_empty());
    changes.end_the_long_hook();
    drop(work);
    assert!(changes.commit_messages().is_empty());
}

fn on_a_commit_with_a_hook(shop: &Shop) -> BranchKey {
    let start = commit("a41c9e2");
    let branch = BranchKey::Detached(start.clone());
    shop.workspace.git.switch_to(Head {
        branch: branch.clone(),
        commit: Some(start),
    });
    shop.workspace.changes.leave_the_index_behind();
    branch
}

#[gpui_kit::test(iterations = 20)]
fn what_a_hook_changed_is_shown_without_a_branch(cx: &mut TestAppContext) {
    let shop = shop();
    on_a_commit_with_a_hook(&shop);
    let mut app = shop.open(Menu::Git, cx);
    write_a_message(&mut app);
    app.press("cmd-enter");
    assert_eq!(shop.workspace.changes.commit_messages(), [MESSAGE]);
    let made = shop.workspace.git.last_commit().expect("it was made");
    let branch = format!("Branch: Commit {}", made.id.short());
    assert_eq!(app.label("branch"), branch);
    assert!(app.has(PROBLEM), "{:?}", app.texts());

    shop.switch_git_to("main");
    app.settle();
    assert!(!app.has(PROBLEM));
}

#[gpui_kit::test]
fn a_save_that_works_keeps_the_box_of_a_refused_one(cx: &mut TestAppContext) {
    let shop = Shop::usual();
    let mut app = shop.open(Menu::Environment, cx);
    let refuse = || {
        let refusal = StoreError::NotPrivate {
            file: "pirap/environments/dev.secret".into(),
            reason: NotPrivate::TrackedByGit,
        };
        shop.workspace.documents.fail_next(refusal);
    };
    let says_no = |app: &mut Opened<'_>| {
        app.has("git-could-take-it") && app.label("git-could-take-it").starts_with("Not saved")
    };
    app.write_value(0, "http://localhost:4000");
    refuse();
    app.click("save");
    assert!(says_no(&mut app));

    app.send(Command::ShowEnvironment(staging()));
    assert!(!says_no(&mut app));
    app.write_value(0, "http://staging.test");
    app.click("save");
    app.send(Command::ShowEnvironment(dev()));
    assert!(says_no(&mut app));
    app.click("save");
    assert!(!says_no(&mut app));
    app.write_value(0, "http://localhost:5000");
    assert!(app.says("Draft, 1 edit"));
    assert!(!says_no(&mut app));

    refuse();
    app.click("save");
    assert!(says_no(&mut app));
    app.send(Command::TakeFile(dev()));
    assert!(!app.says("Draft, 1 edit"));
    app.write_value(0, "http://localhost:6000");
    assert!(app.says("Draft, 1 edit"));
    assert!(!says_no(&mut app));
}

#[gpui_kit::test]
fn a_commit_that_waits_for_a_stage_keeps_its_message(cx: &mut TestAppContext) {
    let shop = shop();
    let changes = shop.workspace.changes.clone();
    changes.start_a_long_hook();
    let mut app = shop.open(Menu::Git, cx);
    write_a_message(&mut app);
    let work = WorkInBackground::start(app.cx);
    send_at_once(&mut app, [stage(STAGING)]);
    app.wait_until("the stage runs", |_| changes.waits_for_the_hook());
    assert!(!app.says("Committing…"));
    app.press("cmd-enter");
    assert!(app.says("Committing…"));
    app.click("commit-message");
    app.press("cmd-a");
    app.press("backspace");
    let git = app.shell.read_with(app.cx, |shell, _| shell.git.clone());
    let typed = git.read_with(app.cx, |git, cx| git.typed_messages(cx));
    assert_eq!(typed, [here()], "the box is locked");
    app.press("cmd-enter");
    changes.end_the_long_hook();
    app.wait_until("the commit is made", |app| {
        app.settle();
        !changes.commit_messages().is_empty()
    });
    drop(work);
    app.settle();
    assert_eq!(changes.commit_messages(), [MESSAGE]);
}

#[gpui_kit::test]
fn a_branch_that_moves_before_the_commit_ends_does_not_hide_its_warning(cx: &mut TestAppContext) {
    let shop = shop();
    let changes = shop.workspace.changes.clone();
    changes.start_a_long_hook();
    changes.fail_next_write(ChangesError::HeadMoved {
        commit: commit("8c1f2d0"),
        index_is_behind: true,
    });
    let mut app = shop.open(Menu::Git, cx);
    write_a_message(&mut app);
    let work = WorkInBackground::start(app.cx);
    send_at_once(&mut app, [commit_command()]);
    app.wait_until("the hook runs", |_| changes.waits_for_the_hook());
    shop.switch_git_to("work");
    app.wait_until("the branch is followed", |app| {
        app.settle();
        app.label("branch") == "Branch: work"
    });
    changes.end_the_long_hook();
    app.wait_until("the commit is told", |app| {
        app.settle();
        app.has("head-moved")
    });
    drop(work);
    assert!(app.says("The staged list may be wrong"));
}

#[gpui_kit::test]
fn a_commit_after_the_failure_was_shown_takes_its_place(cx: &mut TestAppContext) {
    let shop = shop();
    let changes = shop.workspace.changes.clone();
    changes.put_on_disk(DEV, Some("name: dev\nport: 9090"));
    let mut app = open_with_a_stage_that_fails(&shop, cx);
    send_at_once(&mut app, [stage(STAGING), stage(DEV)]);
    let step = |app: &mut Opened<'_>| {
        app.cx.executor().tick();
        app.cx.update(|window, cx| window.render_frame(cx));
    };
    app.wait_until("the failure is shown while the next file waits", |app| {
        step(app);
        app.has(PROBLEM)
    });
    send_at_once(&mut app, [commit_command()]);
    app.wait_until("the commit takes the place of the failure", |app| {
        step(app);
        app.says("Committing…") && !app.has(PROBLEM)
    });
    app.settle();
    assert_eq!(changes.commit_messages(), [MESSAGE]);
    assert!(!app.has(PROBLEM), "{:?}", app.texts());
}

#[gpui_kit::test]
fn a_read_from_before_the_commit_does_not_hide_what_a_hook_changed(cx: &mut TestAppContext) {
    let shop = shop();
    let changes = shop.workspace.changes.clone();
    let branch = on_a_commit_with_a_hook(&shop);
    let mut app = shop.open(Menu::Git, cx);
    let work = WorkInBackground::start(app.cx);
    changes.hang_the_next_read();
    send_at_once(&mut app, [Command::ReadChangesAgain]);
    app.wait_until("the read hangs", |_| changes.has_a_read_that_hangs());
    let place = GitPlace { branch, ..here() };
    send_at_once(
        &mut app,
        [Command::Commit {
            place,
            message: MESSAGE.to_owned(),
            is_confirmed: false,
        }],
    );
    app.wait_until("what the hook changed is shown", |app| {
        app.settle();
        app.has(PROBLEM)
    });
    changes.end_the_read_that_hangs();
    drop(work);
    app.settle();
    assert!(app.has(PROBLEM), "{:?}", app.texts());
}

#[gpui_kit::test]
fn a_press_that_had_to_wait_is_forgotten_when_git_is_done(cx: &mut TestAppContext) {
    let shop = shop();
    let mut app = open_with_a_stage_that_fails(&shop, cx);
    let switch = Command::SwitchBranch {
        root: root(SHOP),
        branch: "work".parse().expect("work names a branch"),
    };
    send_at_once(&mut app, [switch, stage(STAGING)]);
    app.cx.update(|window, cx| window.render_frame(cx));
    assert_eq!(app.label(PROBLEM), "Pirap is still working with git");
    app.settle();
    assert_eq!(app.label("branch"), "Branch: main");
    assert!(!app.has(PROBLEM), "{:?}", app.texts());
}
