mod common;

use std::time::{Duration, Instant};

use common::shop::{SHOP, Shop, head, values};
use common::{Fakes, NOW, Opened, WorkInBackground, open, open_as_saved, thai};
use gpui_kit::TestAppContext;
use gpui_kit::test::{TestEventExt as _, TestWindowExt as _};
use pirap_application::ports::{ChangesError, GitError, PrivateFile, StoreError};
use pirap_application::testing::{MemoryChanges, MemoryDocuments, MemoryGit, MemoryWorkspace};
use pirap_domain::{
    BranchInfo, BranchKey, CannotConvert, ChangeKind as Kind, ChangeList, CommitInfo, FileDiff,
    FilesLayout, Head, LanguageCode, Operation, RawText, Settings, Timestamp,
};
use pirap_ui::dev::states::{STATES, branch_name, commit, root};
use pirap_ui::screens::GitTab;
use pirap_ui::screens::git::model::{
    ChangeKind, ChangedFile, ChangedFiles, ChangesView, FileChoice, FilePath, GitModel, GitPlace,
    Side,
};
use pirap_ui::shared::{Command, Menu};

const ROWS_AT_MOST: usize = 60;

fn place(folder: &str, branch: &str) -> GitPlace {
    GitPlace {
        root: root(folder),
        branch: BranchKey::Named(branch_name(branch)),
    }
}

fn changed(path: String) -> ChangedFile {
    ChangedFile {
        path: FilePath::new(path),
        kind: ChangeKind::Modified,
        renamed_from: None,
    }
}

fn model(place: GitPlace, unstaged: Vec<ChangedFile>) -> GitModel {
    GitModel {
        place: Some(place),
        view: ChangesView::Ready,
        files: ChangedFiles::new(vec![changed("pirap/a.yaml".to_owned())], unstaged),
        ..GitModel::default()
    }
}

fn set(app: &mut Opened<'_>, model: GitModel) {
    let git = app.shell.read_with(app.cx, |shell, _| shell.git.clone());
    app.cx
        .update(|window, cx| git.update(cx, |git, cx| git.set(model, window, cx)));
    app.settle();
}

fn rows(app: &mut Opened<'_>) -> Vec<String> {
    (0..ROWS_AT_MOST)
        .map_while(|index| {
            app.has(("file-row", index))
                .then(|| app.label(("file-row", index)))
        })
        .collect()
}

fn moved(app: &mut Opened<'_>, act: impl FnOnce(&mut Opened<'_>)) -> Vec<(Side, Vec<String>)> {
    let sent = app.sent();
    act(app);
    let commands = sent.take().into_iter();
    commands
        .filter_map(|command| match command {
            Command::MoveFiles { from, files, .. } => {
                let files = files.iter().map(|file| file.as_str().to_owned());
                Some((from, files.collect()))
            }
            _ => None,
        })
        .collect()
}

fn press_the_mover(app: &mut Opened<'_>, row: usize) {
    let over = app.find(("file-row", row)).bounds().center();
    app.cx
        .update(|window, cx| window.pointer_move(over, None, cx));
    app.settle();
    app.click(("move", row));
}

fn commits(app: &mut Opened<'_>, act: impl FnOnce(&mut Opened<'_>)) -> Vec<(GitPlace, String)> {
    let sent = app.sent();
    act(app);
    let commands = sent.take().into_iter();
    commands
        .filter_map(|command| match command {
            Command::Commit { place, message, .. } => Some((place, message)),
            _ => None,
        })
        .collect()
}

fn type_a_message(app: &mut Opened<'_>, message: &str) {
    app.click("commit-message");
    app.write(message);
}

#[gpui_kit::test]
fn the_git_menu_sits_between_environment_and_mcp(cx: &mut TestAppContext) {
    let mut app = open(&Fakes::default(), Settings::default(), cx);
    app.show("env-list");
    for (keys, menu) in [
        ("cmd-6", Menu::Environment),
        ("cmd-7", Menu::Git),
        ("cmd-8", Menu::Mcp),
    ] {
        app.press(keys);
        assert_eq!(app.menu(), menu, "{keys}");
    }
}

#[gpui_kit::test]
fn the_files_start_as_a_list_and_the_choice_of_a_tree_is_kept(cx: &mut TestAppContext) {
    let fakes = Fakes::default();
    let mut app = open(&fakes, Settings::default(), cx);
    app.show("git-changes");
    let listed = [
        "Staged Changes, 3 files",
        ".gitignore, Modified",
        "dev.yaml, pirap/environments, Modified",
        "staging.yaml, pirap/environments, New",
        "Changes, 2 files",
        "old-cart.yaml, pirap/collections, Deleted",
        "create-order.yaml, pirap/collections/orders, Modified",
        "1 draft is not saved",
    ];
    assert_eq!(rows(&mut app), listed);

    app.click("files-layout");
    let as_a_tree = [
        "Staged Changes, 3 files",
        "pirap/environments",
        "dev.yaml, pirap/environments, Modified",
        "staging.yaml, pirap/environments, New",
        ".gitignore, Modified",
        "Changes, 2 files",
        "pirap/collections",
        "orders",
        "create-order.yaml, pirap/collections/orders, Modified",
        "old-cart.yaml, pirap/collections, Deleted",
        "1 draft is not saved",
    ];
    assert_eq!(rows(&mut app), as_a_tree);
    assert_eq!(fakes.saved().changed_files, FilesLayout::Tree);
    app.close();

    let mut app = open_as_saved(&fakes, cx);
    app.show("git-changes");
    assert_eq!(rows(&mut app), as_a_tree);
    app.click("files-layout");
    assert_eq!(rows(&mut app), listed);
    assert_eq!(fakes.saved().changed_files, FilesLayout::List);
}

#[gpui_kit::test]
fn one_press_moves_the_file_the_folder_or_the_whole_side_once(cx: &mut TestAppContext) {
    let mut app = open(&Fakes::default(), Settings::default(), cx);
    app.show("git-tree");
    let staged = |files: &[&str]| {
        let files = files.iter().map(|file| (*file).to_owned()).collect();
        vec![(Side::Staged, files)]
    };
    let dev = "pirap/environments/dev.yaml";
    let staging = "pirap/environments/staging.yaml";
    let mut press = |row: usize| moved(&mut app, |app| press_the_mover(app, row));
    assert_eq!(press(2), staged(&[dev]));
    assert_eq!(press(1), staged(&[dev, staging]));
    assert_eq!(press(0), staged(&[".gitignore", dev, staging]));
    assert_eq!(
        press(6),
        [(
            Side::Unstaged,
            vec![
                "pirap/collections/old-cart.yaml".to_owned(),
                "pirap/collections/orders/create-order.yaml".to_owned(),
            ]
        )]
    );
}

#[gpui_kit::test]
fn the_move_button_does_not_open_the_file(cx: &mut TestAppContext) {
    let mut app = open(&Fakes::default(), Settings::default(), cx);
    app.show("git-changes");
    let sent = app.sent();
    press_the_mover(&mut app, 3);
    assert!(matches!(
        sent.take().as_slice(),
        [Command::MoveFiles { .. }]
    ));
    app.click(("file-row", 3_usize));
    let commands = sent.take();
    let [Command::ShowChange { choice, .. }] = commands.as_slice() else {
        panic!("a click opens the file, but {commands:?} came");
    };
    let staging = FileChoice {
        side: Side::Staged,
        path: FilePath::new("pirap/environments/staging.yaml"),
    };
    assert_eq!(*choice, staging);
}

