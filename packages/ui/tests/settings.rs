mod common;

use std::num::NonZeroU32;

use common::shop::Shop;
use common::{Fakes, NOW, Opened, open, open_as_saved};
use gpui_kit::TestAppContext;
use pirap_application::ports::{HistoryError, HistoryStore as _};
use pirap_domain::{
    Actor, EntryId, Event, EventStamp, FormatVersion, HistoryEntry, HistoryLimits, LanguageCode,
    Settings, Theme, Timestamp,
};
use pirap_themes::{Scheme, look};
use pirap_ui::screens::settings::model::{Clearing, SettingsModel, Stored};
use pirap_ui::screens::settings::states::{over, settings};
use pirap_ui::shared::{Command, Menu};

fn limits(days: u32, megabytes: u32) -> HistoryLimits {
    HistoryLimits {
        days: days.try_into().expect("not zero"),
        megabytes: megabytes.try_into().expect("not zero"),
    }
}

fn set(app: &mut Opened<'_>, model: SettingsModel) {
    let screen = app
        .shell
        .read_with(app.cx, |shell, _| shell.settings.clone());
    app.cx.update(|window, cx| {
        screen.update(cx, |screen, cx| screen.set(model, window, cx));
    });
    app.settle();
}

fn open_settings<'a>(fakes: &Fakes, cx: &'a mut TestAppContext) -> Opened<'a> {
    let root = fakes.add_workspace("/work/shop");
    let mut app = open(fakes, Settings::default(), cx);
    let outbox = app.shell.read_with(app.cx, |shell, _| shell.outbox.clone());
    app.cx
        .update(|_, cx| outbox.send(Command::OpenWorkspace(root), cx));
    app.settle();
    app.click(("menu", Menu::Settings as usize));
    app
}

#[gpui_kit::test]
fn a_change_applies_at_once_and_is_saved(cx: &mut TestAppContext) {
    let fakes = Fakes::default();
    let mut app = open_settings(&fakes, cx);
    assert_eq!(app.label("settings-theme"), "Theme: Light");
    app.pick("settings-theme", 2);
    assert!(app.cx.update(|_, cx| look(cx).scheme == Scheme::Dark));
    assert_eq!(app.label("settings-theme"), "Theme: Dark");
    assert_eq!(fakes.saved().theme, Theme::Dark);
    assert!(app.says("Saved."));

    app.click("theme");
    assert_eq!(app.label("settings-theme"), "Theme: Light");
    assert_eq!(fakes.saved().theme, Theme::Light);

    app.pick("settings-language", 1);
    assert_eq!(app.label("language"), "ภาษา: TH");
    assert_eq!(fakes.saved().language.as_str(), "th");
}

#[gpui_kit::test]
fn the_shortcut_opens_settings(cx: &mut TestAppContext) {
    let mut app = open(&Fakes::default(), Settings::default(), cx);
    app.show("env-list");
    app.press("cmd-,");
    assert_eq!(app.menu(), Menu::Settings);
    app.press("cmd-6");
    assert_eq!(app.menu(), Menu::Environment);
}

#[gpui_kit::test]
fn the_sidebar_can_go_back_to_its_default(cx: &mut TestAppContext) {
    let fakes = Fakes::default();
    let mut app = open_settings(&fakes, cx);
    app.click("sidebar-width");
    app.press("end");
    assert!(app.says("420 px"));
    app.click("reset-sidebar");
    assert!(app.says("238 px"));
    assert_eq!(fakes.saved().sidebar_width.pixels(), 238);
}

#[gpui_kit::test]
fn a_limit_outside_its_range_is_not_used(cx: &mut TestAppContext) {
    let mut app = open(&Fakes::default(), Settings::default(), cx);
    app.show("set-history");
    let sent = app.sent();
    let wrong = "Enter 1 to 3,650. The old value is still in use.";
    for typed in ["0", "3651", "abc", ""] {
        app.click("history-days");
        app.press("cmd-a");
        app.press("backspace");
        app.write(typed);
        app.press("enter");
        assert!(app.says(wrong), "{typed:?}");
        assert_eq!(sent.take(), [], "{typed:?}");
    }
    app.replace("3650");
    assert!(!app.says(wrong));
    app.press("enter");
    assert_eq!(sent.take(), [Command::ChangeLimits(limits(3650, 500))]);

    set(
        &mut app,
        SettingsModel {
            limits: limits(3650, 500),
            ..settings()
        },
    );
    app.click("history-size");
    app.replace("9");
    app.press("enter");
    assert!(app.says("Enter 10 to 10,000. The old value is still in use."));
    app.replace("10");
    app.press("enter");
    assert_eq!(sent.take(), [Command::ChangeLimits(limits(3650, 10))]);
}

