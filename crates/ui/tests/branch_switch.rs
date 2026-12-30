mod common;

use common::{Fakes, Opened, open};
use gpui_kit::ClipboardItem;
use pirap_domain::{BranchKey, Settings};
use pirap_ui::dev::states::{branch_name, commit, git};
use pirap_ui::model::{BranchModel, BranchRow, Command, GitView};

fn set(app: &mut Opened<'_>, model: BranchModel) {
    let branches = app
        .shell
        .read_with(app.cx, |shell, _| shell.branches.clone());
    branches.update(app.cx, |branches, cx| branches.set(model, cx));
    app.settle();
}

fn clipboard(app: &mut Opened<'_>) -> Option<String> {
    app.cx
        .read_from_clipboard()
        .and_then(|item: ClipboardItem| item.text())
}

#[gpui_kit::test]
fn the_screen_follows_the_branch_git_is_on(cx: &mut gpui_kit::TestAppContext) {
    let mut app = open(&Fakes::default(), Settings::default(), cx);
    app.show("branch");
    assert_eq!(app.label("branch"), "Branch: feat/checkout");
    assert!(app.says("5 commits, current"));
    app.click(("branch", 2_usize));
    assert!(app.has("copy-switch"));

    let mut model = git();
    model.current = BranchKey::Named(branch_name("main"));
    set(&mut app, model.clone());
    assert_eq!(app.label("branch"), "Branch: main");
    assert!(app.says("5 commits, current"));
    assert!(!app.has("copy-switch"));
    assert_eq!(app.label(("branch", 0_usize)), "main, Current, no drafts");

    model.current = BranchKey::Detached(commit("5d2e8aa"));
    set(&mut app, model);
    assert_eq!(app.label("branch"), "Branch: Commit 5d2e8aa");

    set(
        &mut app,
        BranchModel {
            view: GitView::NoRepository,
            ..BranchModel::default()
        },
    );
    assert_eq!(app.label("branch"), "Branch: No git");
    assert!(app.says("This folder is not a git repository"));
    assert!(!app.says("No branch with this name"));
}

#[gpui_kit::test]
fn another_branch_gives_a_command_to_copy_and_runs_nothing(cx: &mut gpui_kit::TestAppContext) {
    let mut app = open(&Fakes::default(), Settings::default(), cx);
    app.show("branch");
    let sent = app.sent();
    assert!(!app.has("copy-switch"));
    app.click(("branch", 1_usize));
    app.click("copy-switch");
    assert_eq!(clipboard(&mut app).as_deref(), Some("git switch main"));
    assert!(app.says("Command copied"));
    assert_eq!(sent.take(), []);
}

#[gpui_kit::test]
fn a_branch_name_cannot_add_a_second_command(cx: &mut gpui_kit::TestAppContext) {
    let mut app = open(&Fakes::default(), Settings::default(), cx);
    app.show("branch");
    for (name, command) in [
        ("a;rm", "git switch 'a;rm'"),
        ("a$(b)", "git switch 'a$(b)'"),
        ("it's", r"git switch 'it'\''s'"),
        ("งาน/ใหม่", "git switch 'งาน/ใหม่'"),
    ] {
        let mut model = git();
        if let GitView::Ready { branches, .. } = &mut model.view {
            branches.push(BranchRow {
                name: branch_name(name),
                tip: commit("5d2e8aa"),
                tip_at: None,
                drafts: 0,
            });
        }
        set(&mut app, model);
        app.click(("branch", 3_usize));
        app.click("copy-switch");
        assert_eq!(clipboard(&mut app).as_deref(), Some(command));
    }
}

#[gpui_kit::test]
fn the_graph_asks_for_more_only_when_there_is_more(cx: &mut gpui_kit::TestAppContext) {
    let mut app = open(&Fakes::default(), Settings::default(), cx);
    app.show("branch");
    let sent = app.sent();
    app.settle();
    assert_eq!(sent.take(), []);
    let mut model = git();
    if let GitView::Ready { has_more, .. } = &mut model.view {
        *has_more = true;
    }
    set(&mut app, model);
    assert!(sent.take().contains(&Command::LoadMoreCommits));
    assert!(app.says("5+ commits, current"));
}

#[gpui_kit::test]
fn typing_filters_the_branches(cx: &mut gpui_kit::TestAppContext) {
    let mut app = open(&Fakes::default(), Settings::default(), cx);
    app.show("branch");
    app.write("REF");
    assert_eq!(
        app.label(("branch", 0_usize)),
        "fix/refund, Yesterday, 1 draft"
    );
    assert!(!app.has(("branch", 1_usize)));
    app.replace("zzz");
    assert!(app.says("No branch with this name"));
}