#[gpui_kit::test]
fn the_keys_walk_the_tree_fold_it_and_move_its_files(cx: &mut TestAppContext) {
    let mut app = open(&Fakes::default(), Settings::default(), cx);
    app.show("git-tree");
    let all = rows(&mut app).len();
    app.click(("file-row", 2_usize));
    assert!(app.is_focused("changed-files"));

    app.press("left");
    app.press("left");
    assert_eq!(rows(&mut app).len(), all - 2);
    let folder = moved(&mut app, |app| app.press("shift-enter"));
    assert_eq!(folder.len(), 1);
    assert_eq!(folder[0].1.len(), 2);

    app.press("right");
    assert_eq!(rows(&mut app).len(), all);
    app.press("right");
    app.press("down");
    let sent = app.sent();
    app.press("enter");
    app.press("space");
    let opened = sent.take().into_iter().filter_map(|command| match command {
        Command::ShowChange { choice, .. } => Some(choice.path.as_str().to_owned()),
        _ => None,
    });
    let staging = "pirap/environments/staging.yaml".to_owned();
    assert_eq!(opened.collect::<Vec<_>>(), [staging.clone(), staging]);

    app.press("home");
    assert_eq!(
        moved(&mut app, |app| app.press("shift-enter"))[0].1.len(),
        3
    );
    app.press("end");
    app.press("up");
    let last = moved(&mut app, |app| app.press("shift-enter"));
    let old_cart = "pirap/collections/old-cart.yaml".to_owned();
    assert_eq!(last, [(Side::Unstaged, vec![old_cart])]);
}

#[gpui_kit::test]
fn a_commit_needs_a_message_and_says_so(cx: &mut TestAppContext) {
    let mut app = open(&Fakes::default(), Settings::default(), cx);
    app.show("git-changes");
    let nothing = commits(&mut app, |app| app.click("commit-changes"));
    assert_eq!(nothing, []);
    assert_eq!(app.label("commit-missing"), "Type a commit message first");

    type_a_message(&mut app, "feat(env): add staging");
    assert!(!app.has("commit-missing"));
    let one = commits(&mut app, |app| app.press("cmd-enter"));
    let messages: Vec<&str> = one.iter().map(|(_, message)| message.as_str()).collect();
    assert_eq!(messages, ["feat(env): add staging"]);
    app.click(("file-row", 1_usize));
    for press in ["cmd-enter", "the button"] {
        let one = commits(&mut app, |app| match press {
            "cmd-enter" => app.press(press),
            _ => app.click("commit-changes"),
        });
        assert_eq!(one.len(), 1, "{press}");
    }
}

#[gpui_kit::test]
fn a_commit_needs_a_staged_file(cx: &mut TestAppContext) {
    let mut app = open(&Fakes::default(), Settings::default(), cx);
    app.show("git-done");
    type_a_message(&mut app, "feat: nothing");
    assert_eq!(commits(&mut app, |app| app.press("cmd-enter")), []);
    assert_eq!(
        app.label("commit-missing"),
        "Nothing is staged. Stage a file first"
    );
}

#[gpui_kit::test]
fn nothing_commits_while_git_is_busy_or_a_merge_waits(cx: &mut TestAppContext) {
    let mut app = open(&Fakes::default(), Settings::default(), cx);
    for state in ["git-merge", "git-running"] {
        app.show(state);
        if state == "git-merge" {
            type_a_message(&mut app, "feat: too early");
        }
        app.click(("file-row", 1_usize));
        let asked = commits(&mut app, |app| {
            app.click("commit-changes");
            app.press("cmd-enter");
        });
        assert_eq!(asked, [], "{state}");
    }
}

#[gpui_kit::test]
fn a_message_stays_with_its_workspace_and_its_branch(cx: &mut TestAppContext) {
    let mut app = open(&Fakes::default(), Settings::default(), cx);
    app.show("git-changes");
    let (shop, shop_main) = (place("/shop", "work"), place("/shop", "main"));
    let bank = place("/bank", "work");
    set(&mut app, model(shop.clone(), Vec::new()));
    type_a_message(&mut app, "for the shop");

    for other in [&shop_main, &bank] {
        set(&mut app, model(other.clone(), Vec::new()));
        assert_eq!(commits(&mut app, |app| app.click("commit-changes")), []);
    }
    type_a_message(&mut app, "for the bank");
    set(&mut app, model(shop.clone(), Vec::new()));
    app.press("cmd-1");
    app.press("cmd-7");
    let sent = commits(&mut app, |app| app.click("commit-changes"));
    assert_eq!(sent, [(shop, "for the shop".to_owned())]);
    set(&mut app, model(bank.clone(), Vec::new()));
    let sent = commits(&mut app, |app| app.click("commit-changes"));
    assert_eq!(sent, [(bank, "for the bank".to_owned())]);
}

#[gpui_kit::test]
fn files_staged_outside_the_workspace_are_counted_only_when_there_are_some(
    cx: &mut TestAppContext,
) {
    let mut app = open(&Fakes::default(), Settings::default(), cx);
    app.show("git-changes");
    for (left_out, wanted) in [
        (0, None),
        (1, Some("Leaves out 1 file staged outside the workspace")),
        (2, Some("Leaves out 2 files staged outside the workspace")),
    ] {
        let model = GitModel {
            left_out,
            ..model(place("/shop", "work"), Vec::new())
        };
        set(&mut app, model);
        let texts = app.texts();
        let shown = texts.iter().find(|text| text.starts_with("Leaves out"));
        assert_eq!(shown.map(String::as_str), wanted);
    }
}

#[gpui_kit::test]
fn ten_thousand_files_draw_only_what_fits(cx: &mut TestAppContext) {
    let mut app = open(&Fakes::default(), Settings::default(), cx);
    app.show("git-tree");
    let path = |index: usize| format!("pirap/{:02}/{index:05}.yaml", index % 100);
    let files = (0..10_000).map(|index| changed(path(index))).collect();
    let started = Instant::now();
    set(&mut app, model(place("/shop", "work"), files));
    app.press("cmd-7");
    let took = started.elapsed();
    let shown = rows(&mut app).len();
    assert!((20..ROWS_AT_MOST).contains(&shown), "{shown} rows");
    assert!(took < Duration::from_secs(5), "it took {took:?}");
}

#[gpui_kit::test]
fn the_branch_panel_and_the_graph_lead_to_the_changes(cx: &mut TestAppContext) {
    let mut app = open(&Fakes::default(), Settings::default(), cx);
    app.show("git-changes");
    app.show("branch");
    assert!(app.says("5 files not committed"));
    app.click("open-git");
    assert_eq!(app.menu(), Menu::Git);
    assert!(app.has("changed-files"));

    app.show("git-graph");
    assert!(!app.has("changed-files"));
    app.click("not-committed");
    assert!(app.has("changed-files"));
}

#[gpui_kit::test]
fn every_state_speaks_thai(cx: &mut TestAppContext) {
    let settings = Settings {
        language: LanguageCode::parse("th").expect("Thai is a language"),
        ..Settings::default()
    };
    let mut app = open(&Fakes::default(), settings, cx);
    for state in [
        "git-changes",
        "git-secret",
        "git-hook",
        "git-clean",
        "git-nogit",
    ] {
        app.show(state);
        assert!(app.texts().iter().any(|text| thai(text)), "{state}");
        assert!(!app.says("Commit message"), "{state}");
    }
}

const DEV: &str = "pirap/environments/dev.yaml";
const STAGING: &str = "pirap/environments/staging.yaml";
const MESSAGE: &str = "feat(env): move dev";

fn shop() -> Shop {
    let shop = Shop::usual();
    let changes = &shop.workspace.changes;
    changes.put_committed(DEV, "name: dev\nport: 3000");
    changes.put_on_disk(DEV, Some("name: dev\nport: 8080"));
    changes.put_on_disk(STAGING, Some("name: staging"));
    shop
}

fn first_commit() -> Vec<CommitInfo> {
    vec![CommitInfo {
        id: commit("a41c9e2"),
        parents: Vec::new(),
        author: "Nok".to_owned(),
        committed_at: Timestamp::from_millis(NOW),
        summary: "Start".to_owned(),
        refs: Vec::new(),
    }]
}

fn at_main() -> GitPlace {
    place(SHOP, "main")
}

fn write_a_message(app: &mut Opened<'_>) {
    type_a_message(app, MESSAGE);
}

fn send_at_once(app: &mut Opened<'_>, commands: impl IntoIterator<Item = Command>) {
    let shell = app.shell.clone();
    let outbox = shell.read_with(app.cx, |shell, _| shell.outbox.clone());
    for command in commands {
        app.cx.update(|_, cx| outbox.send(command, cx));
    }
}

