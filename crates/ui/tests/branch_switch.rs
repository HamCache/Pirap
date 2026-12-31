mod common;

use common::shop::{Shop, dev, dev_document, no_git, values};
use common::{Fakes, Opened, open};
use gpui_kit::ClipboardItem;
use pirap_domain::{BranchInfo, BranchKey, CommitInfo, Settings, Timestamp};
use pirap_ui::dev::states::{branch_name, commit, git};
use pirap_ui::model::{BranchModel, BranchRow, Command, GitView, Menu};

fn set(app: &mut Opened<'_>, model: BranchModel) {
    let branches = app
        .shell
        .read_with(app.cx, |shell, _| shell.branches.clone());
    branches.update(app.cx, |branches, cx| branches.set(model, cx));
    app.settle();
}

fn has_draft(app: &mut Opened<'_>) -> bool {
    app.texts().iter().any(|text| text.starts_with("Draft, "))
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
        ("-Cmain", "git switch -- -Cmain"),
        ("--detach", "git switch -- --detach"),
        ("-C;main", "git switch -- '-C;main'"),
        ("a-b", "git switch a-b"),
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

#[gpui_kit::test]
fn a_switch_keeps_the_draft_of_each_branch(cx: &mut gpui_kit::TestAppContext) {
    let shop = Shop::usual();
    let mut app = shop.open(Menu::Environment, cx);
    app.write_value(0, "http://localhost:4000");
    assert!(app.says("Draft, 1 edit"));

    let on_feature = values(&[("base_url", "https://feature.test")]);
    let documents = &shop.workspace.documents;
    documents.edit_outside(dev(), on_feature);
    shop.switch_git_to("feature");
    app.settle();
    assert_eq!(app.label("branch"), "Branch: feature");
    assert!(app.says("https://feature.test"));
    assert!(!app.says("Draft, 1 edit"));
    assert!(app.says("Now on feature. 1 draft of the last branch is kept there."));

    documents.edit_outside(dev(), dev_document());
    shop.switch_git_to("main");
    app.settle();
    assert_eq!(app.label("branch"), "Branch: main");
    assert!(app.says("http://localhost:4000"));
    assert!(app.says("Draft, 1 edit"));
    assert!(app.says("Now on main. 1 draft is back."));
    assert!(shop.has_draft("main", &dev()));
    assert!(!shop.has_draft("feature", &dev()));
}

#[gpui_kit::test]
fn the_draft_stays_on_screen_when_the_folder_gets_git(cx: &mut gpui_kit::TestAppContext) {
    let shop = Shop::usual();
    shop.workspace.git.switch_to(no_git());
    let mut app = shop.open(Menu::Environment, cx);
    app.write_value(0, "http://localhost:4000");
    shop.switch_git_to("main");
    app.settle();
    assert_eq!(app.label("branch"), "Branch: main");
    assert!(app.says("Draft, 1 edit"));
    assert!(!app.has("toast"), "{:?}", app.texts());

    shop.take_git_away();
    app.settle();
    assert!(!app.says("Draft, 1 edit"));
    app.write_value(0, "http://localhost:5000");
    shop.switch_git_to("main");
    app.settle();
    assert!(app.says("http://localhost:4000"));
    let file = "pirap/drafts/main/environments/dev.yaml.kept-1";
    let told = format!(
        "This branch already has a draft of dev. \
         The draft from before git was found is kept in {file}"
    );
    assert!(app.says(&told), "{:?}", app.texts());
}

#[gpui_kit::test]
fn a_file_changed_outside_reloads_at_once_without_a_draft(cx: &mut gpui_kit::TestAppContext) {
    let shop = Shop::usual();
    let mut app = shop.open(Menu::Environment, cx);
    shop.edit_outside(&dev(), values(&[("base_url", "http://localhost:9000")]));
    app.settle();
    assert!(app.says("http://localhost:9000"));
    assert!(!app.has("keep-draft"));
}

#[gpui_kit::test]
fn a_draft_stays_when_its_file_changes_outside(cx: &mut gpui_kit::TestAppContext) {
    let shop = Shop::usual();
    let mut app = shop.open(Menu::Environment, cx);
    app.write_value(0, "http://localhost:4000");
    shop.edit_outside(&dev(), values(&[("base_url", "http://localhost:9000")]));
    app.settle();
    assert!(app.says("http://localhost:4000"));
    assert!(app.has("keep-draft"));

    app.click("keep-draft");
    assert!(!app.has("keep-draft"));
    assert!(has_draft(&mut app));
    app.click("save");
    assert_eq!(shop.on_disk(&dev())[0].1, "http://localhost:4000");

    app.write_value(0, "http://localhost:5000");
    shop.edit_outside(&dev(), values(&[("base_url", "http://localhost:9000")]));
    app.settle();
    app.click("take-file");
    assert!(app.says("http://localhost:9000"));
    assert!(!has_draft(&mut app));
    assert!(!shop.has_draft("main", &dev()));
}

#[gpui_kit::test]
fn a_draft_stays_when_its_file_is_deleted_outside(cx: &mut gpui_kit::TestAppContext) {
    let shop = Shop::usual();
    let mut app = shop.open(Menu::Environment, cx);
    app.write_value(0, "http://localhost:4000");
    shop.delete_outside(&dev());
    app.settle();
    assert!(app.says("http://localhost:4000"));
    assert!(app.says("Discard my draft"));
    app.click("take-file");
    assert!(!app.says("http://localhost:4000"));
    assert!(app.says("https://staging.test"));
}

#[gpui_kit::test]
fn the_panel_reads_the_repository_page_by_page(cx: &mut gpui_kit::TestAppContext) {
    let shop = Shop::usual();
    let id = |number: usize| commit(&format!("{number:07x}"));
    let commits: Vec<CommitInfo> = (1..=450)
        .map(|number| CommitInfo {
            id: id(number),
            parents: (number < 450).then(|| id(number + 1)).into_iter().collect(),
            author: "Mali".to_owned(),
            committed_at: Timestamp::from_millis(common::NOW),
            summary: format!("commit {number}"),
            refs: Vec::new(),
        })
        .collect();
    let main = BranchInfo {
        name: branch_name("main"),
        tip: id(1),
    };
    shop.workspace.git.set_history(vec![main], commits);
    let mut app = shop.open(Menu::Environment, cx);
    app.click("branch");
    assert!(app.says("commit 1"));
    assert!(app.says("200+ commits, current"));
    let mut pages = 0;
    while !app.says("450 commits, current") {
        app.send(Command::LoadMoreCommits);
        pages += 1;
        assert!(pages < 5, "the last page never came");
    }
    assert_eq!(pages, 2);
}

#[gpui_kit::test]
fn the_note_of_the_panel_has_a_line_of_its_own(cx: &mut gpui_kit::TestAppContext) {
    let mut app = open(&Fakes::default(), Settings::default(), cx);
    app.show("branch");
    let mut model = git();
    model.must_commit_ignore_line = true;
    set(&mut app, model);
    app.click(("branch", 1_usize));
    let hint = app.find("branch-hint").bounds();
    let command = app.find("copy-switch").bounds();
    let editor = app.find("open-editor").bounds();
    assert!(hint.bottom() <= command.top(), "{hint:?} {command:?}");
    assert_eq!(hint.right(), editor.right());
    assert!(command.right() < editor.left());
    assert!(command.size.width > editor.size.width);
}
