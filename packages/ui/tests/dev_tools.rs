mod common;

use std::sync::Arc;

use common::requests::{in_orders, open_requests, path, request, shop_with};
use common::shop::Shop;
use common::{Fakes, Opened, open, open_as_saved};
use gpui_kit::test::{TestEventExt as _, TestWindowExt as _};
use gpui_kit::{MouseButton, TestAppContext, point, px};
use pirap_application::ports::{AppStore as _, LineKind, ScriptLine, ScriptMoment};
use pirap_application::session::{NewName, Place};
use pirap_application::testing::{FakeScripts, FakeSender, answer_to, outcome_of};
use pirap_domain::{LanguageCode, Settings};
use pirap_ui::screens::request::model::{RequestCommand, SaveInto, TreeCommand};
use pirap_ui::shared::Command;

const LANGUAGES: [&str; 2] = ["en", "th"];

fn lines_of(app: &mut Opened<'_>, id: &'static str, count: u64) -> Vec<u64> {
    (0..count).filter(|index| app.has((id, *index))).collect()
}

fn pick(app: &mut Opened<'_>, filter: &'static str, choice: usize) {
    app.cx
        .update(|window, cx| window.within(filter).click(("switch", choice), cx));
    app.settle();
}

fn before_script(app: &mut Opened<'_>) -> String {
    app.page().request.scripts.before_request.clone()
}

fn line(kind: LineKind, text: &str, line: u32) -> ScriptLine {
    ScriptLine {
        kind,
        text: text.to_owned(),
        line: Some(line),
    }
}

fn printing(lines: Vec<ScriptLine>) -> Shop {
    let mut list = request("List", "GET");
    list.scripts.before_request = "console.log(1)\nconsole.log(2)\nconsole.log(3)".to_owned();
    let mut shop = shop_with([
        (in_orders("list"), list),
        (in_orders("create"), request("Create", "POST")),
    ]);
    shop.fakes.scripts = Arc::new(FakeScripts::new(move |order, host, _| {
        if order.moment == ScriptMoment::BeforeRequest {
            for printed in &lines {
                host.print(printed.clone());
            }
        }
        outcome_of(order)
    }));
    shop.fakes.sender = Arc::new(FakeSender::new(|order, _| {
        Ok(answer_to(
            order,
            201,
            &[("content-type", "application/json")],
            "{\"id\": 1042}",
        ))
    }));
    shop
}

fn usual_lines() -> Vec<ScriptLine> {
    vec![
        line(LineKind::Log, "sending order for shop-7", 1),
        line(LineKind::Warn, "stock is low", 2),
        line(LineKind::Error, "TypeError: boom", 3),
    ]
}

fn sent<'a>(shop: &Shop, cx: &'a mut TestAppContext) -> Opened<'a> {
    let mut app = open_requests(shop, cx);
    app.click_row("Orders");
    app.click_row("List");
    app.click("send");
    app.settle();
    app
}

fn lines_shown(app: &mut Opened<'_>) -> Vec<String> {
    lines_of(app, "dev-line", 20)
        .into_iter()
        .map(|id| app.label(("dev-line", id)))
        .collect()
}

fn first_line(app: &mut Opened<'_>) -> u64 {
    (0..20_u64)
        .find(|id| app.has(("dev-line", *id)))
        .unwrap_or_else(|| panic!("no line is shown: {:?}", app.texts()))
}

fn height(app: &mut Opened<'_>) -> f32 {
    f32::from(app.find("dev-tools").bounds().size.height)
}

fn drag_the_height(app: &mut Opened<'_>, up: f32) {
    let start = app.find("dev-height").bounds().center();
    app.cx.update(|window, cx| {
        window.pointer_down(start, MouseButton::Left, cx);
        for step in 1..=4 {
            let at = start + point(px(0.), px(-up * step as f32 / 4.));
            window.pointer_move(at, Some(MouseButton::Left), cx);
        }
        window.pointer_up(start + point(px(0.), px(-up)), MouseButton::Left, cx);
    });
    app.settle();
}

fn tab_to(app: &mut Opened<'_>, id: &'static str) {
    for _ in 0..200 {
        if app.is_focused(id) {
            return;
        }
        app.press("tab");
    }
    panic!("tab never reaches {id}");
}

fn saved(fakes: &Fakes) -> Settings {
    fakes
        .app
        .load_settings()
        .expect("the memory store always loads")
}