fn commit_command(place: GitPlace) -> Command {
    Command::Commit {
        place,
        message: MESSAGE.to_owned(),
        is_confirmed: false,
    }
}

fn stage(place: GitPlace, path: &'static str) -> Command {
    Command::MoveFiles {
        place,
        from: Side::Unstaged,
        files: vec![FilePath::new(path)],
    }
}

fn staged_dev(changes: &MemoryChanges) {
    changes.put_staged(DEV, Some("name: dev\nport: 8080"));
}

#[gpui_kit::test]
fn the_menu_shows_the_files_and_the_lines_of_the_one_that_is_picked(cx: &mut TestAppContext) {
    let shop = shop();
    let mut app = shop.open(Menu::Git, cx);
    assert_eq!(
        rows(&mut app),
        [
            "Changes, 2 files",
            "dev.yaml, pirap/environments, Modified",
            "staging.yaml, pirap/environments, New",
        ]
    );
    assert!(app.says("Select a file to see its changes"));
    app.click(("file-row", 1_usize));
    assert!(app.says(DEV));
    assert!(app.says("port: 3000") && app.says("port: 8080"));
    assert!(app.says("2 lines added, 2 removed"));
}

#[gpui_kit::test]
fn a_staged_file_changes_side_and_stays_open(cx: &mut TestAppContext) {
    let shop = shop();
    let mut app = shop.open(Menu::Git, cx);
    app.click(("file-row", 1_usize));
    press_the_mover(&mut app, 1);
    let after = [
        "Staged Changes, 1 file",
        "dev.yaml, pirap/environments, Modified",
        "Changes, 1 file",
        "staging.yaml, pirap/environments, New",
    ];
    assert_eq!(rows(&mut app), after);
    assert!(app.says("port: 8080"));
    press_the_mover(&mut app, 1);
    assert_eq!(rows(&mut app).len(), 3);
    assert_eq!(rows(&mut app)[0], "Changes, 2 files");
}

#[gpui_kit::test]
fn a_commit_is_made_once_and_empties_the_message(cx: &mut TestAppContext) {
    let shop = shop();
    let mut app = shop.open(Menu::Git, cx);
    press_the_mover(&mut app, 0);
    write_a_message(&mut app);
    app.press("cmd-enter");
    assert_eq!(shop.workspace.changes.commit_messages(), [MESSAGE]);
    assert!(app.label("toast").starts_with("Committed 2 files as "));
    assert!(app.says("Nothing to commit"));

    shop.workspace
        .changes
        .put_on_disk(DEV, Some("name: dev\nport: 1"));
    shop.files_changed();
    app.settle();
    press_the_mover(&mut app, 0);
    app.click("commit-changes");
    assert_eq!(app.label("commit-missing"), "Type a commit message first");
    assert_eq!(shop.workspace.changes.commit_messages().len(), 1);
}

#[gpui_kit::test]
fn a_commit_on_no_branch_takes_the_window_along(cx: &mut TestAppContext) {
    let shop = shop();
    let start = commit("a41c9e2");
    shop.workspace.git.switch_to(Head {
        branch: BranchKey::Detached(start.clone()),
        commit: Some(start),
    });
    staged_dev(&shop.workspace.changes);
    let mut app = shop.open(Menu::Git, cx);
    write_a_message(&mut app);
    let before = app.label("branch");
    app.press("cmd-enter");
    assert!(app.label("toast").starts_with("Committed 1 file as "));
    let made = shop.workspace.git.last_commit().expect("it was made");
    assert_ne!(app.label("branch"), before);
    assert_eq!(
        app.label("branch"),
        format!("Branch: Commit {}", made.id.short())
    );
}

#[gpui_kit::test]
fn a_commit_that_fails_keeps_the_message_and_the_files(cx: &mut TestAppContext) {
    let shop = shop();
    let mut app = shop.open(Menu::Git, cx);
    press_the_mover(&mut app, 0);
    write_a_message(&mut app);
    let refused = ChangesError::HookRefused {
        hook: "pre-commit".to_owned(),
        output: RawText::new("dev.yaml: trailing spaces"),
    };
    shop.workspace.changes.fail_next_write(refused);
    app.click("commit-changes");
    let title = "git refused this commit because the hook pre-commit did not pass";
    assert_eq!(app.label("hook"), title);
    assert!(app.says("dev.yaml: trailing spaces"));
    assert!(shop.workspace.changes.commit_messages().is_empty());
    assert_eq!(rows(&mut app)[0], "Staged Changes, 2 files");

    app.press("cmd-1");
    app.press("cmd-7");
    assert!(app.has("hook"));
    send_at_once(&mut app, [commit_command(at_main())]);
    app.cx.update(|window, cx| window.render_frame(cx));
    assert!(!app.has("hook"));
    app.settle();
    assert_eq!(shop.workspace.changes.commit_messages(), [MESSAGE]);
}

#[gpui_kit::test]
fn what_another_tool_changes_is_shown_and_read_only_when_it_is_on_screen(cx: &mut TestAppContext) {
    let shop = shop();
    shop.workspace.git.set_history(Vec::new(), first_commit());
    let changes = &shop.workspace.changes;
    let mut app = shop.open(Menu::Git, cx);
    app.click(("file-row", 1_usize));
    changes.put_on_disk(DEV, Some("name: dev\nport: 9999"));
    shop.files_changed();
    app.settle();
    assert!(app.says("port: 9999"));

    app.press("cmd-6");
    changes.put_on_disk(DEV, Some("name: dev\nport: 3000"));
    let reads = changes.reads();
    shop.files_changed();
    app.settle();
    assert_eq!(changes.reads(), reads);
    app.click("branch");
    assert!(app.says("1 file not committed"));
    app.click("open-git");
    assert_eq!(rows(&mut app).len(), 2);
    assert!(app.says("Select a file to see its changes"));
}

#[gpui_kit::test]
fn a_change_during_a_read_is_read_after_it(cx: &mut TestAppContext) {
    let shop = shop();
    let changes = &shop.workspace.changes;
    let mut app = shop.open(Menu::Git, cx);
    let reads = changes.reads();
    changes.put_on_disk(STAGING, None);
    let burst = || vec![Command::ReadChangesAgain; 5];
    send_at_once(&mut app, burst());
    app.settle();
    assert_eq!(changes.reads(), reads + 2);
    assert_eq!(rows(&mut app).len(), 2);
}

#[gpui_kit::test]
fn quick_presses_stage_every_file_and_commit_once(cx: &mut TestAppContext) {
    let shop = shop();
    let mut app = shop.open(Menu::Git, cx);
    let place = at_main();
    send_at_once(
        &mut app,
        [
            stage(place.clone(), DEV),
            stage(place.clone(), STAGING),
            commit_command(place.clone()),
            commit_command(place),
        ],
    );
    app.settle();
    assert_eq!(shop.workspace.changes.commit_messages(), [MESSAGE]);
    assert!(app.says("Nothing to commit"));
    assert!(!app.has(("git-problem", 0_usize)));
}

#[gpui_kit::test]
fn a_branch_that_changed_unseen_gets_no_commit(cx: &mut TestAppContext) {
    let shop = shop();
    staged_dev(&shop.workspace.changes);
    let mut app = shop.open(Menu::Git, cx);
    write_a_message(&mut app);
    shop.workspace.git.switch_to(head("work"));
    app.press("cmd-enter");
    let told = "Nothing was committed, because the branch is now work";
    assert_eq!(app.label("toast"), told);
    assert!(shop.workspace.changes.commit_messages().is_empty());

    app.click("commit-changes");
    assert_eq!(app.label("commit-missing"), "Type a commit message first");
    shop.switch_git_to("main");
    app.settle();
    app.click("commit-changes");
    assert_eq!(shop.workspace.changes.commit_messages(), [MESSAGE]);
}

