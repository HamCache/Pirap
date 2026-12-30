mod common;

use common::{Fakes, Opened, open};
use gpui_kit::TestAppContext;
use pirap_domain::{HistoryLimits, Settings, Theme};
use pirap_ui::dev::states::{over, settings};
use pirap_ui::model::{Clearing, Command, Menu, SettingsModel, Stored};
use pirap_ui::theme::{Scheme, look};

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
    assert_eq!(app.label("settings-theme"), "Theme: System");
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
