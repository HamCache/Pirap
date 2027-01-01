mod common;

use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use common::requests::{in_orders, open_requests, path, request, shop_with};
use common::shop::Shop;
use common::{Fakes, Opened, open, open_as_saved};
use gpui_kit::test::{TestEventExt as _, TestWindowExt as _};
use gpui_kit::{MouseButton, TestAppContext, point, px};
use pirap_application::SendPorts;
use pirap_application::ports::{AppStore as _, LineKind, ScriptLine, ScriptMoment, StopSwitch};
use pirap_application::session::{
    ConsoleFilter, MOST_CONSOLE_ROWS, NewName, Place, WorkspaceSession,
};
use pirap_application::testing::{FakeConsent, FakeScripts, FakeSender, answer_to, outcome_of};
use pirap_domain::{Actor, DevToolsTab, LanguageCode, Settings};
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
fn a_search_takes_in_lines_that_come_later(cx: &mut TestAppContext) {
    let shop = printing(usual_lines());
    let mut app = sent(&shop, cx);
    app.press("alt-cmd-i");
    app.click("dev-console-search");
    app.write("stock");
    let before = lines_of(&mut app, "dev-line", 20);
    assert_eq!(before.len(), 1);
    shop.fakes.clock.advance_millis(5_000);
    app.click("send");
    app.settle();
    let after = lines_of(&mut app, "dev-line", 20);
    assert_eq!(after.len(), 2, "{after:?}");
    assert_eq!(after[0], before[0]);
    for id in after {
        assert!(app.label(("dev-line", id)).contains("stock is low"));
    }
}

#[gpui_kit::test]
fn a_tab_shows_what_came_while_another_was_open(cx: &mut TestAppContext) {
    let shop = printing(usual_lines());
    let mut app = sent(&shop, cx);
    app.press("alt-cmd-i");
    assert_eq!(lines_shown(&mut app).len(), 3);
    app.click("dev-tabs-1");
    let requests = lines_of(&mut app, "dev-request", 30).len();
    assert_eq!(requests, 1);
    app.click("dev-tabs-2");
    shop.fakes.clock.advance_millis(5_000);
    app.click("send");
    app.settle();
    app.click("dev-tabs-1");
    assert_eq!(lines_of(&mut app, "dev-request", 30).len(), 2);
    app.click("dev-tabs-0");
    assert_eq!(lines_shown(&mut app).len(), 6);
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

const LONG_LINE: usize = 10_000;

fn a_long_line(number: usize) -> ScriptLine {
    let words = format!("{number} of the lines a script printed ");
    line(LineKind::Log, &words.repeat(LONG_LINE / words.len()), 1)
}

fn printing_when_told(
    ports: SendPorts,
    lines: impl Fn(&str) -> usize + Send + Sync + 'static,
) -> SendPorts {
    let scripts = FakeScripts::new(move |order, host, _| {
        for number in 0..lines(&order.source) {
            host.print(a_long_line(number));
        }
        outcome_of(order)
    });
    let logins = AtomicUsize::new(0);
    let sender = FakeSender::new(move |order, _| {
        if let (Some(jar), true) = (&order.cookies, order.url.ends_with("/cookie")) {
            let login = logins.fetch_add(1, Ordering::SeqCst);
            jar.take(&order.url, &[format!("session=made-up-{login}-value")]);
        }
        Ok(answer_to(order, 200, &[], "{}"))
    });
    SendPorts {
        sender: Arc::new(sender),
        scripts: Arc::new(scripts),
        ..ports
    }
}

struct LongLog<'a> {
    app: Opened<'a>,
    session: Arc<WorkspaceSession>,
    ports: SendPorts,
}