#[gpui_kit::test]
fn a_switched_branch_takes_nothing_that_was_meant_for_the_other(cx: &mut TestAppContext) {
    let shop = shop();
    staged_dev(&shop.workspace.changes);
    let mut app = shop.open(Menu::Git, cx);
    write_a_message(&mut app);
    shop.switch_git_to("work");
    app.settle();
    for command in [stage(at_main(), STAGING), commit_command(at_main())] {
        app.send(command);
    }
    assert!(shop.workspace.changes.commit_messages().is_empty());
    assert_eq!(rows(&mut app)[0], "Staged Changes, 1 file");
    app.click("commit-changes");
    assert_eq!(app.label("commit-missing"), "Type a commit message first");
}

#[gpui_kit::test]
fn a_workspace_that_opens_during_a_commit_gets_none_of_it(cx: &mut TestAppContext) {
    let shop = shop();
    staged_dev(&shop.workspace.changes);
    let bank = MemoryWorkspace::new(MemoryDocuments::default(), MemoryGit::at(head("main")));
    bank.changes.put_staged(DEV, Some("name: bank"));
    shop.fakes.workspaces.add(root("/work/bank"), bank.clone());
    let mut app = shop.open(Menu::Git, cx);
    write_a_message(&mut app);
    send_at_once(
        &mut app,
        [
            commit_command(at_main()),
            Command::OpenWorkspace(root("/work/bank")),
        ],
    );
    app.settle();
    app.send(commit_command(at_main()));
    assert!(bank.changes.commit_messages().is_empty());
    assert_eq!(shop.workspace.changes.commit_messages(), [MESSAGE]);
    app.press("cmd-7");
    assert_eq!(rows(&mut app)[0], "Staged Changes, 1 file");
    app.click("commit-changes");
    assert_eq!(app.label("commit-missing"), "Type a commit message first");

    app.send(Command::OpenWorkspace(root(SHOP)));
    app.press("cmd-7");
    press_the_mover(&mut app, 0);
    app.click("commit-changes");
    assert_eq!(app.label("commit-missing"), "Type a commit message first");
}

const IF_STOPPED: &str = "Pirap quits when the commit is done. If you stop it, the commit is not made and its message is lost.";
const ONE_MESSAGE: &str = "You typed a commit message for main in shop, but the commit was not made. If you quit now, the message is lost.";
const TWO_MESSAGES: &str = "You typed 2 commit messages, one of them for work in shop, but the commits were not made. If you quit now, the messages are lost.";

fn is_quitting_asked(app: &mut Opened<'_>) -> bool {
    app.cx.update(|window, cx| window.render_frame(cx));
    app.says("A commit is still running") && app.says(IF_STOPPED) && app.is_focused("stay-here")
}

fn quit_during_a_commit<'a>(shop: &Shop, cx: &'a mut TestAppContext) -> Opened<'a> {
    staged_dev(&shop.workspace.changes);
    let mut app = shop.open(Menu::Git, cx);
    write_a_message(&mut app);
    send_at_once(&mut app, [commit_command(at_main()), Command::LeaveApp]);
    assert!(is_quitting_asked(&mut app));
    app
}

#[gpui_kit::test]
fn a_quit_waits_for_the_commit_and_then_goes_on(cx: &mut TestAppContext) {
    let shop = shop();
    let app = quit_during_a_commit(&shop, cx);
    app.cx.run_until_parked();
    assert_eq!(shop.workspace.changes.commit_messages(), [MESSAGE]);
    assert!(app.cx.windows().is_empty());
}

#[gpui_kit::test]
fn a_quit_stays_when_the_commit_fails(cx: &mut TestAppContext) {
    let shop = shop();
    let refused = ChangesError::NoIdentity;
    shop.workspace.changes.fail_next_write(refused);
    let mut app = quit_during_a_commit(&shop, cx);
    app.settle();
    assert!(!app.has("modal-panel"));
    let title = "git does not know your name and email";
    assert_eq!(app.label(("git-problem", 0_usize)), title);
}

#[gpui_kit::test]
fn a_user_who_stays_keeps_the_app_after_the_commit(cx: &mut TestAppContext) {
    let shop = shop();
    let mut app = quit_during_a_commit(&shop, cx);
    send_at_once(&mut app, [Command::StayHere]);
    app.settle();
    assert!(!app.has("modal-panel"));
    assert!(app.label("toast").starts_with("Committed 1 file as "));
}

#[gpui_kit::test]
fn a_user_can_stop_the_commit_and_quit(cx: &mut TestAppContext) {
    let shop = shop();
    let mut app = quit_during_a_commit(&shop, cx);
    send_at_once(&mut app, [Command::LeaveAnyway, Command::LeaveApp]);
    app.cx.run_until_parked();
    assert!(app.cx.windows().is_empty());
    assert!(shop.workspace.changes.commit_messages().is_empty());
}

#[gpui_kit::test]
fn a_quit_from_outside_ends_the_commit_first(cx: &mut TestAppContext) {
    let shop = shop();
    staged_dev(&shop.workspace.changes);
    shop.workspace.changes.start_a_long_hook();
    let mut app = shop.open(Menu::Git, cx);
    let work = WorkInBackground::start(app.cx);
    send_at_once(&mut app, [commit_command(at_main())]);
    let changes = shop.workspace.changes.clone();
    app.wait_until("the hook runs", |_| changes.waits_for_the_hook());
    app.desk.clone().update(app.cx, |desk, cx| desk.finish(cx));
    assert!(!changes.waits_for_the_hook());
    assert!(changes.commit_messages().is_empty());
    drop(work);
}

#[gpui_kit::test]
fn a_long_hook_can_be_stopped(cx: &mut TestAppContext) {
    let shop = shop();
    staged_dev(&shop.workspace.changes);
    let changes = shop.workspace.changes.clone();
    changes.start_a_long_hook();
    let mut app = shop.open(Menu::Git, cx);
    write_a_message(&mut app);
    let work = WorkInBackground::start(app.cx);
    send_at_once(&mut app, [commit_command(at_main())]);
    app.wait_until("the hook runs", |_| changes.waits_for_the_hook());
    app.cx.update(|window, cx| window.render_frame(cx));
    assert!(app.says("Committing…"));
    assert!(!app.has("stop-commit"));

    app.cx.executor().advance_clock(Duration::from_millis(1100));
    app.settle();
    app.click("stop-commit");
    app.wait_until("the commit ends", |app| {
        app.settle();
        app.has(("git-problem", 0_usize))
    });
    drop(work);
    let title = "The commit was stopped";
    assert_eq!(app.label(("git-problem", 0_usize)), title);
    assert!(changes.commit_messages().is_empty());
    changes.end_the_long_hook();
    app.click("commit-changes");
    assert_eq!(changes.commit_messages(), [MESSAGE]);
}

#[gpui_kit::test]
fn a_slow_switch_turns_and_can_be_stopped(cx: &mut TestAppContext) {
    let shop = shop();
    let branches = ["main", "work"].map(|name| BranchInfo {
        name: branch_name(name),
        tip: commit("a41c9e2"),
    });
    shop.workspace.git.set_history(branches.into(), Vec::new());
    let changes = shop.workspace.changes.clone();
    changes.start_a_long_hook();
    let mut app = shop.open(Menu::Git, cx);
    app.click("branch");
    app.click(("branch", 1_usize));
    let work = WorkInBackground::start(app.cx);
    let switch = || Command::SwitchBranch {
        root: shop.root.clone(),
        branch: branch_name("work"),
    };
    send_at_once(&mut app, [switch()]);
    app.wait_until("the hook runs", |_| changes.waits_for_the_hook());
    send_at_once(&mut app, [switch()]);
    app.cx.update(|window, cx| window.render_frame(cx));
    assert!(!app.has("switch-problem"));
    app.cx.update(|window, cx| window.render_frame(cx));
    assert_eq!(app.label("switch-branch"), "Switch to this branch");
    assert!(!app.has("stop-switch"));

    app.cx.executor().advance_clock(Duration::from_millis(1100));
    app.settle();
    assert_eq!(app.label("switch-branch"), "Switching…");
    app.click("switch-branch");
    app.click("stop-switch");
    app.wait_until("the switch ends", |app| {
        app.settle();
        app.has("switch-problem")
    });
    drop(work);
    assert_eq!(app.label("switch-problem"), "git did not switch to work");
    assert!(app.says("You stopped it before anything changed."));
    assert!(!app.has("stop-switch"));
    assert_eq!(changes.switches().len(), 1);
}