#[gpui_kit::test]
fn a_limit_below_what_is_stored_deletes_nothing_until_confirmed(cx: &mut TestAppContext) {
    let mut app = open(&Fakes::default(), Settings::default(), cx);
    app.show("set-over");
    assert!(app.says("The new limit is below what is stored now"));
    assert!(app.says("13 MB over the new limit"));
    let sent = app.sent();
    app.click("keep-limit");
    assert_eq!(sent.take(), [Command::KeepLimits]);
    set(&mut app, over());
    app.click("use-limit");
    assert_eq!(sent.take(), []);
    assert!(app.says("Lower the limit to 25 MB?"));
    assert!(app.says("471 entries, 13 MB"));
    assert!(app.says("813 entries, 25 MB"));
    app.click("leave-question");
    assert_eq!(sent.take(), []);
    app.click("use-limit");
    app.click("confirm-question");
    assert_eq!(sent.take(), [Command::LowerLimits(limits(90, 25))]);
    assert!(!app.has("modal-panel"));
    set(&mut app, over());
    assert!(!app.has("modal-panel"));
}

#[gpui_kit::test]
fn clearing_asks_first_and_then_says_what_went(cx: &mut TestAppContext) {
    let mut app = open(&Fakes::default(), Settings::default(), cx);
    app.show("set-history");
    let sent = app.sent();
    app.pick("clearing", 3);
    assert_eq!(
        sent.take(),
        [Command::MeasureClearing(Clearing::Everything)]
    );
    set(&mut app, settings());
    app.click("clear-history");
    assert!(app.says("Delete history older than 30 days?"));
    assert!(app.says("672 entries, 21 MB"));
    assert_eq!(sent.take(), []);
    app.click("confirm-question");
    assert_eq!(
        sent.take(),
        [Command::ClearHistory(Clearing::OlderThanDays(30))]
    );
}

#[gpui_kit::test]
fn after_clearing_there_is_nothing_more_to_clear(cx: &mut TestAppContext) {
    let mut app = open(&Fakes::default(), Settings::default(), cx);
    app.show("set-cleared");
    assert!(app.says("Deleted 612 entries. 17 MB freed"));
    let sent = app.sent();
    app.click("clear-history");
    assert_eq!(sent.take(), []);
    assert!(!app.has("modal-panel"));
    app.click("view-history");
    assert_eq!(app.menu(), Menu::History);
}

#[gpui_kit::test]
fn a_broken_settings_file_is_explained(cx: &mut TestAppContext) {
    let mut app = open(&Fakes::default(), Settings::default(), cx);
    app.show("set-error");
    assert!(app.says("Can't read the settings file. Defaults are in use."));
    let sent = app.sent();
    app.click("read-settings");
    assert_eq!(sent.take(), [Command::ReadSettingsAgain]);
}

#[gpui_kit::test]
fn without_a_workspace_there_is_nothing_to_clear(cx: &mut TestAppContext) {
    let mut app = open(&Fakes::default(), Settings::default(), cx);
    app.show("set-history");
    set(
        &mut app,
        SettingsModel {
            workspace: None,
            stored: Some(Stored::default()),
            ..settings()
        },
    );
    assert!(app.says("Open a workspace to see its history space."));
    assert!(!app.has("clear-history"));
}

const DAY: i64 = 24 * 60 * 60 * 1000;

fn put_old_entries(shop: &Shop, ages_in_days: &[i64]) {
    for (number, age) in ages_in_days.iter().enumerate() {
        let entry = HistoryEntry {
            stamp: EventStamp {
                id: EntryId::new(number as u128),
                at: Timestamp::from_millis(NOW - age * DAY),
                actor: Actor::User,
                branch: common::shop::head("main").branch,
                commit: None,
            },
            event: Event::EnvironmentSwitched {
                from: None,
                to: Some(common::shop::dev()),
                differences: Vec::new(),
            },
            bodies: None,
        };
        let written = shop.workspace.history.append(entry);
        assert!(written.is_ok(), "the memory history has room");
    }
}

