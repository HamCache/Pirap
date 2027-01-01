mod common;

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::channel;
use std::thread;
use std::time::{Duration, Instant};

use common::requests::{in_orders, open_requests, path, request, shop_with};
use common::server::SlowServer;
use common::shop::{SHOP, Shop, dev, dev_document, head, pairs};
use common::{Fakes, Opened, open, root};
use gpui_kit::test::{TestQueryExt as _, TestWindowExt as _};
use gpui_kit::{ScrollDelta, TestAppContext, point, px};
use pirap_application::ports::{DocumentStore as _, SendError, StoreError};
use pirap_application::testing::{FakeSender, MemoryDocuments, MemoryGit, MemoryWorkspace};
use pirap_domain::history::SendResult;
use pirap_domain::request::{ProxyChoice, ProxyServer, Request};
use pirap_domain::{
    AuthData, Document, Event, Group, RedactedText, SecretSlot, SecretValue, Settings,
};
use pirap_ui::dev::states::{self, variable};
use pirap_ui::screens::choose::model::Chooser;
use pirap_ui::screens::environment::model::{EnvironmentModel, Shown};
use pirap_ui::screens::environment::states as drafts;
use pirap_ui::screens::request::model::RequestCommand;
use pirap_ui::shared::variables::AnswersVariables as _;
use pirap_ui::shared::{Command, Menu};

const TOKEN: &str = "demo-token-not-real";
const BASE_URL: usize = 0;
const API_TOKEN: usize = 2;
const TYPED: &str = "http://localhost:4000";

fn set(app: &mut Opened<'_>, model: EnvironmentModel) {
    let screen = environment(app);
    app.cx.update(|window, cx| {
        screen.update(cx, |screen, cx| screen.set(model, window, cx));
    });
    app.settle();
}

fn environment(app: &mut Opened<'_>) -> gpui_kit::Entity<pirap_ui::screens::EnvironmentScreen> {
    app.shell
        .read_with(app.cx, |shell, _| shell.environment.clone())
}

fn choose_a_folder(app: &mut Opened<'_>, folder: &str) {
    app.press("cmd-o");
    let folder = PathBuf::from(folder);
    app.cx
        .simulate_path_prompt_response(move |_| Some(vec![folder]));
    app.settle();
}

fn look_at_history_and_back(app: &mut Opened<'_>) {
    app.press("cmd-5");
    assert_eq!(app.menu(), Menu::History);
    app.press("cmd-6");
    assert_eq!(app.menu(), Menu::Environment);
}

fn open_a_folder_and_cancel(app: &mut Opened<'_>) {
    choose_a_folder(app, "/work/other");
    assert!(!app.has("rail"));
    app.click("leave-folder");
    assert!(app.has("rail"));
}

