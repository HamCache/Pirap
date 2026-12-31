mod common;

use common::shop::{Shop, dev, dev_document, no_git, values};
use common::{Fakes, Opened, open};
use pirap_application::ports::{ChangesError, SwitchRefusal};
use pirap_domain::{BranchInfo, BranchKey, CommitInfo, Operation, RawText, Settings, Timestamp};
use pirap_ui::dev::states::{branch_name, commit, root};
use pirap_ui::screens::branches::model::{BranchModel, BranchRow, GitView};
use pirap_ui::screens::branches::states::git;
use pirap_ui::shared::{Command, Menu};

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

#[gpui_kit::test]
fn the_screen_follows_the_branch_git_is_on(cx: &mut gpui_kit::TestAppContext) {
    let mut app = open(&Fakes::default(), Settings::default(), cx);
    app.show("branch");
    assert_eq!(app.label("branch"), "Branch: feat/checkout");
    assert!(app.says("5 commits, current"));
    app.click(("branch", 2_usize));
    assert!(app.has("switch-branch"));

    let mut model = git();
    model.current = BranchKey::Named(branch_name("main"));
    set(&mut app, model.clone());
    assert_eq!(app.label("branch"), "Branch: main");
    assert!(app.says("5 commits, current"));
    assert!(!app.has("switch-branch"));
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
    assert!(app.says("This folder has no git repository"));
    assert!(!app.says("No branch with this name"));
}

fn switch_to(name: &str) -> Command {
    Command::SwitchBranch {
        root: root("/work/axum-shop"),
        branch: branch_name(name),
    }
}

#[gpui_kit::test]
fn another_branch_has_a_button_that_switches(cx: &mut gpui_kit::TestAppContext) {
    let mut app = open(&Fakes::default(), Settings::default(), cx);
    app.show("branch");
    let sent = app.sent();
    assert!(!app.has("switch-branch"));
    app.click(("branch", 1_usize));
    assert_eq!(sent.take(), []);
    assert_eq!(app.label("switch-branch"), "Switch to this branch");
    assert!(app.says("Switches the whole repository"));
    app.click("switch-branch");
    assert_eq!(sent.take(), [switch_to("main")]);
}

#[gpui_kit::test]
fn a_strange_branch_name_is_sent_as_it_is(cx: &mut gpui_kit::TestAppContext) {
    let mut app = open(&Fakes::default(), Settings::default(), cx);
    app.show("branch");
    let sent = app.sent();
    for name in ["a;rm", "it's", "งาน/ใหม่", "-Cmain", "--detach"] {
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
        app.click("switch-branch");
        assert_eq!(sent.take(), [switch_to(name)]);
    }
}

fn shop_with_two_branches() -> Shop {
    let shop = Shop::usual();
    let branches = ["main", "work"].map(|name| BranchInfo {
        name: branch_name(name),
        tip: commit("a41c9e2"),
    });
    shop.workspace.git.set_history(branches.into(), Vec::new());
    shop
}

fn refused(output: &str) -> ChangesError<RawText> {
    ChangesError::Failed {
        output: RawText::new(output),
    }
}

#[gpui_kit::test]
fn the_button_switches_and_the_drafts_stay_with_their_branch(cx: &mut gpui_kit::TestAppContext) {
    let shop = shop_with_two_branches();
    let mut app = shop.open(Menu::Environment, cx);
    app.write_value(0, "http://localhost:9000");
    app.click("branch");
    app.click(("branch", 1_usize));
    app.click("switch-branch");
    assert_eq!(shop.workspace.changes.switches(), [branch_name("work")]);
    assert_eq!(app.label("branch"), "Branch: work");
    assert!(!app.has("branch-panel"));
    assert!(shop.has_draft("main", &dev()));
    assert!(!has_draft(&mut app));

    app.click("branch");
    app.click(("branch", 1_usize));
    app.click("switch-branch");
    assert_eq!(app.label("branch"), "Branch: main");
    assert!(has_draft(&mut app));
}

#[gpui_kit::test]
fn a_refused_switch_tells_why_until_the_user_goes_on(cx: &mut gpui_kit::TestAppContext) {
    let shop = shop_with_two_branches();
    let changes = &shop.workspace.changes;
    let mut app = shop.open(Menu::Environment, cx);
    let words = "error: Your local changes would be overwritten";
    for ends_with in [("branch", 0_usize), ("branch", 9)] {
        app.click("branch");
        app.click(("branch", 1_usize));
        changes.fail_next_write(refused(words));
        app.click("switch-branch");
        assert_eq!(app.label("switch-problem"), "git did not switch to work");
        assert!(app.says(words));
        assert_eq!(app.label("branch"), "Branch: main");
        if ends_with.1 == 0 {
            app.click(ends_with);
        } else {
            app.click("close-branches");
            app.click("branch");
        }
        app.click(("branch", 1_usize));
        assert!(!app.has("switch-problem"));
        app.click("close-branches");
    }
}