#[gpui_kit::test]
fn the_footer_button_and_the_shortcut_open_and_close_the_panel(cx: &mut TestAppContext) {
    for language in LANGUAGES {
        let shop = printing(usual_lines());
        let mut app = open_requests(&shop, cx);
        app.send(Command::SwitchLanguage(
            LanguageCode::parse(language).unwrap_or_default(),
        ));
        assert!(!app.has("dev-tools"));

        app.click("dev-tools-button");
        assert!(app.has("dev-tools"));
        let rail_right = app.find("rail").bounds().right();
        assert_eq!(app.find("dev-tools").bounds().left(), rail_right);
        assert_eq!(
            app.find("dev-tools").bounds().bottom(),
            app.find("footer").bounds().top()
        );
        app.click("dev-tools-button");
        assert!(!app.has("dev-tools"));

        app.press("alt-cmd-i");
        assert!(app.has("dev-tools"));
        app.press("alt-cmd-i");
        assert!(!app.has("dev-tools"));

        tab_to(&mut app, "dev-tools-button");
        app.press("enter");
        assert!(app.has("dev-tools"));
        tab_to(&mut app, "dev-close");
        app.press("enter");
        assert!(!app.has("dev-tools"));
        app.close();
    }
}

#[gpui_kit::test]
fn the_shortcut_does_nothing_with_a_modal_or_without_a_workspace(cx: &mut TestAppContext) {
    let shop = printing(usual_lines());
    let mut app = open_requests(&shop, cx);
    app.click("branch");
    app.press("alt-cmd-i");
    app.press("escape");
    assert!(!app.has("dev-tools"));
    app.close();

    let mut app = open(&Fakes::default(), Settings::default(), cx);
    app.show("env-leak");
    assert!(app.has("label-and-save"));
    app.press("alt-cmd-i");
    assert!(!app.has("dev-tools"));
    app.close();

    let mut app = open(&shop.fakes, Settings::default(), cx);
    app.press("alt-cmd-i");
    assert!(!app.has("dev-tools"));
    assert!(!app.has("dev-tools-button"));
    app.send(Command::OpenWorkspace(shop.root.clone()));
    assert!(!app.has("dev-tools"));
}

#[gpui_kit::test]
fn the_height_is_dragged_or_set_by_arrows_and_kept_but_the_panel_starts_closed(
    cx: &mut TestAppContext,
) {
    let shop = printing(usual_lines());
    let mut app = open_requests(&shop, cx);
    app.press("alt-cmd-i");
    assert_eq!(height(&mut app), 280.);

    drag_the_height(&mut app, 60.);
    assert_eq!(height(&mut app), 340.);
    assert_eq!(saved(&shop.fakes).dev_tools_height.pixels(), 340);
    drag_the_height(&mut app, -900.);
    assert_eq!(height(&mut app), 140.);

    tab_to(&mut app, "dev-height");
    app.press("up");
    app.press("up");
    assert_eq!(height(&mut app), 180.);
    app.press("down");
    assert_eq!(height(&mut app), 160.);
    assert_eq!(saved(&shop.fakes).dev_tools_height.pixels(), 160);

    app.click("dev-tabs-1");
    assert!(app.says("No requests yet"));
    assert_eq!(
        saved(&shop.fakes).dev_tools_tab,
        pirap_domain::DevToolsTab::Network
    );
    app.close();

    let mut app = open_as_saved(&shop.fakes, cx);
    assert!(!app.has("dev-tools"));
    app.send(Command::OpenWorkspace(shop.root.clone()));
    app.press("alt-cmd-i");
    assert_eq!(height(&mut app), 160.);
    assert!(app.says("No requests yet"));
}

#[gpui_kit::test]
fn the_console_shows_what_scripts_print_and_filters_searches_and_clears(cx: &mut TestAppContext) {
    for language in LANGUAGES {
        let shop = printing(usual_lines());
        let mut app = sent(&shop, cx);
        app.send(Command::SwitchLanguage(
            LanguageCode::parse(language).unwrap_or_default(),
        ));
        app.press("alt-cmd-i");
        let shown = lines_shown(&mut app);
        assert_eq!(shown.len(), 3, "{shown:?}");
        assert!(shown[0].contains("sending order for shop-7"), "{shown:?}");
        assert!(shown[0].contains("List \u{b7} Pre-request:1"), "{shown:?}");

        pick(&mut app, "dev-console-filter", 2);
        let warnings = lines_shown(&mut app);
        assert_eq!(warnings.len(), 1, "{warnings:?}");
        assert!(warnings[0].contains("stock is low"));
        app.press("right");
        assert!(lines_shown(&mut app)[0].contains("TypeError"));
        pick(&mut app, "dev-console-filter", 0);

        app.click("dev-console-search");
        app.write("stock");
        assert_eq!(lines_shown(&mut app).len(), 1);
        app.replace("no such line");
        assert!(lines_shown(&mut app).is_empty());
        app.press("cmd-a");
        app.press("backspace");
        assert_eq!(lines_shown(&mut app).len(), 3);

        tab_to(&mut app, "dev-console-clear");
        app.press("enter");
        assert!(lines_shown(&mut app).is_empty());
        shop.fakes.clock.advance_millis(5_000);
        app.click("send");
        app.settle();
        assert_eq!(lines_shown(&mut app).len(), 3, "{:?}", app.texts());
        app.click("dev-console-clear");
        assert!(lines_shown(&mut app).is_empty());
        app.close();
    }
}