fn kept(shop: &Shop) -> usize {
    let written = shop.workspace.history.written();
    let is_switch =
        |entry: &&HistoryEntry| matches!(entry.event, Event::EnvironmentSwitched { .. });
    written.iter().filter(is_switch).count()
}

#[gpui_kit::test]
fn a_lower_limit_deletes_only_after_the_answer(cx: &mut TestAppContext) {
    let shop = Shop::usual();
    put_old_entries(&shop, &[80, 40, 2]);
    let mut app = shop.open(Menu::Settings, cx);
    app.click(("settings-page", 1_usize));
    app.click("history-days");
    app.replace("30");
    app.press("enter");
    assert!(app.has("use-limit"));
    assert_eq!(kept(&shop), 3);
    assert_eq!(shop.fakes.saved().history, HistoryLimits::default());
    app.click("keep-limit");
    assert!(!app.has("use-limit"));
    app.click("history-days");
    app.replace("30");
    app.press("enter");
    app.click("use-limit");
    app.click("confirm-question");
    assert_eq!(kept(&shop), 1);
    assert_eq!(shop.fakes.saved().history, limits(30, 500));
}

#[gpui_kit::test]
fn clearing_removes_what_the_question_said(cx: &mut TestAppContext) {
    let shop = Shop::usual();
    put_old_entries(&shop, &[80, 40, 2]);
    let mut app = shop.open(Menu::Settings, cx);
    app.click(("settings-page", 1_usize));
    app.click("clear-history");
    assert!(app.says("Delete 2 entries"));
    assert_eq!(kept(&shop), 3);
    app.click("confirm-question");
    assert_eq!(kept(&shop), 1);
    assert!(!app.has("modal-panel"));
    let deleted = |text: &String| text.starts_with("Deleted 2 entries.");
    assert!(app.texts().iter().any(deleted));
}

#[gpui_kit::test]
fn a_broken_file_is_left_alone_until_something_changes(cx: &mut TestAppContext) {
    let shop = Shop::usual();
    put_old_entries(&shop, &[200, 2]);
    shop.fakes.app.break_the_settings();
    let mut app = shop.open_as_saved(Menu::Settings, cx);
    assert!(app.says("Can't read the settings file. Defaults are in use."));
    assert!(shop.fakes.is_broken(), "opening writes nothing");
    assert_eq!(kept(&shop), 2);

    app.pick("settings-theme", 2);
    assert!(!shop.fakes.is_broken());
    assert!(!app.says("Can't read the settings file. Defaults are in use."));
    assert_eq!(shop.fakes.saved().theme, Theme::Dark);
    assert_eq!(kept(&shop), 2, "nothing is pruned before the answer");

    app.click(("settings-page", 1_usize));
    assert!(app.says("Pirap has stopped deleting old history"));
    assert!(app.has("answer-limits"));
    app.click("keep-limits");
    assert!(app.says("More is stored than these limits allow"));
    assert!(!app.has("keep-limit"));
    assert_eq!(kept(&shop), 2);
    app.click("use-limit");
    assert!(app.says("Keep 90 days and 500 MB?"));
    app.click("confirm-question");
    assert_eq!(kept(&shop), 1);
    assert!(!app.says("Pirap has stopped deleting old history"));
    assert!(!shop.fakes.saved().history_limits_need_an_answer);
}

#[gpui_kit::test]
fn limits_that_remove_nothing_are_kept_with_one_press(cx: &mut TestAppContext) {
    let shop = Shop::usual();
    let settings = Settings {
        history_limits_need_an_answer: true,
        ..Settings::default()
    };
    shop.fakes.save(&settings);
    let mut app = shop.open_as_saved(Menu::Settings, cx);
    app.click(("settings-page", 1_usize));
    app.click("keep-limits");
    assert!(!app.has("answer-limits"));
    assert!(!shop.fakes.saved().history_limits_need_an_answer);
    assert_eq!(shop.fakes.saved().history, HistoryLimits::default());
}