#[gpui_kit::test]
fn a_switch_during_a_commit_says_that_git_is_busy(cx: &mut TestAppContext) {
    let shop = shop();
    let branches = ["main", "work"].map(|name| BranchInfo {
        name: branch_name(name),
        tip: commit("a41c9e2"),
    });
    shop.workspace.git.set_history(branches.into(), Vec::new());
    staged_dev(&shop.workspace.changes);
    let changes = shop.workspace.changes.clone();
    changes.start_a_long_hook();
    let mut app = shop.open(Menu::Git, cx);
    app.click("branch");
    app.click(("branch", 1_usize));
    let work = WorkInBackground::start(app.cx);
    send_at_once(&mut app, [commit_command(at_main())]);
    app.wait_until("the hook runs", |_| changes.waits_for_the_hook());
    let (root, branch) = (shop.root.clone(), branch_name("work"));
    send_at_once(&mut app, [Command::SwitchBranch { root, branch }]);
    app.cx.update(|window, cx| window.render_frame(cx));
    assert!(app.has("switch-problem"));
    assert!(app.says("Nothing was switched. Wait until it is done, then try again."));
    changes.end_the_long_hook();
    drop(work);
    app.settle();
    assert_eq!(changes.commit_messages(), [MESSAGE]);
    assert_eq!(changes.switches(), []);
}

#[gpui_kit::test]
fn a_refusal_is_shown_only_at_its_branch(cx: &mut TestAppContext) {
    let mut app = open(&Fakes::default(), Settings::default(), cx);
    app.show("branch-refused");
    let _sent = app.sent();
    assert!(app.has("switch-problem"));
    app.click(("branch", 2_usize));
    assert!(!app.has("switch-problem"));
}

#[gpui_kit::test]
fn a_slow_start_of_git_turns(cx: &mut TestAppContext) {
    let shop = without_git();
    let changes = shop.workspace.changes.clone();
    changes.start_a_long_hook();
    let mut app = shop.open(Menu::Git, cx);
    let work = WorkInBackground::start(app.cx);
    send_at_once(&mut app, [Command::InitGit(shop.root.clone())]);
    app.wait_until("git starts", |_| changes.waits_for_the_hook());
    app.cx.update(|window, cx| window.render_frame(cx));
    assert_eq!(app.label("git-init"), "Initialize Git");
    assert_eq!(app.find("git-init").disabled(), Some(true));
    app.cx.executor().advance_clock(Duration::from_millis(1100));
    app.settle();
    assert_eq!(app.label("git-init"), "Initializing Git…");
    assert_eq!(app.find("git-init").disabled(), Some(true));
    changes.end_the_long_hook();
    app.wait_until("git started", |app| {
        app.settle();
        !app.has("git-init")
    });
    drop(work);
    assert_eq!(changes.inits(), 1);
}

#[gpui_kit::test]
fn a_quit_asks_before_a_typed_message_is_lost(cx: &mut TestAppContext) {
    let shop = shop();
    let mut app = shop.open(Menu::Git, cx);
    write_a_message(&mut app);
    app.press("cmd-q");
    assert!(app.says("Quit without your commit message?"));
    assert!(app.says(ONE_MESSAGE));
    app.click("stay-here");
    assert!(!app.has("modal-panel"));

    shop.switch_git_to("work");
    app.settle();
    write_a_message(&mut app);
    app.press("cmd-q");
    assert!(app.says(TWO_MESSAGES), "{:?}", app.texts());
    send_at_once(&mut app, [Command::LeaveAnyway]);
    app.cx.run_until_parked();
    assert!(app.cx.windows().is_empty());
}

#[gpui_kit::test]
fn a_quit_after_the_commit_still_asks_about_another_message(cx: &mut TestAppContext) {
    let shop = shop();
    staged_dev(&shop.workspace.changes);
    let mut app = shop.open(Menu::Git, cx);
    write_a_message(&mut app);
    shop.switch_git_to("work");
    app.settle();
    write_a_message(&mut app);
    let commit = commit_command(place(SHOP, "work"));
    send_at_once(&mut app, [commit, Command::LeaveApp]);
    assert!(is_quitting_asked(&mut app));
    app.settle();
    assert_eq!(shop.workspace.changes.commit_messages(), [MESSAGE]);
    assert!(app.says(ONE_MESSAGE));
}

#[gpui_kit::test]
fn a_workspace_that_opens_does_not_ask_about_the_message(cx: &mut TestAppContext) {
    let shop = shop();
    shop.fakes.add_workspace("/work/bank");
    let mut app = shop.open(Menu::Git, cx);
    write_a_message(&mut app);
    app.send(Command::OpenWorkspace(root("/work/bank")));
    assert!(!app.has("modal-panel"));
    app.press("cmd-q");
    assert!(app.says(ONE_MESSAGE));
}

#[gpui_kit::test]
fn what_went_wrong_is_told_when_the_menu_is_not_on_screen(cx: &mut TestAppContext) {
    let shop = shop();
    staged_dev(&shop.workspace.changes);
    let mut app = shop.open(Menu::Git, cx);
    write_a_message(&mut app);
    app.press("cmd-6");
    let refused = ChangesError::NoIdentity;
    shop.workspace.changes.fail_next_write(refused);
    app.send(commit_command(at_main()));
    let title = "git does not know your name and email";
    assert_eq!(app.label("toast"), title);
    app.press("cmd-7");
    assert_eq!(app.label(("git-problem", 0_usize)), title);
}

#[gpui_kit::test]
fn a_commit_that_outlives_its_workspace_on_screen_tells_how_it_ended(cx: &mut TestAppContext) {
    let shop = shop();
    shop.fakes.add_workspace("/work/bank");
    let changes = shop.workspace.changes.clone();
    let mut app = shop.open(Menu::Git, cx);
    let endings = [
        (None, "shop: Committed 1 file as "),
        (
            Some(ChangesError::NoIdentity),
            "shop: git does not know your name and email",
        ),
    ];
    for (failure, told) in endings {
        changes.put_staged(DEV, Some(told));
        changes.start_a_long_hook();
        let work = WorkInBackground::start(app.cx);
        send_at_once(&mut app, [commit_command(at_main())]);
        app.wait_until("the hook runs", |_| changes.waits_for_the_hook());
        app.send(Command::OpenWorkspace(root("/work/bank")));
        app.wait_until("bank opens", |app| {
            app.settle();
            app.label("workspace").contains("bank")
        });
        assert!(!app.has("modal-panel"));
        if let Some(failure) = failure {
            changes.fail_next_write(failure);
        }
        changes.end_the_long_hook();
        app.wait_until("the end is told", |app| {
            app.settle();
            app.has("toast") && app.label("toast").starts_with(told)
        });
        drop(work);
        app.send(Command::OpenWorkspace(root(SHOP)));
        app.press("cmd-7");
    }
    assert_eq!(changes.commit_messages().len(), 1);
}

const TOKEN: &str = "zk91-made-up-for-a-test";
const MESSAGE_WITH_A_SECRET: &str = "feat: x\n\npassword: hunter3-long";

fn stage_a_secret(changes: &MemoryChanges, name: &str) {
    let text = format!("a file with {name}");
    changes.read_as_a_document(&text, values(&[(name, TOKEN), ("port", "8080")]));
    changes.put_staged(DEV, Some(&text));
}