impl<'a> LongLog<'a> {
    fn open(cx: &'a mut TestAppContext) -> Self {
        let scripted = |name: &str, url: &str, script: &str| {
            let mut asked = request(name, "GET");
            asked.url = url.to_owned();
            asked.scripts.before_request = script.to_owned();
            asked
        };
        let plain = "http://api.test/orders";
        let shop = shop_with([
            (in_orders("many"), scripted("Many", plain, "many")),
            (in_orders("one"), scripted("One", plain, "one")),
            (in_orders("none"), scripted("None", plain, "")),
            (
                in_orders("cookie"),
                scripted("Cookie", "http://api.test/cookie", ""),
            ),
        ]);
        let mut app = open_requests(&shop, cx);
        app.press("alt-cmd-i");
        let backend = shop.fakes.backend();
        let opened = backend.app.open(&shop.root, Arc::new(|_| {}));
        let session = opened.expect("the workspace opens");
        let ports = printing_when_told(backend.sending, |source| match source {
            "many" => MOST_CONSOLE_ROWS,
            "one" => 1,
            _ => 0,
        });
        let tools = app
            .shell
            .read_with(app.cx, |shell, _| shell.dev_tools.clone());
        let attached = session.clone();
        tools.update(app.cx, |tools, cx| tools.attach(attached, cx));
        let mut log = Self {
            app,
            session,
            ports,
        };
        log.send("many");
        log.app.settle();
        log
    }

    fn send(&self, name: &str) {
        let consent = FakeConsent::yes();
        let stop = StopSwitch::default();
        let path = in_orders(name);
        let sent = self
            .session
            .send(&self.ports, &path, &Actor::User, &consent, &stop);
        sent.expect("the answer comes back");
    }

    fn show(&mut self, tab: DevToolsTab) {
        let shell = self.app.shell.clone();
        let tools = shell.read_with(self.app.cx, |shell, _| shell.dev_tools.clone());
        tools.update(self.app.cx, |tools, cx| tools.show_tab(tab, cx));
        self.app.settle();
    }

    fn after_sending(&mut self, name: &str) -> Duration {
        let took = self.typical(|log| log.send(name), |log| log.app.cx.run_until_parked());
        self.expect_a_full_list_with_its_newest_line_drawn();
        took
    }

    fn expect_a_full_list_with_its_newest_line_drawn(&mut self) {
        let every = ConsoleFilter::All;
        let lines = self.session.find_in_console(every, "", None).ids;
        assert_eq!(lines.len(), MOST_CONSOLE_ROWS);
        let newest = lines[lines.len() - 1];
        let is_drawn = self.app.has(("dev-line", newest));
        assert_eq!(is_drawn, self.app.has("dev-console-list"));
    }

    fn redraw(&mut self) {
        let shell = self.app.shell.clone();
        let tools = shell.read_with(self.app.cx, |shell, _| shell.dev_tools.clone());
        tools.update(self.app.cx, |_, cx| cx.notify());
    }

    fn typical(&mut self, before: impl Fn(&Self), measured: impl Fn(&mut Self)) -> Duration {
        let mut times: Vec<Duration> = (0..9)
            .map(|_| {
                before(self);
                let start = Instant::now();
                measured(self);
                start.elapsed()
            })
            .collect();
        times.sort();
        times[times.len() / 2]
    }
}

#[gpui_kit::test]
#[cfg_attr(debug_assertions, ignore = "measured in a release build")]
fn a_new_row_among_5000_lines_of_10_kilobytes_costs_the_window_under_4_milliseconds(
    cx: &mut TestAppContext,
) {
    let mut log = LongLog::open(cx);
    let mut times = BTreeMap::new();
    for tab in [DevToolsTab::Console, DevToolsTab::Network] {
        log.show(tab);
        assert_eq!(log.app.has("dev-console-list"), tab == DevToolsTab::Console);
        let frame = log.typical(|_| {}, LongLog::redraw);
        let line = log.after_sending("one");
        let request = log.after_sending("none");
        let cookie = log.after_sending("cookie");
        println!(
            "{tab:?}: a frame {frame:?}, a line {line:?}, a request {request:?}, a cookie {cookie:?}"
        );
        times.insert(format!("{tab:?}, a line"), line);
        times.insert(format!("{tab:?}, a request"), request);
        times.insert(format!("{tab:?}, a cookie"), cookie);
    }
    for (step, took) in times {
        assert!(took < Duration::from_millis(4), "{step}: {took:?}");
    }
}
