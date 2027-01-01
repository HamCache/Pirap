mod common;

use common::requests::{open_requests, request, shop_with};
use common::shop::Shop;
use common::{Opened, open_as_saved, thai};
use gpui_kit::TestAppContext;
use pirap_application::app_usage::MEASURE_EVERY;
use pirap_domain::{DevToolsTab, LanguageCode};
use pirap_ui::shared::Command;

const MEGABYTE: u64 = 1_000_000;
const PERFORMANCE: &str = "dev-tabs-2";

fn quiet_shop() -> Shop {
    shop_with([(common::requests::in_orders("list"), request("List", "GET"))])
}

fn pass_a_second(shop: &Shop, app: &mut Opened<'_>, cpu_millis: u64) {
    shop.fakes.clock.advance_millis(1000);
    shop.fakes.usage.work_millis(cpu_millis);
    app.cx.executor().advance_clock(MEASURE_EVERY);
    app.settle();
}

fn speak(app: &mut Opened<'_>, language: &str) {
    app.send(Command::SwitchLanguage(
        LanguageCode::parse(language).unwrap_or_default(),
    ));
}

fn shown(app: &mut Opened<'_>) -> [String; 4] {
    ["dev-cpu", "dev-memory", "dev-running", "dev-cpu-graph"].map(|id| app.label(id))
}

fn reads_in_three_seconds(shop: &Shop, app: &mut Opened<'_>) -> usize {
    let before = shop.fakes.usage.reads();
    for _ in 0..3 {
        pass_a_second(shop, app, 10);
    }
    shop.fakes.usage.reads() - before
}

#[gpui_kit::test]
fn the_tab_shows_cpu_memory_and_the_time_of_the_app_and_a_graph_of_a_minute(
    cx: &mut TestAppContext,
) {
    let shop = quiet_shop();
    shop.fakes.usage.hold_bytes(212 * MEGABYTE);
    let mut app = open_requests(&shop, cx);
    app.press("alt-cmd-i");
    shop.fakes.clock.advance_millis(8_048_000);
    app.click(PERFORMANCE);
    assert_eq!(app.label("dev-cpu"), "CPU: \u{2013}, of one core");

    pass_a_second(&shop, &mut app, 310);
    shop.fakes.usage.hold_bytes(184 * MEGABYTE);
    pass_a_second(&shop, &mut app, 70);

    assert_eq!(
        shown(&mut app),
        [
            "CPU: 7%, of one core",
            "Memory: 184 MB, peak 212 MB while this tab was open",
            "Running for: 2:14:10, since the app opened",
            "CPU over the last 60 seconds, now 7%, peak 31%",
        ]
    );
    for words in [
        "7%",
        "184 MB",
        "2:14:10",
        "last 60 seconds, peak 31%",
        "These numbers are for Pirap itself, not the server you call. \
         Measured only while this tab is open",
    ] {
        assert!(app.says(words), "{words}: {:?}", app.texts());
    }

    speak(&mut app, "th");
    let labels = shown(&mut app);
    assert!(labels.iter().all(|label| thai(label)), "{labels:?}");
    assert!(labels[1].contains("212 MB"), "{labels:?}");
    assert!(labels[3].contains("31%"), "{labels:?}");

    for _ in 0..60 {
        pass_a_second(&shop, &mut app, 20);
    }
    let graph = app.label("dev-cpu-graph");
    assert!(graph.contains("2%") && !graph.contains("31%"), "{graph}");
}

#[gpui_kit::test]
fn nothing_is_measured_while_another_tab_is_shown_or_the_panel_is_closed(cx: &mut TestAppContext) {
    let shop = quiet_shop();
    let mut app = open_requests(&shop, cx);
    assert_eq!(reads_in_three_seconds(&shop, &mut app), 0, "closed");
    app.press("alt-cmd-i");
    assert_eq!(reads_in_three_seconds(&shop, &mut app), 0, "console");

    app.click(PERFORMANCE);
    assert_eq!(reads_in_three_seconds(&shop, &mut app), 3);
    app.click(PERFORMANCE);
    assert_eq!(reads_in_three_seconds(&shop, &mut app), 3, "one reader");

    app.click("dev-tabs-1");
    assert_eq!(reads_in_three_seconds(&shop, &mut app), 0, "network");
    app.click(PERFORMANCE);
    assert_eq!(app.label("dev-cpu"), "CPU: \u{2013}, of one core");

    app.click("dev-close");
    assert_eq!(reads_in_three_seconds(&shop, &mut app), 0, "closed again");
    let before = shop.fakes.usage.reads();
    app.press("alt-cmd-i");
    assert_eq!(shop.fakes.usage.reads(), before + 1, "once on opening");
}

#[gpui_kit::test]
fn leaving_the_workspace_stops_measuring_until_it_is_back(cx: &mut TestAppContext) {
    let shop = quiet_shop();
    let other = shop.fakes.add_workspace("/work/other");
    let mut app = open_requests(&shop, cx);
    app.press("alt-cmd-i");
    app.click(PERFORMANCE);

    app.send(Command::InspectFolder(other.as_path().to_owned()));
    assert!(!app.has("dev-tools"));
    assert_eq!(reads_in_three_seconds(&shop, &mut app), 0, "choosing");

    app.send(Command::LeaveInspection);
    assert!(app.has("dev-cpu"));
    assert_eq!(reads_in_three_seconds(&shop, &mut app), 3, "back");

    app.send(Command::OpenWorkspace(other));
    assert_eq!(reads_in_three_seconds(&shop, &mut app), 3, "one reader");
}

#[gpui_kit::test]
fn a_system_that_tells_nothing_is_said_and_asked_again(cx: &mut TestAppContext) {
    let shop = quiet_shop();
    shop.fakes.usage.stop_telling();
    let mut app = open_requests(&shop, cx);
    app.press("alt-cmd-i");
    app.click(PERFORMANCE);
    assert!(app.says("Nothing to show"), "{:?}", app.texts());
    assert!(!app.has("dev-cpu"));
    assert_eq!(reads_in_three_seconds(&shop, &mut app), 3);

    speak(&mut app, "th");
    assert!(app.says("ไม่มีค่าให้แสดง"), "{:?}", app.texts());
}

#[gpui_kit::test]
fn the_tab_is_reached_by_keyboard_and_remembered(cx: &mut TestAppContext) {
    let shop = quiet_shop();
    let mut app = open_requests(&shop, cx);
    app.press("alt-cmd-i");
    for _ in 0..200 {
        if app.is_focused("dev-tabs-0") {
            break;
        }
        app.press("tab");
    }
    app.press("end");
    assert!(app.is_focused(PERFORMANCE));
    assert!(app.has("dev-cpu"));
    assert_eq!(shop.fakes.saved().dev_tools_tab, DevToolsTab::Performance);
    app.close();

    let before = shop.fakes.usage.reads();
    let mut app = open_as_saved(&shop.fakes, cx);
    app.send(Command::OpenWorkspace(shop.root.clone()));
    assert_eq!(reads_in_three_seconds(&shop, &mut app), 0, "still closed");
    assert_eq!(shop.fakes.usage.reads(), before);
    app.press("alt-cmd-i");
    assert!(app.has("dev-cpu"));
}