#[gpui_kit::test]
fn a_value_that_looks_secret_is_committed_only_after_an_answer(cx: &mut TestAppContext) {
    let shop = shop();
    let changes = &shop.workspace.changes;
    stage_a_secret(changes, "api_token");
    let mut app = shop.open(Menu::Git, cx);
    write_a_message(&mut app);
    app.press("cmd-enter");
    let title = "api_token in dev.yaml looks like a secret";
    assert_eq!(app.label("looks-secret"), title);
    assert!(changes.commit_messages().is_empty());
    app.click("commit-changes");
    assert_eq!(app.label("looks-secret"), title);

    stage_a_secret(changes, "client_secret");
    app.click("commit-anyway");
    let title = "client_secret in dev.yaml looks like a secret";
    assert_eq!(app.label("looks-secret"), title);
    assert!(changes.commit_messages().is_empty());
    app.click("commit-anyway");
    assert!(!app.has("looks-secret"));
    assert_eq!(changes.commit_messages(), [MESSAGE]);
}

#[gpui_kit::test]
fn a_secret_in_the_message_has_a_question_of_its_own(cx: &mut TestAppContext) {
    let shop = shop();
    let changes = &shop.workspace.changes;
    staged_dev(changes);
    let mut app = shop.open(Menu::Git, cx);
    let title = "The commit message has a value that looks like a secret";
    let write = |app: &mut Opened<'_>, text: &str| {
        let git = app.shell.read_with(app.cx, |shell, _| shell.git.clone());
        app.cx
            .update(|window, cx| git.update(cx, |git, cx| git.write_message(text, window, cx)));
    };
    write(&mut app, MESSAGE_WITH_A_SECRET);
    app.click("commit-changes");
    assert_eq!(app.label("looks-secret"), title);
    assert_eq!(app.label("commit-anyway"), "Commit anyway");
    assert!(!app.has("open-environment"));
    assert!(!app.has("secret-places"));
    app.write("0");
    app.click("commit-anyway");
    assert_eq!(app.label("looks-secret"), title);
    assert!(changes.commit_messages().is_empty());
    app.click("commit-anyway");
    let typed = [format!("0{MESSAGE_WITH_A_SECRET}")];
    assert_eq!(changes.commit_messages(), typed);

    stage_a_secret(changes, "api_token");
    shop.files_changed();
    app.settle();
    write(&mut app, MESSAGE_WITH_A_SECRET);
    app.click("commit-changes");
    let title = "api_token in dev.yaml and 1 more look like secrets";
    assert_eq!(app.label("looks-secret"), title);
    assert_eq!(app.label("commit-anyway"), "Commit anyway");
    assert!(app.says("Commit message: line 3"));
}

#[gpui_kit::test]
fn a_question_goes_away_with_the_files_it_was_about(cx: &mut TestAppContext) {
    let shop = shop();
    let changes = &shop.workspace.changes;
    stage_a_secret(changes, "api_token");
    let mut app = shop.open(Menu::Git, cx);
    write_a_message(&mut app);
    app.press("cmd-enter");
    app.click("open-environment");
    assert_eq!(app.menu(), Menu::Environment);
    assert!(app.says("LOG"));
    app.press("cmd-7");
    assert!(app.has("looks-secret"));

    changes.put_staged(DEV, Some("name: dev\nport: 3000"));
    changes.put_staged(STAGING, Some("name: staging"));
    shop.files_changed();
    app.settle();
    assert!(!app.has("looks-secret"));
}

#[gpui_kit::test]
fn several_findings_are_listed_and_answered_together(cx: &mut TestAppContext) {
    let mut app = open(&Fakes::default(), Settings::default(), cx);
    app.show("git-secrets");
    let title = "currency_api_key in staging.yaml and 2 more look like secrets";
    assert_eq!(app.label("looks-secret"), title);
    for line in [
        "pirap/environments/staging.yaml: currency_api_key",
        "pirap/environments/staging.yaml: line 4",
        "pirap/collections/orders/create-order.yaml: line 12",
        "pirap/collections/old-cart.yaml: too large to check",
    ] {
        assert!(app.says(line), "{line}");
    }
    app.show("git-unchecked");
    let title = "create-order.yaml is too large to check for secrets";
    assert_eq!(app.label("looks-secret"), title);
    assert!(!app.has("open-environment"));
    let sent = app.sent();
    app.click("commit-anyway");
    let sent = sent.take();
    let is_confirmed = |sent: &Command| {
        let Command::Commit { is_confirmed, .. } = sent else {
            return false;
        };
        *is_confirmed
    };
    assert!(sent.len() == 1 && sent.iter().all(is_confirmed), "{sent:?}");
}

fn says_somewhere(app: &mut Opened<'_>, part: &str) -> bool {
    let texts: Vec<String> = app.texts();
    texts.iter().any(|text| text.contains(part)) || texts.concat().contains(part)
}

#[gpui_kit::test]
fn every_failure_says_what_happened_and_what_to_do(cx: &mut TestAppContext) {
    let path = |path: &str| path.parse().expect("a file of the workspace");
    let private = |path: &str, is_in_last_commit| {
        ChangesError::PrivateFiles(vec![PrivateFile {
            path: path.parse().expect("a file of the workspace"),
            is_in_last_commit,
        }])
    };
    let output = || RawText::new("fatal: what git said");
    let secret_file = "pirap/environments/dev.secret";
    let cases = [
        (
            ChangesError::Git(GitError::Unreadable("x".to_owned())),
            "Can't read this git repository",
            "Open the folder in your git tool",
        ),
        (
            ChangesError::NoRepository,
            "This folder has no git repository",
            "Start using git",
        ),
        (
            ChangesError::GitIsThere("/work/shop/.git".into()),
            "git init was not run, because /work/shop/.git is already there",
            "Nothing changed",
        ),
        (
            ChangesError::GitMissing,
            "git is not on this Mac",
            "xcode-select --install",
        ),
        (
            ChangesError::IndexLocked,
            "Another git program is working here",
            "index.lock",
        ),
        (
            ChangesError::Busy,
            "Pirap is still working with git",
            "Wait until it is done",
        ),
        (
            ChangesError::Stopped,
            "The commit was stopped",
            "Nothing was committed",
        ),
        (
            private(secret_file, false),
            "dev.secret is private and can't go into git",
            "Unstage it, then commit",
        ),
        (
            private(secret_file, true),
            "dev.secret is private and can't go into git",
            "git rm --cached pirap/environments/dev.secret",
        ),
        (
            private("pirap/environments/my dev's.secret", true),
            "my dev's.secret is private and can't go into git",
            r"git rm --cached 'pirap/environments/my dev'\''s.secret'",
        ),
        (
            ChangesError::Conflicted(vec![path(DEV), path(STAGING)]),
            "dev.yaml has a conflict",
            STAGING,
        ),
        (
            ChangesError::NothingStaged,
            "Nothing is staged. Stage a file first",
            "with the plus beside its name",
        ),
        (
            ChangesError::OperationInProgress(Operation::Rebase),
            "A rebase is in progress",
            "Finish or abort it",
        ),
        (
            ChangesError::IndexMoved,
            "The staged files changed while Pirap checked them",
            "commit again",
        ),
        (
            ChangesError::SecretsUnread(StoreError::DiskFull),
            "Pirap can't read your secret files",
            ".secret",
        ),
        (
            ChangesError::NoIdentity,
            "git does not know your name and email",
            "git config --global user.name",
        ),
        (
            ChangesError::SigningFailed { output: output() },
            "git could not sign this commit",
            "fatal: what git said",
        ),
        (
            ChangesError::Failed { output: output() },
            "git could not do this",
            "fatal: what git said",
        ),
    ];
    let shop = shop();
    let mut app = shop.open(Menu::Git, cx);
    for (error, title, next) in cases {
        shop.workspace.changes.fail_next_write(error.clone());
        press_the_mover(&mut app, 0);
        assert_eq!(app.label(("git-problem", 0_usize)), title, "{error:?}");
        assert!(says_somewhere(&mut app, next), "{next}: {:?}", app.texts());
        assert_eq!(rows(&mut app)[0], "Changes, 2 files");
    }
}

