mod common;

use std::time::{Duration, Instant};

use common::{Fakes, Opened, open, open_as_saved, thai};
use gpui_kit::TestAppContext;
use gpui_kit::test::TestEventExt as _;
use pirap_domain::{BranchKey, FilesLayout, LanguageCode, Settings};
use pirap_ui::dev::states::{branch_name, root};
use pirap_ui::model::{
    ChangeKind, ChangedFile, ChangedFiles, ChangesView, Command, FileChoice, FilePath, GitModel,
    GitPlace, Menu, Side,
};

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
    assert_eq!(app.label("commit-missing"), "Stage a file first");
}

#[gpui_kit::test]
fn nothing_commits_while_git_is_busy_or_a_merge_waits(cx: &mut TestAppContext) {
    let mut app = open(&Fakes::default(), Settings::default(), cx);
    for state in ["git-merge", "git-running"] {
        app.show(state);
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