#[gpui_kit::test]
fn every_refusal_says_its_reason_and_what_git_said(cx: &mut gpui_kit::TestAppContext) {
    let shop = shop_with_two_branches();
    let changes = &shop.workspace.changes;
    let mut app = shop.open(Menu::Environment, cx);
    let file = |number: usize| format!("src/{number}.rs");
    let reasons: [(SwitchRefusal, &str, &[&str]); 6] = [
        (
            SwitchRefusal::NotCommitted(vec![file(1)]),
            "git did not switch, because it would overwrite files that are not committed",
            &["src/1.rs", "Commit this file, then switch again."],
        ),
        (
            SwitchRefusal::NotCommitted((1..=7).map(file).collect()),
            "git did not switch, because it would overwrite files that are not committed",
            &[
                "src/5.rs",
                "and 2 more files",
                "Commit these 7 files, then switch again.",
            ],
        ),
        (
            SwitchRefusal::InTheWay((1..=5).map(file).collect()),
            "git did not switch, because files that git does not keep are in the way",
            &[
                "src/5.rs",
                "work has files with the same names. Move yours away, then switch again.",
            ],
        ),
        (
            SwitchRefusal::Unfinished(Operation::Merge),
            "A merge is in progress",
            &["Finish or abort it in your git tool first. Then switch again."],
        ),
        (
            SwitchRefusal::Unfinished(Operation::Rebase),
            "A rebase is in progress",
            &["Finish or abort it in your git tool first. Then switch again."],
        ),
        (
            SwitchRefusal::OpenIn("/work/other".into()),
            "git did not switch, because work is open in another folder",
            &[
                "/work/other",
                "Use that folder, or switch it to another branch first.",
            ],
        ),
    ];
    app.click("branch");
    for (why, title, texts) in reasons {
        app.click(("branch", 1_usize));
        let output = RawText::new("fatal: no");
        changes.fail_next_write(ChangesError::SwitchRefused { why, output });
        app.click("switch-branch");
        assert_eq!(app.label("switch-problem"), title);
        for text in texts.iter().chain(&["fatal: no"]) {
            assert!(app.says(text), "{text} {:?}", app.texts());
        }
        assert!(!app.says("src/6.rs"));
        assert!(!app.says("and 0 more files"));
        app.click(("branch", 0_usize));
    }
}

#[gpui_kit::test]
fn a_hook_that_did_not_end_well_does_not_hide_the_switch(cx: &mut gpui_kit::TestAppContext) {
    let shop = shop_with_two_branches();
    let changes = &shop.workspace.changes;
    let mut app = shop.open(Menu::Environment, cx);
    app.click("branch");
    let output = RawText::new("no tools");
    for (error, title, about) in [
        (
            ChangesError::HookFailedAfterSwitch { output },
            "The branch is now work, but a git hook failed after the switch",
            "Read what the hook says above.",
        ),
        (
            ChangesError::HookStoppedAfterSwitch,
            "The branch is now work, and the git hook after the switch was stopped",
            "The work of the hook may be half done.",
        ),
    ] {
        app.click(("branch", 1_usize));
        changes.fail_next_write(error);
        app.click("switch-branch");
        assert_eq!(app.label("switch-problem"), title);
        assert!(app.says(about));
    }
}

#[gpui_kit::test]
fn the_longest_refusal_leaves_the_buttons_in_the_panel(cx: &mut gpui_kit::TestAppContext) {
    let shop = shop_with_two_branches();
    let mut app = shop.open(Menu::Environment, cx);
    let files = (1..=9).map(|number| format!("src/{number}.rs")).collect();
    let why = SwitchRefusal::NotCommitted(files);
    let output = RawText::new("no\n".repeat(40));
    let changes = &shop.workspace.changes;
    changes.fail_next_write(ChangesError::SwitchRefused { why, output });
    app.click("branch");
    app.click(("branch", 1_usize));
    app.click("switch-branch");
    let mut model = app
        .shell
        .read_with(app.cx, |shell, cx| shell.branches.read(cx).model.clone());
    model.must_commit_ignore_line = true;
    model.not_committed = 3;
    set(&mut app, model);
    assert!(app.has("switch-problem"));
    let panel = app.find("branch-panel").bounds();
    let switch = app.find("switch-branch").bounds();
    assert!(switch.bottom() <= panel.bottom(), "{switch:?} {panel:?}");
}

#[gpui_kit::test]
fn a_switch_that_fails_behind_the_panel_is_told(cx: &mut gpui_kit::TestAppContext) {
    let shop = shop_with_two_branches();
    let mut app = shop.open(Menu::Environment, cx);
    shop.workspace.changes.fail_next_write(refused("no"));
    let (root, branch) = (shop.root.clone(), branch_name("work"));
    app.send(Command::SwitchBranch { root, branch });
    assert_eq!(app.label("toast"), "git did not switch to work");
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
    let switch = app.find("switch-branch").bounds();
    let editor = app.find("open-editor").bounds();
    assert!(hint.bottom() <= switch.top(), "{hint:?} {switch:?}");
    assert_eq!(hint.right(), switch.right());
    assert!(editor.right() < switch.left());
}