#[gpui_kit::test]
fn a_file_without_lines_to_show_says_why(cx: &mut TestAppContext) {
    let shop = shop();
    let changes = &shop.workspace.changes;
    let cases = [
        (FileDiff::Same, "No lines changed"),
        (FileDiff::Binary, "This file is not text"),
        (
            FileDiff::TooLarge { bytes: 2_000_000 },
            "This change is too large to show",
        ),
        (
            FileDiff::NeedsFilter {
                filter: "lfs".to_owned(),
            },
            "Pirap can't compare this file",
        ),
        (
            FileDiff::CannotConvert {
                reason: CannotConvert::LineEnds,
            },
            "git can't convert the line ends of this file.",
        ),
        (
            FileDiff::CannotConvert {
                reason: CannotConvert::Encoding("UTF-16".to_owned()),
            },
            "git can't convert this file from the encoding UTF-16.",
        ),
        (FileDiff::Repository, "This is another git repository"),
        (FileDiff::Private, "This file is private"),
    ];
    let mut app = shop.open(Menu::Git, cx);
    for (diff, title) in cases {
        changes.set_diff(DEV, diff);
        app.click(("file-row", 2_usize));
        app.click(("file-row", 1_usize));
        assert!(app.says(title), "{title}: {:?}", app.texts());
    }
}

#[gpui_kit::test]
fn a_list_that_is_cut_says_how_many_files_it_leaves_out(cx: &mut TestAppContext) {
    let shop = Shop::usual();
    for number in 0..ChangeList::MOST_FILES + 2 {
        let path = format!("pirap/{number:06}.yaml");
        shop.workspace.changes.put_on_disk(&path, Some("a"));
    }
    let mut app = shop.open(Menu::Git, cx);
    assert_eq!(rows(&mut app)[0], "Changes, 10,002 files");
    app.click(("file-row", 1_usize));
    app.press("end");
    app.settle();
    let left_out = "2 more files are not shown. Stage or commit some files first.";
    assert!(app.says(left_out), "{:?}", app.texts());
}

#[gpui_kit::test]
fn an_operation_that_is_not_finished_holds_the_commit(cx: &mut TestAppContext) {
    let shop = shop();
    let changes = &shop.workspace.changes;
    staged_dev(changes);
    changes.show_as(STAGING, Kind::Conflicted);
    let mut app = shop.open(Menu::Git, cx);
    write_a_message(&mut app);
    for (operation, title) in [
        (Operation::Merge, "A merge is in progress"),
        (Operation::Rebase, "A rebase is in progress"),
        (Operation::CherryPick, "A cherry-pick is in progress"),
        (Operation::Revert, "A revert is in progress"),
        (Operation::Bisect, "A bisect is in progress"),
    ] {
        changes.set_operation(Some(operation));
        shop.files_changed();
        app.settle();
        assert_eq!(app.label("unfinished"), title);
        app.press("cmd-enter");
        assert!(changes.commit_messages().is_empty());
    }
    let conflict = "staging.yaml, pirap/environments, Conflict";
    assert_eq!(rows(&mut app)[3], conflict);
    changes.set_operation(None);
    shop.files_changed();
    app.settle();
    assert!(!app.has("unfinished"));
    app.press("cmd-enter");
    assert_eq!(changes.commit_messages(), [MESSAGE]);
}

#[gpui_kit::test]
fn a_repository_that_cannot_be_read_can_be_read_again(cx: &mut TestAppContext) {
    let shop = shop();
    let changes = &shop.workspace.changes;
    changes.set_unreadable(Some(GitError::Unreadable("x".to_owned())));
    let mut app = shop.open(Menu::Git, cx);
    assert!(app.says("Can't read this git repository"));
    changes.set_unreadable(None);
    app.click("read-changes-again");
    assert_eq!(rows(&mut app).len(), 3);
}

const LATE: &str = "Pirap is still reading the changes";

fn wait_until_it_is_late(app: &mut Opened<'_>, changes: &MemoryChanges) {
    app.wait_until("the read hangs", |_| changes.has_a_read_that_hangs());
    app.settle();
    assert!(!app.has("read-changes-again"));
    app.cx.executor().advance_clock(Duration::from_secs(11));
    app.settle();
    assert!(app.has("read-changes-again"));
}

#[gpui_kit::test]
fn a_read_that_never_returns_can_be_made_again(cx: &mut TestAppContext) {
    let shop = shop();
    let changes = shop.workspace.changes.clone();
    let mut app = shop.open(Menu::Git, cx);
    let work = WorkInBackground::start(app.cx);
    changes.put_on_disk(STAGING, None);
    changes.hang_the_next_read();
    send_at_once(&mut app, [Command::ReadChangesAgain]);
    wait_until_it_is_late(&mut app, &changes);
    assert_eq!(app.label("late-changes"), LATE);
    assert_eq!(rows(&mut app).len(), 3);

    let reads = changes.reads();
    for _ in 0..3 {
        shop.files_changed();
        app.settle();
    }
    assert_eq!(changes.reads(), reads);

    app.click("read-changes-again");
    assert_eq!(rows(&mut app).len(), 2);
    assert!(!app.has("late-changes"));
    changes.set_unreadable(Some(GitError::Unreadable("x".to_owned())));
    changes.end_the_read_that_hangs();
    drop(work);
    app.settle();
    assert_eq!(rows(&mut app).len(), 2);

    changes.set_unreadable(None);
    changes.put_on_disk(STAGING, Some("name: staging"));
    shop.files_changed();
    app.settle();
    assert_eq!(rows(&mut app).len(), 3);
}

#[gpui_kit::test]
fn a_first_read_that_is_late_still_fills_the_list(cx: &mut TestAppContext) {
    let shop = shop();
    let changes = shop.workspace.changes.clone();
    let mut app = shop.open(Menu::Environment, cx);
    let work = WorkInBackground::start(app.cx);
    changes.hang_the_next_read();
    app.cx
        .update(|window, cx| window.click(("menu", Menu::Git as usize), cx));
    wait_until_it_is_late(&mut app, &changes);
    assert!(app.says(LATE));
    changes.end_the_read_that_hangs();
    app.wait_until("the list", |app| {
        app.settle();
        rows(app).len() == 3
    });
    drop(work);
    assert!(!app.has("read-changes-again"));
}

#[gpui_kit::test]
fn the_list_of_another_branch_is_gone_before_the_new_one_is_read(cx: &mut TestAppContext) {
    let shop = shop();
    let mut app = shop.open(Menu::Git, cx);
    app.press("cmd-6");
    shop.switch_git_to("work");
    app.settle();
    app.cx.update(|window, cx| {
        window.click(("menu", Menu::Git as usize), cx);
        window.render_frame(cx);
    });
    assert_eq!(app.menu(), Menu::Git);
    assert_eq!(rows(&mut app), Vec::<String>::new());
    app.settle();
    assert_eq!(rows(&mut app).len(), 3);
}

const HEAD_MOVED: &str =
    "commit 8c1f2d0 is made, but another tool moved the branch at the same time";

fn head_moved() -> ChangesError<RawText> {
    ChangesError::HeadMoved {
        commit: commit("8c1f2d0"),
        index_is_behind: false,
    }
}

#[gpui_kit::test]
fn a_commit_beside_another_tool_is_told_as_made(cx: &mut TestAppContext) {
    let shop = shop();
    let changes = &shop.workspace.changes;
    staged_dev(changes);
    let mut app = shop.open(Menu::Git, cx);
    write_a_message(&mut app);
    let reads = changes.reads();
    changes.fail_next_write(head_moved());
    app.press("cmd-enter");
    assert_eq!(app.label("head-moved"), HEAD_MOVED);
    let about = "It may not be where you expect it. Look at the graph before you go on.";
    assert!(app.says(about));
    assert!(changes.reads() > reads);
    app.click("commit-changes");
    assert_eq!(app.label("commit-missing"), "Type a commit message first");

    shop.switch_git_to("work");
    app.settle();
    assert_eq!(app.label("head-moved"), HEAD_MOVED);
    app.click("show-graph");
    let shell = app.shell.clone();
    let tab = shell.read_with(app.cx, |shell, cx| shell.git.read(cx).tab());
    assert_eq!(tab, GitTab::Graph);
}

