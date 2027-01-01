mod common;

use common::shop::Shop;
use common::{Fakes, Opened, open};
use gpui_kit::TestAppContext;
use pirap_application::session::HistoryWaiting;
use pirap_domain::history::ActorFilter;
use pirap_domain::{BranchKey, EntryId, HistoryMenu, Settings, Timestamp};
use pirap_ui::dev::states::branch_name;
use pirap_ui::screens::history::model::{HistoryModel, HistoryTrouble, Period};
use pirap_ui::screens::history::states::{history, requests};
use pirap_ui::shared::{Command, Menu};

fn set(app: &mut Opened<'_>, model: HistoryModel) {
    let screen = app
        .shell
        .read_with(app.cx, |shell, _| shell.history.clone());
    screen.update(app.cx, |screen, cx| screen.set(model, cx));
    app.settle();
}

fn ask(
    menu: HistoryMenu,
    period: Period,
    who: Option<ActorFilter>,
    branch: Option<BranchKey>,
) -> Command {
    Command::ShowHistory {
        menu,
        period,
        who,
        branch,
    }
}

#[gpui_kit::test]
fn each_filter_keeps_the_others(cx: &mut TestAppContext) {
    let mut app = open(&Fakes::default(), Settings::default(), cx);
    app.show("hist-list");
    let sent = app.sent();
    let main = Some(BranchKey::Named(branch_name("main")));
    let mut model = history();
    model.who = Some(ActorFilter::User);
    model.branch = main.clone();
    set(&mut app, model);
    app.pick("history-period", 1);
    app.pick("history-who", 2);
    app.pick("history-branch", 1);
    app.click(("segment", 0_usize));
    let you = Some(ActorFilter::User);
    let here = Some(BranchKey::Named(branch_name("feat/checkout")));
    let workspace = HistoryMenu::Workspace;
    assert_eq!(
        sent.take(),
        [
            ask(workspace, Period::LastWeek, you.clone(), main.clone()),
            ask(
                workspace,
                Period::Today,
                Some(ActorFilter::AnyMcp),
                main.clone()
            ),
            ask(workspace, Period::Today, you.clone(), here),
            ask(HistoryMenu::Request, Period::Today, you, main),
        ]
    );
}

#[gpui_kit::test]
fn the_detail_follows_the_row(cx: &mut TestAppContext) {
    let mut app = open(&Fakes::default(), Settings::default(), cx);
    app.show("hist-list");
    assert_eq!(
        app.label(("entry", 0_usize)),
        "14:32:08, You, Changed environment"
    );
    assert_eq!(app.find(("entry", 0_usize)).selected(), Some(true));
    assert!(app.says("Dec 30, 2026 14:32:08"));
    app.click(("entry", 1_usize));
    assert!(app.says("Dec 30, 2026 14:30:51"));
    for (key, time) in [
        ("down", "14:21:17"),
        ("end", "13:12:09"),
        ("down", "13:12:09"),
        ("up", "13:40:33"),
        ("home", "14:32:08"),
        ("up", "14:32:08"),
    ] {
        app.press(key);
        assert!(app.says(&format!("Dec 30, 2026 {time}")), "{key}");
    }
}

#[gpui_kit::test]
fn a_viewed_secret_is_recorded_without_its_value(cx: &mut TestAppContext) {
    let mut app = open(&Fakes::default(), Settings::default(), cx);
    app.show("hist-list");
    app.click(("entry", 2_usize));
    assert!(app.says("Viewed secret api_token"));
    assert!(app.says("Value not recorded"));
}

#[gpui_kit::test]
fn the_tabs_work_from_the_keyboard(cx: &mut TestAppContext) {
    let mut app = open(&Fakes::default(), Settings::default(), cx);
    app.show("hist-list");
    assert_eq!(app.label(("segment", 4_usize)), "Workspace, 7 entries");
    app.click(("segment", 4_usize));
    let sent = app.sent();
    for (key, menu) in [
        ("right", HistoryMenu::Request),
        ("left", HistoryMenu::Workspace),
        ("home", HistoryMenu::Request),
        ("end", HistoryMenu::Workspace),
        ("left", HistoryMenu::LoadTest),
    ] {
        app.press(key);
        assert_eq!(sent.take(), [ask(menu, Period::Today, None, None)], "{key}");
    }
}

#[gpui_kit::test]
fn empty_and_no_match_are_different(cx: &mut TestAppContext) {
    let mut app = open(&Fakes::default(), Settings::default(), cx);
    app.show("hist-empty");
    assert!(app.says("No history yet"));
    assert!(!app.has("clear-filters"));
    app.show("hist-none");
    assert!(app.says("Nothing matches the filters"));
    let sent = app.sent();
    app.click("clear-filters");
    assert_eq!(
        sent.take(),
        [ask(HistoryMenu::Workspace, Period::Everything, None, None)]
    );
}