const WAYS_OUT: [fn(&mut Opened<'_>); 2] = [look_at_history_and_back, open_a_folder_and_cancel];

#[gpui_kit::test]
fn a_secret_that_was_asked_for_in_an_older_visit_stays_hidden(cx: &mut TestAppContext) {
    let shop = Shop::usual();
    let mut app = shop.open(Menu::Environment, cx);
    app.click(("reveal", API_TOKEN));
    assert!(app.says(TOKEN));
    app.click(("reveal", API_TOKEN));
    assert!(!app.says(TOKEN));

    let shell = app.shell.clone();
    let outbox = shell.read_with(app.cx, |shell, _| shell.outbox.clone());
    let ask = Command::RevealSecret {
        document: dev(),
        name: variable("api_token"),
    };
    app.cx.update(|_, cx| outbox.send(ask, cx));
    for menu in [Menu::Settings, Menu::Environment] {
        app.cx
            .update(|_, cx| shell.update(cx, |shell, cx| shell.show(menu, cx)));
    }
    app.settle();
    assert_eq!(app.menu(), Menu::Environment);
    assert!(!app.says(TOKEN));
}

#[gpui_kit::test]
fn another_environment_ends_the_visit(cx: &mut TestAppContext) {
    let mut app = open(&Fakes::default(), Settings::default(), cx);
    app.show("env-list");
    let screen = environment(&mut app);
    let ask = screen.read_with(app.cx, |screen, _| screen.visit());
    let mut other = drafts::dev();
    other.shown = Some(states::environment("staging"));
    set(&mut app, other);
    set(&mut app, drafts::dev());
    let answer = |visit, app: &mut Opened<'_>| {
        let (document, name) = (states::environment("dev"), variable("api_token"));
        app.cx.update(|_, cx| {
            screen.update(cx, |screen, cx| {
                screen.reveal(&document, &name, SecretValue::new(TOKEN), visit, cx);
            });
        });
        app.settle();
        app.says(TOKEN)
    };
    assert!(!answer(ask, &mut app));
    let now = screen.read_with(app.cx, |screen, _| screen.visit());
    assert!(answer(now, &mut app));
}

#[gpui_kit::test]
fn a_shown_secret_is_hidden_on_every_way_out(cx: &mut TestAppContext) {
    for leave in WAYS_OUT {
        let shop = Shop::usual();
        shop.fakes.add_workspace("/work/other");
        let mut app = shop.open(Menu::Environment, cx);
        app.click(("reveal", API_TOKEN));
        assert!(app.says(TOKEN));
        leave(&mut app);
        assert!(!app.says(TOKEN));
        app.close();
    }
}

#[gpui_kit::test]
fn the_chooser_and_another_workspace_hide_a_shown_text(cx: &mut TestAppContext) {
    let mut app = open(&Fakes::default(), Settings::default(), cx);
    let to_the_chooser: fn(&mut Opened<'_>) = |app| {
        let shell = app.shell.clone();
        app.cx.update(|_, cx| {
            shell.update(cx, |shell, cx| {
                shell.choose(Chooser::default(), cx);
                shell.leave_choosing(Chooser::default(), cx);
            });
        });
        app.settle();
    };
    let to_a_workspace: fn(&mut Opened<'_>) = |app| {
        let shell = app.shell.clone();
        app.cx
            .update(|_, cx| shell.update(cx, |shell, cx| shell.enter(root("/work/other"), cx)));
        app.settle();
    };
    for go in [to_the_chooser, to_a_workspace] {
        app.show("env-stray");
        let stray = SecretValue::new("demo-stray-not-real");
        let mut model = drafts::dev();
        model.strays = vec![stray];
        model.rows[3].value = Shown::Revealed(SecretValue::new(TOKEN));
        set(&mut app, model);
        app.click(("reveal-stray", 0_usize));
        assert!(app.says("demo-stray-not-real"));
        assert!(app.says(TOKEN));
        go(&mut app);
        assert!(app.has("strays"));
        assert!(!app.says("demo-stray-not-real"));
        assert!(!app.says(TOKEN));
    }
}

#[gpui_kit::test]
fn an_input_with_a_shown_secret_closes_and_changes_nothing(cx: &mut TestAppContext) {
    for leave in WAYS_OUT {
        let shop = Shop::usual();
        shop.fakes.add_workspace("/work/other");
        let mut app = shop.open(Menu::Environment, cx);
        app.click(("reveal", API_TOKEN));
        app.click(("variable-value", API_TOKEN));
        let input = format!("edit-value-{API_TOKEN}");
        assert!(app.has(input.clone()));
        let sent = app.sent();
        leave(&mut app);
        let mut sent = sent.take().into_iter();
        assert!(!sent.any(|command| matches!(command, Command::Edit(_))));
        assert!(!app.has(input));
        assert!(!app.says(TOKEN));
        assert!(!app.says("Draft, 1 edit"));
        assert!(!shop.has_draft("main", &dev()));
        app.close();
    }
}

#[gpui_kit::test]
fn a_half_typed_value_is_kept_on_every_way_out(cx: &mut TestAppContext) {
    for leave in WAYS_OUT {
        let shop = Shop::usual();
        shop.fakes.add_workspace("/work/other");
        let mut app = shop.open(Menu::Environment, cx);
        app.click(("variable-value", BASE_URL));
        app.replace(TYPED);
        leave(&mut app);
        assert!(app.says(TYPED));
        assert!(app.says("Draft, 1 edit"));
        app.close();
    }
}

#[gpui_kit::test]
fn a_half_typed_value_never_reaches_another_workspace(cx: &mut TestAppContext) {
    let shop = Shop::usual();
    let documents = MemoryDocuments::with([(dev(), dev_document())]);
    let other = MemoryWorkspace::new(documents, MemoryGit::without_repository());
    shop.fakes.workspaces.add(root("/work/other"), other);
    let mut app = shop.open(Menu::Environment, cx);
    app.click(("variable-value", BASE_URL));
    app.replace(TYPED);
    app.send(Command::OpenWorkspace(root("/work/other")));
    assert_eq!(app.label("workspace"), "Workspace: other");
    assert!(app.says("http://localhost:3000"));
    assert!(!app.says(TYPED));
    app.send(Command::OpenWorkspace(root(SHOP)));
    assert!(app.says(TYPED));
    assert_eq!(
        shop.on_disk(&dev())[..1],
        pairs(&[("base_url", "http://localhost:3000")])
    );
}

#[gpui_kit::test]
fn an_input_that_waits_for_a_good_name_stays_with_its_workspace(cx: &mut TestAppContext) {
    let shop = Shop::usual();
    let documents = MemoryDocuments::with([(dev(), dev_document())]);
    let other = MemoryWorkspace::new(documents, MemoryGit::without_repository());
    shop.fakes.workspaces.add(root("/work/other"), other);
    let mut app = shop.open(Menu::Environment, cx);
    app.click(("variable-name", BASE_URL));
    app.replace("LOG");
    look_at_history_and_back(&mut app);
    let input = format!("edit-name-{BASE_URL}");
    assert!(app.has(input.clone()));
    app.click("new-environment");
    assert!(app.has("environment-name"));
    app.send(Command::OpenWorkspace(root("/work/other")));
    assert_eq!(app.label("workspace"), "Workspace: other");
    assert!(!app.has(input));
    assert!(!app.has("environment-name"));
}

#[gpui_kit::test]
fn a_folder_left_by_staying_is_in_the_list(cx: &mut TestAppContext) {
    let shop = Shop::usual();
    shop.fakes.add_workspace("/work/blog");
    let mut app = shop.open(Menu::Environment, cx);
    app.click(("variable-value", 0_usize));
    app.replace("typed");
    let full = Some(StoreError::DiskFull);
    shop.workspace.documents.refuse_drafts(full);
    app.send(Command::OpenWorkspace(root("/work/blog")));
    app.click("stay-here");
    let saved = shop.fakes.saved().recent_workspaces;
    let shown = app.shell.read_with(app.cx, |shell, cx| {
        let list = &shell.chooser.read(cx).model.recent;
        list.iter()
            .map(|recent| recent.root.clone())
            .collect::<Vec<_>>()
    });
    let saved: Vec<_> = saved.into_iter().map(|recent| recent.root).collect();
    assert_eq!(saved[0], root("/work/blog"));
    assert_eq!(shown, saved);
}

const PROXY_URL: &str = "http://127.0.0.1:8080";
const LEAVES: [fn(&mut Opened<'_>); 3] = [
    |app| app.cx.simulate_keystrokes("cmd-q"),
    |app| app.cx.simulate_keystrokes("shift-cmd-w"),
    |app| {
        app.cx.simulate_close();
    },
];

fn reveal_by_rolling(app: &mut Opened<'_>, id: &'static str) {
    for _ in 0..40 {
        let is_seen = app.cx.update(|window, _| {
            let panel = window.find("request-settings").bounds();
            window.try_find(id).is_some_and(|found| {
                let bounds = found.bounds();
                bounds.top() >= panel.top() && bounds.bottom() <= panel.bottom()
            })
        });
        if is_seen {
            return;
        }
        app.cx.update(|window, cx| {
            let delta = ScrollDelta::Pixels(point(px(0.), px(-120.)));
            window.scroll("request-settings", delta, cx);
        });
        app.settle();
    }
    panic!("{id} is never seen");
}

fn type_a_proxy_url(app: &mut Opened<'_>) {
    app.click_row("Orders");
    app.click_row("List");
    app.click("request-section-5");
    reveal_by_rolling(app, "config-proxy");
    app.pick("config-proxy", 3);
    reveal_by_rolling(app, "config-proxy-url");
    app.click("config-proxy-url");
    app.write(PROXY_URL);
}

#[gpui_kit::test]
fn a_proxy_url_typed_and_not_left_is_kept_when_the_app_is_left(cx: &mut TestAppContext) {
    for leave in LEAVES {
        let shop = shop_with([(in_orders("list"), request("List", "GET"))]);
        let mut app = open_requests(&shop, cx);
        type_a_proxy_url(&mut app);
        leave(&mut app);
        app.cx.run_until_parked();
        let documents = &shop.workspace.documents;
        let draft = documents.load_draft(&head("main").branch, &in_orders("list"));
        let draft = format!("{:?}", draft.expect("the drafts can be read"));
        assert!(draft.contains(PROXY_URL), "{draft}");
    }
}

fn own_proxy(name: &str) -> Group {
    Group {
        name: name.to_owned(),
        proxy: ProxyChoice::Custom(ProxyServer {
            url: "http://old.test:1".to_owned(),
            ..ProxyServer::default()
        }),
        ..Group::default()
    }
}

#[gpui_kit::test]
fn a_proxy_url_of_a_group_typed_and_not_left_is_kept_when_the_app_is_left(cx: &mut TestAppContext) {
    let orders = path("collections/orders/collection.yaml");
    let refunds = path("collections/orders/refunds/folder.yaml");
    for (name, tab, file) in [("Orders", 6, &orders), ("Refunds", 5, &refunds)] {
        for leave in LEAVES {
            let shop = Shop::with([
                (orders.clone(), Document::Collection(own_proxy("Orders"))),
                (refunds.clone(), Document::Folder(own_proxy("Refunds"))),
            ]);
            let mut app = open_requests(&shop, cx);
            if name == "Refunds" {
                app.click_arrow("Orders");
            }
            app.click_row(name);
            app.click(format!("group-section-{tab}"));
            app.click("config-proxy-url");
            app.replace(PROXY_URL);
            leave(&mut app);
            app.cx.run_until_parked();
            let documents = &shop.workspace.documents;
            let draft = documents.load_draft(&head("main").branch, file);
            let draft = format!("{:?}", draft.expect("the drafts can be read"));
            assert!(draft.contains(PROXY_URL), "{name}: {draft}");
        }
    }
}

#[gpui_kit::test]
fn a_proxy_url_typed_and_not_left_is_kept_when_the_app_ends_at_once(cx: &mut TestAppContext) {
    let shop = shop_with([(in_orders("list"), request("List", "GET"))]);
    let mut app = open_requests(&shop, cx);
    type_a_proxy_url(&mut app);
    (app.desk.clone()).update(app.cx, |desk, cx| desk.finish(cx));
    let documents = &shop.workspace.documents;
    let draft = documents.load_draft(&head("main").branch, &in_orders("list"));
    let draft = format!("{:?}", draft.expect("the drafts can be read"));
    assert!(draft.contains(PROXY_URL), "{draft}");
}

const CARD: &str = "variable-card";
const IN_THE_CARD: &str = "variable-card-environment";
const LOOKS_SECRET: &str = "made-up-9f8e7d6c5b4a39281706";
const NOT_SAVED: &str = "The value you typed for {name} is not saved.";

fn shop_with_a_card() -> Shop {
    let list = Request {
        url: "{{base_url}}".to_owned(),
        ..request("List", "GET")
    };
    let shop = shop_with([(in_orders("list"), list)]);
    shop.fakes.add_workspace("/work/other");
    shop
}

fn type_in_the_card(app: &mut Opened<'_>, value: &str) {
    app.send(Command::UseEnvironment(Some(dev())));
    app.click_row("Orders");
    app.click_row("List");
    app.click("url");
    app.press("cmd-left");
    app.press("alt-enter");
    app.replace(value);
    assert_eq!(app.find(IN_THE_CARD).value(), Some(value));
}

fn base_url(shop: &Shop) -> String {
    shop.on_disk(&dev())[0].1.clone()
}

fn is_asked_about(app: &mut Opened<'_>, name: &str) -> bool {
    let about = NOT_SAVED.replace("{name}", name);
    app.has("stay-here") && app.says(&about)
}

#[gpui_kit::test]
fn a_value_typed_in_the_card_is_saved_when_the_app_is_left(cx: &mut TestAppContext) {
    for leave in LEAVES {
        let shop = shop_with_a_card();
        let mut app = open_requests(&shop, cx);
        type_in_the_card(&mut app, TYPED);
        leave(&mut app);
        app.cx.run_until_parked();
        assert_eq!(base_url(&shop), TYPED);
        assert!(app.cx.windows().is_empty());
    }
}

#[gpui_kit::test]
fn a_value_typed_in_the_card_is_saved_when_the_app_ends_at_once(cx: &mut TestAppContext) {
    let shop = shop_with_a_card();
    let mut app = open_requests(&shop, cx);
    type_in_the_card(&mut app, TYPED);
    (app.desk.clone()).update(app.cx, |desk, cx| desk.finish(cx));
    assert_eq!(base_url(&shop), TYPED);
}

#[gpui_kit::test]
fn a_value_that_waits_for_an_answer_is_asked_about_when_the_app_is_left(cx: &mut TestAppContext) {
    for leave in LEAVES {
        let shop = shop_with_a_card();
        let before = base_url(&shop);
        let mut app = open_requests(&shop, cx);
        type_in_the_card(&mut app, LOOKS_SECRET);
        leave(&mut app);
        app.settle();
        assert!(is_asked_about(&mut app, "base_url"), "{:?}", app.texts());
        app.click("stay-here");
        assert!(app.has(CARD));
        assert_eq!(app.find(IN_THE_CARD).value(), Some(LOOKS_SECRET));
        leave(&mut app);
        app.settle();
        assert!(is_asked_about(&mut app, "base_url"), "{:?}", app.texts());
        app.cx.update(|window, cx| window.click("leave-anyway", cx));
        app.cx.run_until_parked();
        assert!(app.cx.windows().is_empty());
        assert_eq!(base_url(&shop), before);
    }
}

#[gpui_kit::test]
fn a_value_that_could_not_be_saved_is_asked_about_when_the_app_is_left(cx: &mut TestAppContext) {
    for leave in LEAVES {
        let shop = shop_with_a_card();
        let mut app = open_requests(&shop, cx);
        type_in_the_card(&mut app, TYPED);
        let documents = &shop.workspace.documents;
        documents.break_document(&dev(), Some(StoreError::DiskFull));
        leave(&mut app);
        app.settle();
        assert!(is_asked_about(&mut app, "base_url"), "{:?}", app.texts());
        documents.break_document(&dev(), None);
        app.click("stay-here");
        leave(&mut app);
        app.cx.run_until_parked();
        assert!(app.cx.windows().is_empty());
        assert_eq!(base_url(&shop), TYPED);
    }
}

#[gpui_kit::test]
fn a_value_typed_in_the_card_is_saved_before_another_workspace_opens(cx: &mut TestAppContext) {
    let shop = shop_with_a_card();
    let mut app = open_requests(&shop, cx);
    type_in_the_card(&mut app, TYPED);
    app.send(Command::OpenWorkspace(root("/work/other")));
    assert_eq!(app.label("workspace"), "Workspace: other");
    assert!(!app.has(CARD));
    assert_eq!(base_url(&shop), TYPED);
}

#[gpui_kit::test]
fn a_value_that_waits_for_an_answer_is_asked_about_before_another_workspace_opens(
    cx: &mut TestAppContext,
) {
    let shop = shop_with_a_card();
    let before = base_url(&shop);
    let mut app = open_requests(&shop, cx);
    type_in_the_card(&mut app, LOOKS_SECRET);
    app.send(Command::OpenWorkspace(root("/work/other")));
    assert!(is_asked_about(&mut app, "base_url"), "{:?}", app.texts());
    app.click("stay-here");
    assert_eq!(app.label("workspace"), "Workspace: shop");
    assert_eq!(app.find(IN_THE_CARD).value(), Some(LOOKS_SECRET));
    app.send(Command::OpenWorkspace(root("/work/other")));
    assert!(is_asked_about(&mut app, "base_url"), "{:?}", app.texts());
    app.click("leave-anyway");
    assert_eq!(app.label("workspace"), "Workspace: other");
    assert!(!app.has(CARD));
    assert_eq!(base_url(&shop), before);
}

const HOOKS: &str =
    "The name you typed, Hooks, is not used yet. Press Enter in its field to use it.";

#[gpui_kit::test]
fn a_name_half_typed_in_the_request_tree_is_asked_about(cx: &mut TestAppContext) {
    let to_another_workspace: fn(&mut Opened<'_>) =
        |app| app.send(Command::OpenWorkspace(root("/work/other")));
    for of in [1, 3] {
        for leave in LEAVES.into_iter().chain([to_another_workspace]) {
            let shop = shop_with_a_card();
            let mut app = open_requests(&shop, cx);
            app.pick("new-item", of);
            app.write("Hooks");
            leave(&mut app);
            app.settle();
            assert!(app.has("stay-here"), "{of}");
            assert!(app.says(HOOKS), "{of}: {:?}", app.texts());
            app.click("stay-here");
            assert!(app.has("rail"), "{of}");
            app.close();
        }
    }
}

#[gpui_kit::test]
fn a_name_field_with_nothing_typed_asks_nothing(cx: &mut TestAppContext) {
    for of in [1, 3] {
        let shop = shop_with_a_card();
        let mut app = open_requests(&shop, cx);
        app.pick("new-item", of);
        app.cx.simulate_keystrokes("cmd-q");
        app.cx.run_until_parked();
        assert!(app.cx.windows().is_empty(), "{of}");
    }
}

const AUTH: &str = "request-section-1";
const PASSWORD: &str = "made-up-password";

fn shows_the_password(app: &mut Opened<'_>) -> bool {
    app.cx.update(|window, _| {
        let elements = window.elements();
        elements.iter().any(|one| one.value() == Some(PASSWORD))
    })
}

fn ask_for_the_password(app: &mut Opened<'_>) {
    app.cx.update(|window, cx| {
        window.render_frame(cx);
        window.click("show-auth/password", cx);
    });
}

#[gpui_kit::test]
fn a_secret_of_a_request_asked_for_in_an_older_visit_stays_hidden(cx: &mut TestAppContext) {
    let to_another_section: fn(&mut Opened<'_>) = |app| {
        for section in ["request-section-0", AUTH] {
            app.cx.update(|window, cx| {
                window.render_frame(cx);
                window.click(section, cx);
            });
        }
    };
    let to_another_tab: fn(&mut Opened<'_>) = |app| {
        let outbox = app.shell.read_with(app.cx, |shell, _| shell.outbox.clone());
        for name in ["create", "list"] {
            let show = Command::Request(RequestCommand::Show(in_orders(name)));
            app.cx.update(|_, cx| outbox.send(show, cx));
        }
    };
    let to_another_menu: fn(&mut Opened<'_>) = |app| {
        let shell = app.shell.clone();
        for menu in [Menu::Settings, Menu::Request] {
            app.cx
                .update(|_, cx| shell.update(cx, |shell, cx| shell.show(menu, cx)));
        }
    };
    let fields = [("type", "basic"), ("username", "shop-admin")];
    let fields = fields.map(|(key, value)| (key.to_owned(), value.into()));
    let list = Request {
        auth: Some(AuthData(fields.into_iter().collect())),
        ..request("List", "GET")
    };
    let ways = [to_another_section, to_another_tab, to_another_menu];
    for (way, go_and_come_back) in ways.into_iter().enumerate() {
        let requests = [
            (in_orders("list"), list.clone()),
            (in_orders("create"), request("Create", "POST")),
        ];
        let shop = shop_with(requests);
        let slot = SecretSlot::auth_field("password");
        shop.put_secret_in(&in_orders("list"), slot, PASSWORD);
        let mut app = open_requests(&shop, cx);
        app.click_row("Orders");
        app.click_row("List");
        app.click(AUTH);
        ask_for_the_password(&mut app);
        app.settle();
        assert!(shows_the_password(&mut app), "{way}");
        app.click("show-auth/password");
        assert!(!shows_the_password(&mut app), "{way}");

        ask_for_the_password(&mut app);
        go_and_come_back(&mut app);
        app.settle();
        assert!(app.has("show-auth/password"), "{way}");
        assert!(!shows_the_password(&mut app), "{way}");
        app.close();
    }
}

const LONGEST: Duration = Duration::from_secs(20);

fn results_in_history(shop: &Shop) -> Vec<SendResult<RedactedText>> {
    let written = shop.workspace.history.written().into_iter();
    let results = written.filter_map(|entry| match entry.event {
        Event::RequestSent { result, .. } => Some(result),
        _ => None,
    });
    results.collect()
}

fn quit(app: &mut Opened<'_>) {
    let desk = app.desk.clone();
    desk.update(app.cx, |desk, cx| desk.finish(cx));
}

#[gpui_kit::test]
fn a_send_that_a_quit_cuts_off_is_in_history_as_stopped(cx: &mut TestAppContext) {
    let mut shop = shop_with([(in_orders("list"), request("List", "GET"))]);
    let (got_it, has_got_it) = channel();
    shop.fakes.sender = Arc::new(FakeSender::new(move |_, stop| {
        let _ = got_it.send(());
        let started = Instant::now();
        while !stop.is_stopped() {
            assert!(started.elapsed() < LONGEST, "nobody stops the send");
            thread::sleep(Duration::from_millis(1));
        }
        thread::sleep(Duration::from_millis(50));
        Err(SendError::Stopped)
    }));
    let mut app = open_requests(&shop, cx);
    app.click_row("Orders");
    app.click_row("List");
    app.click("send");
    assert_eq!(has_got_it.recv_timeout(LONGEST), Ok(()));
    assert_eq!(results_in_history(&shop), []);
    quit(&mut app);
    assert_eq!(results_in_history(&shop), [SendResult::Stopped]);
}

#[gpui_kit::test]
fn a_send_that_hears_no_stop_holds_a_quit_only_for_a_moment(cx: &mut TestAppContext) {
    let server = SlowServer::that_hears_no_stop();
    let mut shop = shop_with([(in_orders("list"), request("List", "GET"))]);
    shop.fakes.sender = server.sender();
    let mut app = open_requests(&shop, cx);
    app.click_row("Orders");
    app.click_row("List");
    app.click("send");
    let started = Instant::now();
    while server.got().is_empty() {
        assert!(started.elapsed() < LONGEST, "the server never gets it");
        thread::sleep(Duration::from_millis(1));
    }
    let asked = Instant::now();
    quit(&mut app);
    let took = asked.elapsed();
    server.answer("http://shop.test/List", 200, "late");
    assert!(took < Duration::from_secs(5), "{took:?}");
}