#[gpui_kit::test]
fn a_moved_commit_also_tells_that_the_index_is_behind(cx: &mut TestAppContext) {
    let shop = shop();
    let changes = &shop.workspace.changes;
    staged_dev(changes);
    let mut app = shop.open(Menu::Git, cx);
    write_a_message(&mut app);
    changes.fail_next_write(ChangesError::HeadMoved {
        commit: commit("8c1f2d0"),
        index_is_behind: true,
    });
    app.press("cmd-enter");
    assert_eq!(app.label("head-moved"), HEAD_MOVED);
    assert!(app.says("The staged list may be wrong"));
}

#[gpui_kit::test]
fn a_quit_stays_when_another_tool_moved_the_branch(cx: &mut TestAppContext) {
    for answer in [None, Some(Command::LeaveAnyway)] {
        let shop = shop();
        shop.workspace.changes.fail_next_write(head_moved());
        let mut app = quit_during_a_commit(&shop, cx);
        send_at_once(&mut app, answer);
        app.settle();
        assert!(!app.has("modal-panel"));
        assert_eq!(app.label("head-moved"), HEAD_MOVED);
        app.close();
    }
}

fn wait_with_a_commit_behind_a_stage<'a>(
    shop: &Shop,
    cx: &'a mut TestAppContext,
) -> (Opened<'a>, WorkInBackground) {
    let changes = &shop.workspace.changes;
    staged_dev(changes);
    changes.start_a_long_hook();
    let mut app = shop.open(Menu::Git, cx);
    write_a_message(&mut app);
    let work = WorkInBackground::start(app.cx);
    let commands = [stage(at_main(), STAGING), commit_command(at_main())];
    send_at_once(&mut app, commands);
    app.wait_until("the stage runs", |_| changes.waits_for_the_hook());
    (app, work)
}

#[gpui_kit::test]
fn a_waiting_commit_that_another_workspace_drops_is_told(cx: &mut TestAppContext) {
    let shop = shop();
    shop.fakes.add_workspace("/work/bank");
    let changes = shop.workspace.changes.clone();
    let (mut app, work) = wait_with_a_commit_behind_a_stage(&shop, cx);
    app.send(Command::OpenWorkspace(root("/work/bank")));
    app.wait_until("bank opens", |app| {
        app.settle();
        app.label("workspace").contains("bank")
    });
    let told = "shop: Nothing was committed, because another workspace opened first";
    assert_eq!(app.label("toast"), told);
    changes.end_the_long_hook();
    app.settle();
    drop(work);
    app.settle();
    assert!(changes.commit_messages().is_empty());
    app.send(Command::OpenWorkspace(root(SHOP)));
    app.press("cmd-7");
    app.click("commit-changes");
    assert_eq!(changes.commit_messages(), [MESSAGE]);
}

#[gpui_kit::test]
fn a_waiting_commit_that_another_branch_drops_is_told(cx: &mut TestAppContext) {
    let shop = shop();
    let changes = shop.workspace.changes.clone();
    let (mut app, work) = wait_with_a_commit_behind_a_stage(&shop, cx);
    shop.switch_git_to("work");
    app.settle();
    changes.end_the_long_hook();
    app.wait_until("it is told", |app| {
        app.settle();
        app.has("toast")
            && app.label("toast") == "Nothing was committed, because the branch is now work"
    });
    drop(work);
    assert!(changes.commit_messages().is_empty());
}

#[gpui_kit::test]
fn a_quit_can_drop_a_commit_that_still_waits(cx: &mut TestAppContext) {
    let shop = shop();
    let changes = shop.workspace.changes.clone();
    let (mut app, work) = wait_with_a_commit_behind_a_stage(&shop, cx);
    send_at_once(&mut app, [Command::LeaveApp]);
    assert!(is_quitting_asked(&mut app));
    send_at_once(&mut app, [Command::LeaveAnyway]);
    assert!(app.cx.windows().is_empty());
    drop(work);
    app.cx.run_until_parked();
    assert!(changes.commit_messages().is_empty());
}

fn without_git() -> Shop {
    let shop = Shop::usual();
    shop.workspace.git.switch_to(Head {
        branch: BranchKey::NoGit,
        commit: None,
    });
    shop.workspace.changes.put_on_disk(DEV, Some("name: dev"));
    shop
}

const INIT_FAILED: &str = "git init did not work";

#[gpui_kit::test]
fn a_folder_without_git_has_a_button_that_starts_it(cx: &mut TestAppContext) {
    for place in ["changes", "graph", "panel"] {
        let shop = without_git();
        let changes = &shop.workspace.changes;
        let menu = match place {
            "panel" => Menu::Environment,
            _ => Menu::Git,
        };
        let mut app = shop.open(menu, cx);
        match place {
            "graph" => {
                let shell = app.shell.clone();
                let git = shell.read_with(app.cx, |shell, _| shell.git.clone());
                git.update(app.cx, |git, cx| git.show_tab(GitTab::Graph, cx));
            }
            "panel" => app.click("branch"),
            _ => {}
        }
        assert!(app.says("This creates .git in /work/shop and commits nothing."));
        assert_eq!(changes.inits(), 0);
        let output = RawText::new("fatal: cannot mkdir .git: Permission denied");
        changes.fail_next_write(ChangesError::Failed { output });
        app.click("git-init");
        assert_eq!(app.label("init-problem"), INIT_FAILED);
        assert!(app.says("fatal: cannot mkdir .git: Permission denied"));
        assert!(app.says("Nothing changed in this folder."));
        app.click("git-init");
        assert_eq!(app.label("branch"), "Branch: main");
        assert!(!app.has("init-problem"));
        assert!(!app.has("git-init"));
        if place == "changes" {
            assert_eq!(rows(&mut app)[1], "dev.yaml, pirap/environments, New");
        }
        assert!(changes.commit_messages().is_empty());
        app.close();
    }
}

#[gpui_kit::test]
fn the_layout_button_stays_on_both_tabs_without_files(cx: &mut TestAppContext) {
    let shop = without_git();
    let mut app = shop.open(Menu::Git, cx);
    let git = app.shell.read_with(app.cx, |shell, _| shell.git.clone());
    let saved = |shop: &Shop| shop.fakes.saved().changed_files;
    assert_eq!(app.label("files-layout"), "View as tree");
    app.click("files-layout");
    assert_eq!(app.label("files-layout"), "View as list");
    assert_eq!(saved(&shop), FilesLayout::Tree);
    git.update(app.cx, |git, cx| git.show_tab(GitTab::Graph, cx));
    app.settle();
    assert_eq!(app.label("files-layout"), "View as list");
    app.click("files-layout");
    assert_eq!(app.label("files-layout"), "View as tree");
    assert_eq!(saved(&shop), FilesLayout::List);
    app.click("files-layout");
    git.update(app.cx, |git, cx| git.show_tab(GitTab::Changes, cx));
    app.settle();

    app.click("git-init");
    let as_a_tree = [
        "Changes, 1 file",
        "pirap/environments",
        "dev.yaml, pirap/environments, New",
    ];
    assert_eq!(rows(&mut app), as_a_tree);
}

#[gpui_kit::test]
fn the_layout_button_is_there_in_every_state(cx: &mut TestAppContext) {
    let mut app = open(&Fakes::default(), Settings::default(), cx);
    for state in STATES.iter().filter(|state| state.starts_with("git")) {
        app.show(state);
        assert!(app.has("files-layout"), "{state}");
    }
}

#[gpui_kit::test]
fn a_second_press_does_not_start_git_twice(cx: &mut TestAppContext) {
    let shop = without_git();
    let mut app = shop.open(Menu::Git, cx);
    let init = || Command::InitGit(shop.root.clone());
    send_at_once(&mut app, [init(), init()]);
    app.settle();
    assert_eq!(shop.workspace.changes.inits(), 1);
    let to_work = || Command::SwitchBranch {
        root: shop.root.clone(),
        branch: branch_name("work"),
    };
    send_at_once(&mut app, [to_work(), to_work()]);
    app.settle();
    assert_eq!(shop.workspace.changes.switches().len(), 1);
}