#[gpui_kit::test]
fn a_full_disk_offers_a_way_out(cx: &mut TestAppContext) {
    let mut app = open(&Fakes::default(), Settings::default(), cx);
    app.show("hist-error");
    assert!(app.says("Can't write history"));
    assert!(app.texts().iter().any(|text| text.contains("since 14:32")));
    let sent = app.sent();
    app.click("history-again");
    assert_eq!(sent.take(), [Command::WriteHistoryAgain]);
    app.click("shrink-history");
    assert_eq!(app.menu(), Menu::Settings);
    assert!(app.has("history-days"));

    app.show("hist-list");
    set(
        &mut app,
        HistoryModel {
            trouble: Some(HistoryTrouble::Unreadable),
            ..history()
        },
    );
    assert!(app.says("Can't read history"));
}

#[gpui_kit::test]
fn a_long_history_draws_a_window_and_asks_at_the_end(cx: &mut TestAppContext) {
    let mut app = open(&Fakes::default(), Settings::default(), cx);
    app.show("hist-list");
    let mut model = history();
    let sample = model.entries[1].clone();
    model.entries = (0..20_000)
        .map(|index| {
            let mut entry = sample.as_ref().clone();
            entry.stamp.id = EntryId::new(100_000 - index);
            entry.into()
        })
        .collect();
    model.has_more = true;
    set(&mut app, model);
    let sent = app.sent();
    app.settle();
    assert_eq!(sent.take(), []);
    let rows = |app: &mut Opened<'_>| {
        app.labels()
            .iter()
            .filter(|label| label.starts_with("14:30:51"))
            .count()
    };
    let drawn = rows(&mut app);
    assert!((5..40).contains(&drawn), "{drawn}");
    app.click(("entry", 0_usize));
    app.press("end");
    app.settle();
    assert!(sent.take().contains(&Command::LoadMoreHistory));
    assert!((5..40).contains(&rows(&mut app)));
}

#[gpui_kit::test]
fn the_other_tabs_say_they_come_later(cx: &mut TestAppContext) {
    let mut app = open(&Fakes::default(), Settings::default(), cx);
    app.show("hist-none");
    let mut model = history();
    model.entries.clear();
    model.menu = HistoryMenu::Flows;
    set(&mut app, model);
    assert!(!app.says("Nothing matches the filters"));
    assert!(
        app.texts()
            .iter()
            .any(|text| text.contains("not available yet")),
        "{:?}",
        app.texts()
    );
}

fn entries(app: &mut Opened<'_>) -> usize {
    (0_usize..100)
        .take_while(|index| app.has(("entry", *index)))
        .count()
}

#[gpui_kit::test]
fn what_the_user_does_is_in_history_at_once(cx: &mut TestAppContext) {
    let shop = Shop::usual();
    let mut app = shop.open(Menu::Environment, cx);
    app.pick("environment", 0);
    app.click(("menu", Menu::History as usize));
    assert_eq!(entries(&mut app), 1);
    app.pick("environment", 1);
    assert_eq!(entries(&mut app), 2, "an open page follows new entries");
    app.pick("history-who", 2);
    assert_eq!(entries(&mut app), 0);
    app.pick("history-who", 1);
    assert_eq!(entries(&mut app), 2);
}

#[gpui_kit::test]
fn a_full_disk_is_shown_until_the_entries_are_written(cx: &mut TestAppContext) {
    let shop = Shop::usual();
    let mut app = shop.open(Menu::History, cx);
    shop.workspace.history.set_disk_full(true);
    app.pick("environment", 0);
    assert!(app.says("Can't write history"));
    assert!(app.has("shrink-history"));
    app.click("history-again");
    assert!(app.has("shrink-history"));
    shop.workspace.history.set_disk_full(false);
    app.click("history-again");
    assert!(!app.has("shrink-history"));
    assert_eq!(entries(&mut app), 1);
}

#[gpui_kit::test]
fn dropped_entries_are_counted(cx: &mut TestAppContext) {
    let mut app = open(&Fakes::default(), Settings::default(), cx);
    app.show("hist-error");
    let mut model = history();
    let waiting = |dropped| {
        HistoryTrouble::DiskFull(HistoryWaiting {
            entries: 12,
            since: Timestamp::from_millis(common::NOW),
            dropped,
        })
    };
    let says_dropped = |app: &mut Opened<'_>| app.texts().iter().any(|text| text.contains("345"));
    model.trouble = Some(waiting(0));
    set(&mut app, model.clone());
    assert!(!says_dropped(&mut app));
    model.trouble = Some(waiting(345));
    set(&mut app, model);
    assert!(says_dropped(&mut app));
}