#[gpui_kit::test]
fn a_mended_settings_file_is_read_again(cx: &mut TestAppContext) {
    let fakes = Fakes::default();
    fakes.app.break_the_settings();
    let mut app = open_as_saved(&fakes, cx);
    app.show("set-general");
    app.send(Command::ReadSettingsAgain);
    assert!(app.has("read-settings"));
    fakes.save(&Settings {
        theme: Theme::Dark,
        ..Settings::default()
    });
    app.click("read-settings");
    assert!(!app.has("read-settings"));
    assert!(app.cx.update(|_, cx| look(cx).scheme == Scheme::Dark));
}

fn toast(app: &Opened<'_>) -> Option<String> {
    app.shell.read_with(app.cx, |shell, cx| {
        let shown = shell.toasts.read(cx).shown();
        shown.map(|toast| toast.message().text(cx).to_string())
    })
}

const TOLD_AT_OPENING: &str = "A newer Pirap saved settings.yaml. This version cannot write to it, so the file stays as it is.";

#[gpui_kit::test]
fn settings_of_a_newer_app_are_told_once_and_last_until_the_end(cx: &mut TestAppContext) {
    let shop = Shop::usual();
    put_old_entries(&shop, &[200, 2]);
    let nine = FormatVersion::new(NonZeroU32::new(9).expect("nine is not zero"));
    shop.fakes.app.put_settings_of_a_newer_app(nine);
    let mut app = shop.open_as_saved(Menu::Settings, cx);
    assert_eq!(toast(&app).as_deref(), Some(TOLD_AT_OPENING));
    assert!(app.says("Until then Pirap leaves the file as it is and deletes no old history. A setting you change here lasts until you quit."));

    app.pick("settings-theme", 2);
    let theme = app.desk.read_with(app.cx, |desk, _| desk.settings().theme);
    assert_eq!(theme, Theme::Dark);
    assert!(app.says("Can't read the settings file. Defaults are in use."));
    assert!(app.says("Not saved. Pirap could not write the settings file."));
    assert_eq!(toast(&app).as_deref(), Some(TOLD_AT_OPENING));
    assert!(shop.fakes.is_broken());
    assert_eq!(kept(&shop), 2);
}

#[gpui_kit::test]
fn the_buttons_of_the_general_page_have_one_width(cx: &mut gpui_kit::TestAppContext) {
    for language in ["en", "th"] {
        let settings = Settings {
            language: LanguageCode::parse(language).unwrap(),
            ..Settings::default()
        };
        let mut app = open(&Fakes::default(), settings, cx);
        app.show("set-general");
        let mut bounds = |id: &'static str| app.find(id).bounds();
        let widest = bounds("reset-sidebar");
        for id in ["licences", "show-settings"] {
            let button = bounds(id);
            assert_eq!(button.size.width, widest.size.width, "{id} in {language}");
            assert_eq!(button.origin.x, widest.origin.x, "{id} in {language}");
        }
    }
}

#[gpui_kit::test]
fn a_history_that_cannot_be_read_can_be_tried_again(cx: &mut TestAppContext) {
    let refusal = || HistoryError::Permission("/work/shop/pirap/history".into());
    let shop = Shop::usual();
    let mut app = shop.open(Menu::Environment, cx);
    app.write_value(0, "http://localhost:4000");
    app.click("save");
    shop.workspace.history.refuse_reads(Some(refusal()));
    app.click(("menu", Menu::Settings as usize));
    app.click(("settings-page", 1_usize));
    assert!(app.says("Can't read history"));
    assert!(!app.has("clear-history"));
    assert!(app.has("history-days"));

    app.click("measure-again");
    assert!(app.says("Can't read history"));
    shop.workspace.history.refuse_reads(None);
    app.click("measure-again");
    assert!(!app.says("Can't read history"));
    assert!(app.has("clear-history"));

    shop.workspace.history.refuse_reads(Some(refusal()));
    app.pick("clearing", 0);
    assert!(app.says("Can't read history"));
    let blog = shop.fakes.add_workspace("/work/blog");
    app.send(Command::OpenWorkspace(blog));
    assert!(!app.says("Can't read history"));
}
