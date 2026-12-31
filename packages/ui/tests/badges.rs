mod common;

use common::{Fakes, open};
use pirap_domain::Settings;
use pirap_ui::shared::{Command, Menu};

#[gpui_kit::test]
fn a_menu_badge_counts_what_waits_for_the_user(cx: &mut gpui_kit::TestAppContext) {
    let mut app = open(&Fakes::default(), Settings::default(), cx);
    app.show("env-list");
    let mcp = ("menu", Menu::Mcp as usize);
    assert_eq!(app.label(mcp), "MCP");

    let wait_for = |count: usize, app: &mut common::Opened<'_>| {
        app.shell.update(app.cx, |shell, cx| {
            shell.workspace.waiting_for_you = count;
            cx.notify();
        });
        app.settle();
    };
    wait_for(2, &mut app);
    assert!(app.says("2"));
    assert_eq!(app.label(mcp), "MCP, 2 waiting for you");
    wait_for(120, &mut app);
    assert!(app.says("99+"));
    assert_eq!(app.label(mcp), "MCP, 120 waiting for you");
    wait_for(0, &mut app);
    assert!(!app.says("99+"));
    assert_eq!(app.label(mcp), "MCP");
    assert_eq!(app.label(("menu", Menu::Flows as usize)), "Flows");
}

#[gpui_kit::test]
fn a_changed_source_file_marks_its_environment(cx: &mut gpui_kit::TestAppContext) {
    let mut app = open(&Fakes::default(), Settings::default(), cx);
    app.show("env-list");
    assert_eq!(app.label(("environment", 0_usize)), "dev");
    assert!(!app.has("review"));

    app.show("env-changed");
    assert_eq!(app.label(("environment", 0_usize)), "dev, needs a look");
    assert_eq!(app.label(("environment", 1_usize)), "staging");
    let sent = app.sent();
    app.click("review");
    app.click("later");
    let dev = pirap_ui::dev::states::environment("dev");
    assert_eq!(
        sent.take(),
        [Command::ReviewSource(dev), Command::LeaveNotice]
    );
}

#[gpui_kit::test]
fn a_conflict_keeps_the_draft_and_asks(cx: &mut gpui_kit::TestAppContext) {
    let mut app = open(&Fakes::default(), Settings::default(), cx);
    app.show("env-conflict");
    assert!(
        app.texts()
            .iter()
            .any(|text| text.starts_with("dev.yaml changed outside")),
        "{:?}",
        app.texts()
    );
    assert!(app.says("Draft, 1 edit"));
    assert!(app.says("demo-stripe-not-real"));
    let sent = app.sent();
    app.click("keep-draft");
    app.click("take-file");
    let dev = pirap_ui::dev::states::environment("dev");
    assert_eq!(
        sent.take(),
        [Command::KeepDraft(dev.clone()), Command::TakeFile(dev)]
    );
}

#[gpui_kit::test]
fn a_draft_marks_its_tab_and_the_list_of_drafts(cx: &mut gpui_kit::TestAppContext) {
    let mut app = open(&Fakes::default(), Settings::default(), cx);
    app.show("req-tabs");
    assert_eq!(app.label(("tab", 0_usize)), "POST Create order, draft");
    assert_eq!(app.label(("tab", 1_usize)), "GET Receipt");
    assert_eq!(app.label(("tab", 3_usize)), "GET List orders, preview");
    let has_drafts =
        |app: &mut common::Opened<'_>| (app.texts().iter()).any(|text| text.starts_with("Drafts"));
    assert!(has_drafts(&mut app));
    assert!(app.says("Draft, 2 edits"));

    app.show("req-moved");
    assert_eq!(app.label(("tab", 0_usize)), "POST Create order");
    assert!(!app.says("Draft, 2 edits"));
}
