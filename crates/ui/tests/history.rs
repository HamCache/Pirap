mod common;

use common::{Fakes, Opened, open};
use gpui_kit::TestAppContext;
use pirap_domain::history::ActorFilter;
use pirap_domain::{BranchKey, EntryId, HistoryMenu, Settings};
use pirap_ui::dev::states::{branch_name, history};
use pirap_ui::model::{Command, HistoryModel, HistoryTrouble, Menu, Period};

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