#[gpui_kit::test]
fn a_secret_that_a_script_prints_shows_as_stars(cx: &mut TestAppContext) {
    let shop = printing(vec![line(LineKind::Log, "token demo-token-not-real", 1)]);
    let mut app = sent(&shop, cx);
    app.press("alt-cmd-i");
    let shown = lines_shown(&mut app);
    assert!(shown[0].contains("token ***"), "{shown:?}");
    assert!(
        app.texts()
            .iter()
            .all(|text| !text.contains("demo-token-not-real"))
    );
}

#[gpui_kit::test]
fn selected_text_is_copied_by_mouse_and_the_current_line_by_keyboard(cx: &mut TestAppContext) {
    let shop = printing(usual_lines());
    let mut app = sent(&shop, cx);
    app.press("alt-cmd-i");
    let first = first_line(&mut app);
    let text = app.find(("dev-text", first)).bounds();
    let from = point(text.left() + px(1.), text.center().y);
    let to = point(text.right() - px(1.), text.center().y);
    app.cx.update(|window, cx| {
        window.pointer_down(from, MouseButton::Left, cx);
        window.pointer_move(to, Some(MouseButton::Left), cx);
        window.pointer_up(to, MouseButton::Left, cx);
    });
    app.settle();
    app.press("cmd-c");
    assert_eq!(app.clipboard().as_deref(), Some("sending order for shop-7"));

    app.press("alt-cmd-i");
    app.press("alt-cmd-i");
    tab_to(&mut app, "dev-console-list");
    app.press("home");
    app.press("down");
    app.press("cmd-c");
    assert_eq!(app.clipboard().as_deref(), Some("stock is low"));
}

#[gpui_kit::test]
fn the_place_of_a_line_goes_to_that_line_of_the_script(cx: &mut TestAppContext) {
    let shop = printing(usual_lines());
    let mut app = sent(&shop, cx);
    app.press("alt-cmd-i");
    app.click_row("Create");
    let last = first_line(&mut app) + 2;
    app.click(("dev-place", last));
    app.write("x");
    assert_eq!(
        before_script(&mut app),
        "console.log(1)\nconsole.log(2)\nxconsole.log(3)"
    );

    app.click_row("Create");
    tab_to(&mut app, "dev-console-list");
    app.press("home");
    app.press("enter");
    app.write("y");
    assert_eq!(
        before_script(&mut app),
        "yconsole.log(1)\nconsole.log(2)\nxconsole.log(3)"
    );
}

#[gpui_kit::test]
fn the_network_tab_lists_each_request_with_its_details_and_opens_it(cx: &mut TestAppContext) {
    for language in LANGUAGES {
        let shop = printing(Vec::new());
        let mut app = sent(&shop, cx);
        app.send(Command::SwitchLanguage(
            LanguageCode::parse(language).unwrap_or_default(),
        ));
        app.press("alt-cmd-i");
        app.click("dev-tabs-1");
        let id = (0..20_u64)
            .find(|id| app.has(("dev-request", *id)))
            .unwrap_or_else(|| panic!("no request is shown: {:?}", app.texts()));
        let row = app.label(("dev-request", id));
        assert!(row.starts_with("GET http://shop.test/List 201"), "{row}");
        assert!(row.contains("84 ms"), "{row}");
        assert!(!app.has("dev-details"));

        app.click(("dev-request", id));
        assert!(app.has("dev-details"));
        assert_eq!(
            app.label(("dev-received", 0_usize)),
            "content-type: application/json"
        );
        assert!(!app.has(("dev-received", 1_usize)));
        app.click("dev-details-close");
        assert!(!app.has("dev-details"));

        pick(&mut app, "dev-network-filter", 1);
        assert!(!app.has(("dev-request", id)));
        pick(&mut app, "dev-network-filter", 0);

        app.click_row("Create");
        tab_to(&mut app, "dev-network-list");
        app.press("home");
        app.press("enter");
        tab_to(&mut app, "dev-open-request");
        app.press("enter");
        assert_eq!(app.page().request.name, "List");

        app.click("dev-network-clear");
        assert!(!app.has(("dev-request", id)));
        app.close();
    }
}