#[gpui_kit::test]
fn an_entry_that_was_cut_says_how_big_it_was(cx: &mut TestAppContext) {
    let mut app = open(&Fakes::default(), Settings::default(), cx);
    app.show("hist-list");
    let said = "This entry was 3 MB. Pirap keeps the first 1 MB.";
    app.click(("entry", 0_usize));
    assert!(!app.says(said));
    let mut model = history();
    let mut entry = model.entries[0].as_ref().clone();
    entry.cut_from = Some(3_000_000);
    model.entries[0] = entry.into();
    set(&mut app, model);
    app.click(("entry", 0_usize));
    assert!(app.says(said));
}

#[gpui_kit::test]
fn history_that_git_could_take_is_said_until_an_entry_is_written(cx: &mut TestAppContext) {
    use pirap_application::ports::{HistoryError, NotPrivate};
    let shop = Shop::usual();
    let mut app = shop.open(Menu::Environment, cx);
    app.pick("environment", 0);
    shop.workspace
        .history
        .refuse(Some(HistoryError::NotPrivate {
            file: "pirap/history/2026-12.jsonl".to_owned(),
            reason: NotPrivate::TrackedByGit,
        }));
    app.pick("environment", 1);
    assert!(app.says("Git could take 2026-12.jsonl, so Pirap wrote nothing to it"));
    app.click(("menu", Menu::History as usize));
    assert!(app.says("History is not written, because git tracks 2026-12.jsonl"));
    assert_eq!(entries(&mut app), 1, "what is written stays readable");
    app.pick("history-who", 1);
    assert!(app.has("git-could-take-it"));

    shop.workspace.history.refuse(None);
    app.pick("environment", 0);
    assert!(!app.has("git-could-take-it"));
    assert_eq!(entries(&mut app), 2);
}

#[gpui_kit::test]
fn a_sent_request_says_what_happened(cx: &mut TestAppContext) {
    let mut app = open(&Fakes::default(), Settings::default(), cx);
    app.show("hist-list");
    set(&mut app, requests());
    let says_all = |app: &mut Opened<'_>, texts: &[&str]| {
        for text in texts {
            assert!(app.says(text), "{text}: {:?}", app.texts());
        }
    };
    let first = app.label(("entry", 0_usize));
    assert_eq!(first, "14:33:20, You, Sent POST Create order");
    let columns = ["Result / From", "Time / To", "201 Created", "84 ms"];
    says_all(&mut app, &columns);
    let detail = [
        "201 Created in 84 ms",
        "48 B sent, 1.3 KB received",
        "2 of 2 passed",
        "http://localhost:3000/orders",
        "Bearer ***",
    ];
    says_all(&mut app, &detail);
    let others: [(usize, &[&str]); 6] = [
        (2, &["422 Unprocessable Entity in 19 ms", "1 of 2 passed"]),
        (3, &["Stopped after 6.2 s"]),
        (
            4,
            &[
                "No response after 3 ms",
                "localhost:3000 refused the connection",
            ],
        ),
        (
            5,
            &[
                "Script stopped at line 3",
                "Orders",
                "TypeError: token is not defined",
            ],
        ),
        (6, &["Host not allowed", "collect.example.test:443"]),
        (7, &["Skipped by a script"]),
    ];
    for (index, texts) in others {
        app.click(("entry", index));
        says_all(&mut app, texts);
    }
    let not_sent = app.label(("entry", 7_usize));
    assert_eq!(not_sent, "14:17:09, You, Not sent: POST Create order");
}

#[gpui_kit::test]
fn a_workspace_that_has_sent_nothing_says_so(cx: &mut TestAppContext) {
    let mut app = open(&Fakes::default(), Settings::default(), cx);
    app.show("hist-request-empty");
    assert!(app.says("No history yet"), "{:?}", app.texts());
    let model = HistoryModel {
        entries: Vec::new(),
        period: Period::Today,
        ..requests()
    };
    set(&mut app, model);
    assert!(app.says("Nothing matches the filters"));
}

#[gpui_kit::test]
fn the_sample_of_this_version_has_no_entry_from_mcp(cx: &mut TestAppContext) {
    let mut app = open(&Fakes::default(), Settings::default(), cx);
    app.show("hist-mcp");
    assert!(app.says("MCP: Claude Code"));
    app.show("hist-list");
    assert!(!app.says("MCP: Claude Code"));
}