#[gpui_kit::test]
fn only_the_lines_in_view_are_drawn(cx: &mut TestAppContext) {
    let lines = (0..4000)
        .map(|number| line(LineKind::Log, &format!("line {number}"), 1))
        .collect();
    let shop = printing(lines);
    let mut app = sent(&shop, cx);
    app.press("alt-cmd-i");
    app.settle();
    let drawn = lines_of(&mut app, "dev-line", 4100).len();
    assert!((1..60).contains(&drawn), "{drawn} lines are drawn");
    let shown = lines_of(&mut app, "dev-line", 4100);
    let newest = app.label(("dev-line", shown[shown.len() - 1]));
    assert!(newest.contains("line 3999"), "{newest}");
}

#[gpui_kit::test]
fn the_lists_are_back_after_another_folder_was_looked_at(cx: &mut TestAppContext) {
    let shop = printing(usual_lines());
    let other = shop.fakes.add_workspace("/work/other");
    let mut app = sent(&shop, cx);
    app.press("alt-cmd-i");
    let before = lines_shown(&mut app);
    assert!(!before.is_empty());

    app.send(Command::InspectFolder(other.as_path().to_owned()));
    assert!(!app.has("dev-tools"));
    app.send(Command::LeaveInspection);
    assert_eq!(lines_shown(&mut app), before);
}

fn tree(app: &mut Opened<'_>, command: TreeCommand) {
    app.send(Command::Request(RequestCommand::Tree(command)));
    app.settle();
}

fn named(name: &str) -> NewName {
    NewName::parse(name).expect("test names are valid")
}

fn first_request(app: &mut Opened<'_>) -> u64 {
    (0..30_u64)
        .find(|id| app.has(("dev-request", *id)))
        .unwrap_or_else(|| panic!("no request is shown: {:?}", app.texts()))
}

#[gpui_kit::test]
fn a_row_opens_its_request_where_it_was_moved_to(cx: &mut TestAppContext) {
    let shop = printing(usual_lines());
    let mut app = sent(&shop, cx);
    app.press("alt-cmd-i");
    let into = path("collections/orders/collection.yaml");
    tree(
        &mut app,
        TreeCommand::CreateFolder {
            into,
            name: named("Later"),
        },
    );
    tree(
        &mut app,
        TreeCommand::Move {
            item: in_orders("list"),
            place: Place::at_the_end_of(&path("collections/orders/Later/folder.yaml")),
        },
    );
    app.click_row("Create");
    let first = first_line(&mut app);
    app.click(("dev-place", first));
    assert_eq!(app.page().request.name, "List");
    let moved = path("collections/orders/Later/list.yaml");
    assert_eq!(app.page().item.path, moved);

    app.click_row("Create");
    app.click("dev-tabs-1");
    let id = first_request(&mut app);
    app.click(("dev-request", id));
    app.click("dev-open-request");
    assert_eq!(app.page().item.path, moved);
}

#[gpui_kit::test]
fn a_row_of_a_new_request_opens_where_it_was_saved_and_not_the_next_new_one(
    cx: &mut TestAppContext,
) {
    let shop = printing(Vec::new());
    let mut app = open_requests(&shop, cx);
    app.press("alt-cmd-i");
    app.click("dev-tabs-1");
    app.send(Command::Request(RequestCommand::Create));
    app.settle();
    let new = app.page().item.path;
    app.change_url("http://shop.test/new");
    app.click("send");
    app.settle();
    app.send(Command::Request(RequestCommand::SaveTo {
        path: new.clone(),
        into: SaveInto::Group(path("collections/orders/collection.yaml")),
        name: named("Saved"),
    }));
    app.settle();
    app.send(Command::Request(RequestCommand::Create));
    app.settle();
    assert_eq!(app.page().item.path, new);
    let id = first_request(&mut app);
    app.click(("dev-request", id));
    app.click("dev-open-request");
    assert_eq!(app.page().item.path, in_orders("Saved"));
}

#[gpui_kit::test]
fn a_row_of_a_deleted_request_says_so_and_opens_no_tab(cx: &mut TestAppContext) {
    let gone = [
        "This request is not in the workspace any more",
        "ไม่มี request นี้ใน workspace แล้ว",
    ];
    for (language, gone) in LANGUAGES.into_iter().zip(gone) {
        let shop = printing(usual_lines());
        let mut app = sent(&shop, cx);
        app.send(Command::SwitchLanguage(
            LanguageCode::parse(language).unwrap_or_default(),
        ));
        app.press("alt-cmd-i");
        app.click_row("Create");
        tree(&mut app, TreeCommand::Delete(in_orders("list")));
        let tabs = app.tabs();
        let first = first_line(&mut app);
        app.click(("dev-place", first));
        assert!(app.says(gone), "{:?}", app.texts());
        assert_eq!(app.tabs(), tabs);
        app.close();
    }
}
