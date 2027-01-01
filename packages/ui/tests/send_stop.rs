mod common;

use std::io::ErrorKind;
use std::sync::Arc;
use std::time::{Duration, Instant};

use common::Opened;
use common::requests::{document, enter, in_orders, open_requests, path, request, shop_with};
use common::server::SlowServer;
use common::shop::{Shop, dev, dev_document, staging};
use gpui_kit::base::test_support::texts;
use gpui_kit::test::TestQueryExt as _;
use gpui_kit::{Modifiers, TestAppContext};
use pirap_application::ports::{DocumentStore, ScriptMoment, SendError};
use pirap_application::session::EditPlace;
use pirap_application::testing::{FakeScripts, FakeSender, answer_to, outcome_of};
use pirap_domain::request::{
    Body, BodyKind, ClientCertificate, GraphQl, ProxyChoice, ProxyServer, Request,
};
use pirap_domain::{
    Address, AuthData, Cookies, DocPath, Document, Group, LanguageCode, SecretSlot, Settings,
    Timestamp, VarName, Variable,
};
use pirap_ui::screens::request::model::{FilePlace, Question, RequestCommand};
use pirap_ui::shared::{Command, Menu};

const LIST: &str = "http://shop.test/List";
const CREATE: &str = "http://shop.test/Create";
const A_WHILE: i64 = 1000;

fn shop(server: &SlowServer) -> Shop {
    let mut shop = shop_with([
        (in_orders("list"), request("List", "GET")),
        (in_orders("create"), request("Create", "POST")),
    ]);
    shop.fakes.sender = server.sender();
    shop
}

fn open_both<'a>(shop: &Shop, cx: &'a mut TestAppContext) -> Opened<'a> {
    let mut app = open_requests(shop, cx);
    app.click_row("Orders");
    for name in ["List", "Create"] {
        let row = app.row(name);
        app.click_twice(("request", row));
    }
    app.click(("tab", 0_usize));
    app
}

fn wait(app: &mut Opened<'_>, what: &str, is_so: impl Fn(&mut Opened<'_>) -> bool) {
    let started = Instant::now();
    loop {
        app.settle();
        if is_so(app) {
            return;
        }
        let is_late = started.elapsed() > Duration::from_secs(20);
        assert!(!is_late, "{what}: {:?}", app.texts());
        std::thread::sleep(Duration::from_millis(2));
    }
}

fn later(shop: &Shop) {
    shop.fakes.clock.advance_millis(A_WHILE);
}

fn starts(app: &mut Opened<'_>, text: &str) -> bool {
    app.texts().iter().any(|shown| shown.starts_with(text))
}

#[gpui_kit::test]
fn send_is_stop_at_the_same_place_until_the_answer(cx: &mut TestAppContext) {
    let server = SlowServer::default();
    let shop = shop(&server);
    let mut app = open_both(&shop, cx);
    let place = app.find("send").bounds();
    app.click("send");
    assert_eq!(app.label("send"), "Stop");
    assert_eq!(app.find("send").bounds(), place);
    assert!(app.is_focused("send"));
    assert!(app.says("Sending"));
    wait(&mut app, "the server gets it", |_| server.got() == [LIST]);

    server.answer(LIST, 201, "{\"id\": 1042}");
    wait(&mut app, "the answer is shown", |app| {
        app.says("201 Created")
    });
    assert_eq!(app.label("send"), "Send");
    assert_eq!(app.find("send").bounds(), place);
    assert!(app.is_focused("send"));
    assert!(app.says("84 ms"));
    assert!(app.says("12 B"));
}

#[gpui_kit::test]
fn stop_ends_at_once_and_a_late_answer_is_not_shown(cx: &mut TestAppContext) {
    let server = SlowServer::that_hears_no_stop();
    let shop = shop(&server);
    let mut app = open_both(&shop, cx);
    app.click("send");
    wait(&mut app, "the server gets it", |_| server.got() == [LIST]);
    later(&shop);
    app.click("send");
    assert_eq!(app.label("send"), "Send");
    assert!(app.says("Stopped"));
    assert!(starts(
        &mut app,
        "The server may have received the request."
    ));
    server.answer(LIST, 200, "late");
    wait(&mut app, "the late answer", |_| server.answered() == 1);
    assert!(app.says("Stopped"));

    later(&shop);
    app.change_url(CREATE);
    app.click("send-again");
    assert_eq!(app.label("send"), "Stop");
    server.answer(CREATE, 201, "new");
    wait(&mut app, "the new answer", |app| {
        assert!(!app.says("200 OK"));
        app.says("201 Created")
    });
}

#[gpui_kit::test]
fn the_server_side_of_a_stopped_request_sees_the_stop(cx: &mut TestAppContext) {
    let server = SlowServer::default();
    let shop = shop(&server);
    let mut app = open_both(&shop, cx);
    app.press("cmd-enter");
    wait(&mut app, "the server gets it", |_| server.got() == [LIST]);
    later(&shop);
    app.press("cmd-enter");
    assert_eq!(app.label("send"), "Stop", "sending again waits");
    app.press("cmd-.");
    assert!(app.says("Stopped"));
    wait(&mut app, "the stop arrives", |_| server.saw_a_stop(LIST));
    assert_eq!(server.got(), [LIST]);
}

#[gpui_kit::test]
fn the_key_stops_a_send_that_has_just_begun(cx: &mut TestAppContext) {
    let server = SlowServer::default();
    let shop = shop(&server);
    let mut app = open_both(&shop, cx);
    app.press("cmd-enter");
    wait(&mut app, "the server gets it", |_| server.got() == [LIST]);
    app.press("cmd-.");
    assert_eq!(app.label("send"), "Send");
    assert!(app.says("Stopped"));
    wait(&mut app, "the stop arrives", |_| server.saw_a_stop(LIST));
}

#[gpui_kit::test]
fn a_send_that_breaks_gives_the_tab_back(cx: &mut TestAppContext) {
    let mut shop = shop(&SlowServer::default());
    shop.fakes.sender = Arc::new(FakeSender::new(|order, _| {
        assert!(order.url != LIST, "this fake breaks at {LIST}");
        Ok(answer_to(order, 200, &[], "hello"))
    }));
    let mut app = open_both(&shop, cx);
    app.click("send");
    wait(&mut app, "the tab is free", |app| {
        app.label("send") == "Send"
    });
    assert!(app.says("No response yet"));
    assert!(app.has("toast"), "{:?}", app.texts());
    later(&shop);
    app.change_url(CREATE);
    app.click("send");
    wait(&mut app, "the next answer", |app| app.says("200 OK"));
}

#[gpui_kit::test]
fn a_double_click_counts_once_even_after_a_quick_answer(cx: &mut TestAppContext) {
    let mut shop = shop(&SlowServer::default());
    shop.fakes.sender = Arc::new(FakeSender::default());
    let sender = shop.fakes.sender.clone();
    let mut app = open_both(&shop, cx);
    app.click("send");
    wait(&mut app, "the first answer", |app| app.says("200 OK"));
    app.click("send");
    assert_eq!(app.label("send"), "Send", "it is too soon");
    shop.fakes.clock.advance_millis(399);
    app.click("send");
    assert_eq!(sender.orders().len(), 1);
    shop.fakes.clock.advance_millis(1);
    app.click("send");
    wait(&mut app, "the second request", |_| {
        sender.orders().len() == 2
    });
}

#[gpui_kit::test]
fn a_double_click_on_stop_does_not_send_again(cx: &mut TestAppContext) {
    let server = SlowServer::default();
    let shop = shop(&server);
    let mut app = open_both(&shop, cx);
    app.click_twice("send");
    assert_eq!(
        app.label("send"),
        "Stop",
        "the second click does not stop it"
    );
    later(&shop);
    app.click_twice("send");
    assert_eq!(app.label("send"), "Send");
    assert!(app.says("Stopped"));
}

#[gpui_kit::test]
fn each_tab_sends_and_stops_by_itself(cx: &mut TestAppContext) {
    let server = SlowServer::default();
    let shop = shop(&server);
    let mut app = open_both(&shop, cx);
    app.click("send");
    app.click(("tab", 1_usize));
    assert_eq!(app.label("send"), "Send");
    app.click("send");
    wait(&mut app, "both are sent", |_| server.got().len() == 2);
    later(&shop);
    app.click("send");
    assert!(app.says("Stopped"));
    server.answer(LIST, 204, "");
    app.click(("tab", 0_usize));
    wait(&mut app, "the other answer", |app| {
        app.says("204 No Content")
    });
    app.click(("tab", 1_usize));
    assert!(app.says("Stopped"));
    wait(&mut app, "only one stop", |_| server.saw_a_stop(CREATE));
    assert!(!server.saw_a_stop(LIST));
}

#[gpui_kit::test]
fn closing_the_tab_of_a_running_request_stops_it(cx: &mut TestAppContext) {
    let server = SlowServer::default();
    let shop = shop(&server);
    let mut app = open_both(&shop, cx);
    app.click("send");
    wait(&mut app, "the server gets it", |_| server.got() == [LIST]);
    app.press("cmd-w");
    assert_eq!(app.tabs(), ["POST Create*"]);
    wait(&mut app, "the stop arrives", |_| server.saw_a_stop(LIST));
    app.click_row("List");
    assert!(app.says("No response yet"));
}

#[gpui_kit::test]
fn an_answer_stays_with_the_branch_it_was_sent_from(cx: &mut TestAppContext) {
    let server = SlowServer::default();
    let shop = shop(&server);
    let mut app = open_both(&shop, cx);
    app.click("send");
    wait(&mut app, "the server gets it", |_| server.got() == [LIST]);
    shop.switch_git_to("feature");
    app.settle();
    app.click_row("List");
    assert_eq!(app.label("send"), "Send");
    assert!(app.says("No response yet"));
    server.answer(LIST, 200, "of main");
    wait(&mut app, "it ends", |app| {
        let desk = app.desk.clone();
        desk.read_with(app.cx, |_, _| shop.fakes.sender.orders().len() == 1)
    });
    assert!(!app.says("200 OK"));
    shop.switch_git_to("main");
    wait(&mut app, "the answer is at home", |app| app.says("200 OK"));
    assert!(!server.saw_a_stop(LIST));
}

#[gpui_kit::test]
fn a_problem_says_what_happened_and_offers_a_way(cx: &mut TestAppContext) {
    let server = SlowServer::default();
    let shop = shop(&server);
    server.reply(LIST, |_| {
        Err(SendError::NotConnected {
            address: "shop.test:80".to_owned(),
            kind: ErrorKind::ConnectionRefused,
        })
    });
    let mut app = open_both(&shop, cx);
    app.click("send");
    let title = "Can't connect to shop.test:80";
    wait(&mut app, "the problem", |app| app.says(title));
    assert_eq!(app.label("send"), "Send");
    assert!(app.has("send-again"));
    app.click("way-out");
    assert_eq!(app.menu(), pirap_ui::shared::Menu::Environment);
}

#[gpui_kit::test]
fn missing_values_are_listed_with_a_way_to_each(cx: &mut TestAppContext) {
    let server = SlowServer::default();
    let shop = shop(&server);
    let mut app = open_both(&shop, cx);
    app.change_url("http://{{nowhere}}/:id");
    app.click("send");
    wait(&mut app, "the problem", |app| {
        app.says("2 values are missing")
    });
    assert!(app.says("nowhere has no value"));
    assert!(app.says(":id in the URL has no value"));
    assert!(server.got().is_empty());
    assert!(app.has(("fill", 0_usize)));
    assert!(app.has(("fill", 1_usize)));
}

fn with_a_secret(server: &SlowServer) -> Shop {
    let secretly = Request {
        url: "http://shop.test/{{api_token}}".to_owned(),
        ..request("List", "GET")
    };
    let mut shop = shop_with([(in_orders("list"), secretly)]);
    shop.fakes.sender = server.sender();
    shop
}

fn open_secretly<'a>(shop: &Shop, cx: &'a mut TestAppContext) -> Opened<'a> {
    let mut app = open_requests(shop, cx);
    app.send(pirap_ui::shared::Command::UseEnvironment(Some(dev())));
    app.click_row("Orders");
    let row = app.row("List");
    app.click_twice(("request", row));
    app
}

const SECRETLY: &str = "http://shop.test/demo-token-not-real";

#[gpui_kit::test]
fn a_secret_for_a_new_host_waits_for_the_answer_of_the_user(cx: &mut TestAppContext) {
    let server = SlowServer::default();
    let shop = with_a_secret(&server);
    let mut app = open_secretly(&shop, cx);
    app.click("send");
    wait(&mut app, "the question", |app| app.has("refuse-host"));
    assert!(app.says("Send api_token to shop.test?"));
    assert!(app.is_focused("refuse-host"));
    assert_eq!(app.label("send"), "Stop");
    assert!(server.got().is_empty());
    app.click("refuse-host");
    wait(&mut app, "nothing is sent", |app| {
        app.says("The request was not sent")
    });
    assert!(server.got().is_empty());

    later(&shop);
    app.click("send");
    wait(&mut app, "the question again", |app| app.has("refuse-host"));
    later(&shop);
    app.click("approve-host");
    assert!(!app.has("refuse-host"));
    wait(&mut app, "it is sent", |_| server.got() == [SECRETLY]);
    server.answer(SECRETLY, 200, "");
    wait(&mut app, "the answer", |app| app.says("200 OK"));

    later(&shop);
    app.click("send");
    wait(&mut app, "no question any more", |_| {
        server.got().len() == 2
    });
    assert!(!app.has("refuse-host"));
    server.answer(SECRETLY, 200, "");
}

#[gpui_kit::test]
fn saved_cookies_on_a_route_that_is_not_checked_wait_for_the_answer_too(cx: &mut TestAppContext) {
    let server = SlowServer::default();
    let mut unchecked = Request {
        url: "https://shop.test/List".to_owned(),
        ..request("List", "GET")
    };
    unchecked.settings.verify_tls = false;
    let mut shop = shop_with([(in_orders("list"), unchecked)]);
    shop.fakes.sender = server.sender();
    let from = Address::of("https://shop.test/").unwrap();
    let take = |cookies: &mut Cookies| {
        let now = Timestamp::from_millis(0);
        cookies.take("id=blue-horse-7", &from, now).unwrap();
    };
    shop.workspace.documents.change_cookies(&take).unwrap();
    let mut app = open_secretly(&shop, cx);
    app.click("send");
    wait(&mut app, "the question", |app| app.has("refuse-host"));
    assert!(app.says("Send the saved cookies to shop.test?"));
    assert!(app.says("Cookies"));
    assert!(app.says("certificate not checked"));
    app.click("refuse-host");
    wait(&mut app, "nothing is sent", |app| {
        app.says("The request was not sent")
    });
    assert!(server.got().is_empty());
}

#[gpui_kit::test]
fn a_stop_ends_the_question_about_a_host(cx: &mut TestAppContext) {
    let server = SlowServer::default();
    let shop = with_a_secret(&server);
    let mut app = open_secretly(&shop, cx);
    app.click("send");
    wait(&mut app, "the question", |app| app.has("refuse-host"));
    later(&shop);
    app.press("cmd-.");
    assert!(!app.has("refuse-host"));
    assert!(app.says("Stopped"));
    assert!(server.got().is_empty());
}

#[gpui_kit::test]
fn the_question_of_another_branch_waits_until_the_user_is_back(cx: &mut TestAppContext) {
    let server = SlowServer::default();
    let shop = with_a_secret(&server);
    let mut app = open_secretly(&shop, cx);
    app.click("send");
    wait(&mut app, "the question", |app| app.has("refuse-host"));
    shop.switch_git_to("feature");
    app.settle();
    assert!(!app.has("refuse-host"));
    shop.switch_git_to("main");
    app.settle();
    app.click("refuse-host");
    wait(&mut app, "nothing is sent", |app| {
        app.says("The request was not sent")
    });
    assert!(server.got().is_empty());
}

#[gpui_kit::test]
fn a_request_that_skips_the_check_of_tls_says_so(cx: &mut TestAppContext) {
    let mut careless = request("List", "GET");
    careless.settings.verify_tls = false;
    let shop = shop_with([(in_orders("list"), careless)]);
    let mut app = open_requests(&shop, cx);
    app.click_row("Orders");
    app.click_row("List");
    assert!(starts(&mut app, "This request skips TLS verification"));
    app.click("turn-tls-on");
    assert!(!starts(&mut app, "This request skips TLS verification"));
    assert!(app.page().request.settings.verify_tls);
}

#[gpui_kit::test]
fn an_answer_has_its_headers_cookies_and_tests(cx: &mut TestAppContext) {
    let server = SlowServer::default();
    let shop = shop(&server);
    server.reply(LIST, |order| {
        let headers = [
            ("X-Kind", "order"),
            ("Set-Cookie", "id=7; Path=/; HttpOnly"),
        ];
        Ok(answer_to(order, 200, &headers, "hello"))
    });
    let mut app = open_both(&shop, cx);
    app.click("send");
    wait(&mut app, "the answer", |app| app.says("200 OK"));
    let elements = app.cx.update(|window, _| window.elements());
    assert!(elements.iter().any(|one| one.value() == Some("hello")));
    app.click("answer-parts-1");
    assert!(app.says("X-Kind"));
    app.click("answer-parts-2");
    assert!(app.says("Path=/; HttpOnly"));
    app.click("answer-parts-3");
    assert!(app.says("No tests ran."));
}

fn start_a_new_request_and_send(app: &mut Opened<'_>, server: &SlowServer) {
    app.press("cmd-t");
    app.change_url(LIST);
    app.click("send");
    wait(app, "the server gets it", |_| server.got() == [LIST]);
}

fn discard_and_start_over(app: &mut Opened<'_>) {
    app.click("discard-request");
    app.click("confirm-discard");
    assert!(app.says("No open tabs"));
    app.press("cmd-t");
}

#[gpui_kit::test]
fn discarding_a_new_request_takes_its_answer_with_it(cx: &mut TestAppContext) {
    let server = SlowServer::default();
    let shop = shop(&server);
    let mut app = open_requests(&shop, cx);
    start_a_new_request_and_send(&mut app, &server);
    server.answer(LIST, 200, "old answer");
    wait(&mut app, "the answer", |app| app.says("200 OK"));
    discard_and_start_over(&mut app);
    assert!(app.says("No response yet"));
    assert!(!app.says("200 OK"));
}

#[gpui_kit::test]
fn discarding_a_new_request_stops_its_send(cx: &mut TestAppContext) {
    let server = SlowServer::default();
    let shop = shop(&server);
    let mut app = open_requests(&shop, cx);
    start_a_new_request_and_send(&mut app, &server);
    discard_and_start_over(&mut app);
    assert_eq!(app.label("send"), "Send");
    wait(&mut app, "the stop arrives", |_| server.saw_a_stop(LIST));
}

#[gpui_kit::test]
fn a_send_and_its_answer_follow_the_branch_that_git_init_names(cx: &mut TestAppContext) {
    let server = SlowServer::default();
    let shop = shop(&server);
    shop.workspace.git.switch_to(common::shop::no_git());
    let mut app = open_both(&shop, cx);
    app.click("send");
    wait(&mut app, "the server gets it", |_| server.got() == [LIST]);
    shop.switch_git_to("main");
    app.settle();
    assert_eq!(app.label("send"), "Stop");
    server.answer(LIST, 200, "after git init");
    wait(&mut app, "the answer", |app| app.says("200 OK"));
    assert!(!server.saw_a_stop(LIST));
}

#[gpui_kit::test]
fn choose_file_of_a_failure_fills_the_certificate_field_that_is_empty(cx: &mut TestAppContext) {
    let server = SlowServer::default();
    let mut one = request("List", "GET");
    one.url = "https://shop.test/List".to_owned();
    one.settings.client_certificate = Some(pirap_domain::request::ClientCertificate::Pfx {
        file: String::new(),
        passphrase: String::new(),
        extra: Default::default(),
    });
    let mut shop = shop_with([(in_orders("list"), one)]);
    shop.fakes.sender = server.sender();
    shop.fakes.files.put("/work/shop/a.pfx", "x");
    let mut app = open_requests(&shop, cx);
    app.click_row("Orders");
    app.click_row("List");
    app.click("send");
    wait(&mut app, "the failure", |app| {
        app.labels().iter().any(|label| label == "Choose file")
    });
    let found = app
        .cx
        .update(|window, _| gpui_kit::test::TestQueryExt::elements(window));
    let button = found.iter().find(|one| one.label() == Some("Choose file"));
    let place = button.expect("the button").bounds().center();
    app.cx.simulate_click(place, gpui_kit::Modifiers::default());
    app.settle();
    app.cx
        .simulate_path_prompt_response(|_| Some(vec!["/work/shop/a.pfx".into()]));
    app.settle();
    let certificate = app.page().request.settings.client_certificate;
    let filled = matches!(
        &certificate,
        Some(pirap_domain::request::ClientCertificate::Pfx { file, .. }) if file == "a.pfx"
    );
    assert!(filled, "{certificate:?}");
}

fn with_a_token_to_get(server: &SlowServer) -> Shop {
    let fields = [
        ("type", "oauth2"),
        ("grant", "client_credentials"),
        ("token_url", "http://login.test/token"),
        ("client_id", "shop"),
    ];
    let fields = fields.map(|(key, value)| (key.to_owned(), value.into()));
    let one = Request {
        auth: Some(pirap_domain::AuthData(fields.into_iter().collect())),
        ..request("List", "GET")
    };
    let mut shop = shop_with([(in_orders("list"), one)]);
    shop.fakes.sender = server.sender();
    let secret = pirap_domain::SecretSlot::auth_field("client_secret");
    shop.put_secret_in(&in_orders("list"), secret, "made-up");
    shop
}

#[gpui_kit::test]
fn cmd_period_ends_the_question_of_a_token(cx: &mut TestAppContext) {
    use pirap_ui::screens::request::model::{RequestCommand, TokenCommand};
    let server = SlowServer::default();
    let shop = with_a_token_to_get(&server);
    let mut app = open_requests(&shop, cx);
    app.click_row("Orders");
    app.click_row("List");
    let get = TokenCommand::Get(in_orders("list"));
    app.send(pirap_ui::shared::Command::Request(RequestCommand::Token(
        get,
    )));
    wait(&mut app, "the question", |app| app.has("refuse-host"));
    later(&shop);
    app.press("cmd-.");
    assert!(!app.has("refuse-host"));
    assert!(server.got().is_empty());
}

fn two_that_ask(server: &SlowServer) -> Shop {
    let secretly = |name: &str| Request {
        url: format!("http://{}.test/{{{{api_token}}}}", name.to_lowercase()),
        ..request(name, "GET")
    };
    let mut shop = shop_with([
        (in_orders("list"), secretly("List")),
        (in_orders("create"), secretly("Create")),
    ]);
    shop.fakes.sender = server.sender();
    shop
}

fn open_the_two<'a>(shop: &Shop, cx: &'a mut TestAppContext) -> Opened<'a> {
    let mut app = open_both(shop, cx);
    app.send(Command::UseEnvironment(Some(dev())));
    app
}

fn asks(app: &mut Opened<'_>, host: &str) -> bool {
    app.says(&format!("Send api_token to {host}?"))
}

fn send_and_ask(app: &mut Opened<'_>, name: &str) {
    let send = RequestCommand::Send(in_orders(name));
    app.send(Command::Request(send));
}

fn question_on_screen(app: &mut Opened<'_>) -> u64 {
    let shell = app.shell.clone();
    let question = shell.read_with(app.cx, |shell, cx| {
        shell.request.read(cx).model.question.clone()
    });
    match question {
        Some(Question::NewHost { question, .. }) => question,
        other => panic!("{other:?}"),
    }
}

#[gpui_kit::test]
fn a_host_question_cannot_be_approved_before_it_can_be_read(cx: &mut TestAppContext) {
    let server = SlowServer::default();
    let shop = with_a_secret(&server);
    let mut app = open_secretly(&shop, cx);
    app.click("send");
    wait(&mut app, "the question", |app| app.has("approve-host"));
    app.click("approve-host");
    assert!(asks(&mut app, "shop.test"), "{:?}", app.texts());
    assert!(server.got().is_empty());
    shop.fakes.clock.advance_millis(300);
    app.click("approve-host");
    assert!(!app.has("approve-host"));
    wait(&mut app, "it is sent", |_| server.got() == [SECRETLY]);
    server.answer(SECRETLY, 200, "");
}

fn ask_in(environment: &DocPath, app: &mut Opened<'_>, shop: &Shop) -> Vec<String> {
    app.send(Command::UseEnvironment(Some(environment.clone())));
    later(shop);
    app.click("send");
    wait(app, "the question", |app| app.has("refuse-host"));
    let texts = app.texts();
    app.click("refuse-host");
    texts
}

fn has(texts: &[String], wanted: &str) -> bool {
    texts.iter().any(|text| text == wanted)
}

#[gpui_kit::test]
fn a_secret_of_two_environments_is_told_apart_by_the_environment(cx: &mut TestAppContext) {
    let server = SlowServer::default();
    let shop = with_a_secret(&server);
    let documents = &shop.workspace.documents;
    documents.edit_outside(staging(), dev_document());
    shop.put_secret(&staging(), "api_token", "demo-of-staging-not-real");
    let mut app = open_secretly(&shop, cx);
    let in_dev = ask_in(&dev(), &mut app, &shop);
    assert!(has(&in_dev, "Source"), "{in_dev:?}");
    assert!(has(&in_dev, "Environment dev"), "{in_dev:?}");
    let in_staging = ask_in(&staging(), &mut app, &shop);
    assert!(has(&in_staging, "Environment staging"), "{in_staging:?}");
    assert!(!has(&in_staging, "Environment dev"), "{in_staging:?}");
}

#[gpui_kit::test]
fn a_secret_of_the_auth_is_told_apart_from_a_variable_with_its_name(cx: &mut TestAppContext) {
    let server = SlowServer::default();
    let bearer = [("type".to_owned(), "bearer".into())];
    let one = Request {
        url: "http://shop.test/{{token}}".to_owned(),
        auth: Some(AuthData(bearer.into_iter().collect())),
        ..request("List", "GET")
    };
    let mut shop = shop_with([(in_orders("list"), one)]);
    shop.fakes.sender = server.sender();
    let mut with_a_token = Group {
        name: "Orders".to_owned(),
        ..Group::default()
    };
    let token = VarName::parse("token").expect("a name");
    with_a_token.variables.push(Variable::secret(token));
    let orders = path("collections/orders/collection.yaml");
    let documents = &shop.workspace.documents;
    documents.edit_outside(orders.clone(), Document::Collection(with_a_token));
    shop.put_secret(&orders, "token", "made-up-of-orders");
    let of_the_auth = SecretSlot::auth_field("token");
    shop.put_secret_in(&in_orders("list"), of_the_auth, "made-up-of-the-auth");
    let mut app = open_secretly(&shop, cx);
    let texts = ask_in(&dev(), &mut app, &shop);
    for wanted in ["Collection Orders", "Auth of this request"] {
        assert!(has(&texts, wanted), "{wanted}: {texts:?}");
    }
}

#[gpui_kit::test]
fn two_files_with_one_name_are_told_apart_by_their_path(cx: &mut TestAppContext) {
    for written in ["june/report.pdf", "july/report.pdf"] {
        let real = format!("/work/shop/{written}");
        let texts = question_about_a_file(written, &real, cx);
        assert!(has(&texts, "Send report.pdf to shop.test?"), "{texts:?}");
        assert!(has(&texts, written), "{texts:?}");
    }
}

#[gpui_kit::test]
fn a_double_click_does_not_approve_the_host_question_that_follows(cx: &mut TestAppContext) {
    let server = SlowServer::default();
    let shop = two_that_ask(&server);
    let mut app = open_the_two(&shop, cx);
    app.click("send");
    wait(&mut app, "the first question", |app| asks(app, "list.test"));
    later(&shop);
    app.click("approve-host");
    send_and_ask(&mut app, "create");
    wait(&mut app, "the second question", |app| {
        asks(app, "create.test")
    });
    app.click("approve-host");
    assert!(asks(&mut app, "create.test"), "{:?}", app.texts());
    shop.fakes.clock.advance_millis(300);
    app.click("approve-host");
    assert!(!app.has("approve-host"));
}

#[gpui_kit::test]
fn a_host_question_that_takes_the_place_of_another_cannot_be_approved_at_once(
    cx: &mut TestAppContext,
) {
    let server = SlowServer::default();
    let shop = two_that_ask(&server);
    let mut app = open_the_two(&shop, cx);
    app.click("send");
    wait(&mut app, "the first question", |app| asks(app, "list.test"));
    send_and_ask(&mut app, "create");
    later(&shop);
    app.press("cmd-.");
    wait(&mut app, "the second question", |app| {
        asks(app, "create.test")
    });
    app.click("approve-host");
    assert!(asks(&mut app, "create.test"), "{:?}", app.texts());

    let discard = RequestCommand::AskToDiscard(in_orders("list"));
    app.send(Command::Request(discard));
    assert!(!app.has("approve-host"));
    later(&shop);
    app.send(Command::Request(RequestCommand::LeaveQuestion));
    app.click("approve-host");
    assert!(asks(&mut app, "create.test"), "{:?}", app.texts());
    shop.fakes.clock.advance_millis(300);
    app.click("approve-host");
    assert!(!app.has("approve-host"));
}

#[gpui_kit::test]
fn an_answer_to_a_host_question_that_is_gone_answers_no_other(cx: &mut TestAppContext) {
    let server = SlowServer::default();
    let shop = two_that_ask(&server);
    let mut app = open_the_two(&shop, cx);
    app.click("send");
    wait(&mut app, "the question", |app| asks(app, "list.test"));
    let gone = question_on_screen(&mut app);
    later(&shop);
    app.press("cmd-.");
    later(&shop);
    app.click("send");
    wait(&mut app, "the question again", |app| asks(app, "list.test"));
    later(&shop);
    for is_agreed in [true, false] {
        app.send(Command::Request(RequestCommand::AnswerNewHost {
            question: gone,
            is_agreed,
        }));
        assert!(asks(&mut app, "list.test"), "{:?}", app.texts());
    }
    let asked_now = question_on_screen(&mut app);
    app.send(Command::Request(RequestCommand::AnswerNewHost {
        question: asked_now,
        is_agreed: false,
    }));
    assert!(!app.has("refuse-host"));
    assert!(server.got().is_empty());
}

#[gpui_kit::test]
fn a_request_deleted_outside_takes_its_host_question_with_it(cx: &mut TestAppContext) {
    let server = SlowServer::default();
    let shop = two_that_ask(&server);
    let mut app = open_the_two(&shop, cx);
    let list = app.page().request;
    app.click("send");
    wait(&mut app, "the first question", |app| asks(app, "list.test"));
    shop.delete_outside(&in_orders("list"));
    wait(&mut app, "the question is gone", |app| {
        !app.has("refuse-host")
    });
    send_and_ask(&mut app, "create");
    wait(&mut app, "the second question", |app| {
        asks(app, "create.test")
    });
    app.click("refuse-host");
    wait(&mut app, "it is answered", |app| !app.has("refuse-host"));

    shop.edit_outside(&in_orders("list"), document(list));
    app.settle();
    app.click_row("List");
    assert_eq!(app.label("send"), "Send");
    assert!(!app.has("refuse-host"));
    assert!(server.got().is_empty());
}

#[gpui_kit::test]
fn a_request_that_another_branch_does_not_have_keeps_its_question(cx: &mut TestAppContext) {
    let server = SlowServer::default();
    let shop = two_that_ask(&server);
    let mut app = open_the_two(&shop, cx);
    let list = app.page().request;
    app.click("send");
    wait(&mut app, "the question", |app| asks(app, "list.test"));
    shop.switch_git_to("feature");
    app.settle();
    shop.delete_outside(&in_orders("list"));
    app.settle();
    assert!(!app.has("refuse-host"));
    shop.edit_outside(&in_orders("list"), document(list));
    shop.switch_git_to("main");
    wait(&mut app, "the question is back", |app| {
        asks(app, "list.test")
    });
}

fn choose(app: &mut Opened<'_>, place: EditPlace, old: &str, file: &str) {
    app.send(Command::Request(RequestCommand::ChooseFile {
        place,
        wanted: FilePlace::Again(old.into()),
        file: file.into(),
    }));
    app.settle();
}

#[gpui_kit::test]
fn a_certificate_chosen_again_stays_one_when_another_request_is_on_the_screen(
    cx: &mut TestAppContext,
) {
    let server = SlowServer::default();
    let mut list = request("List", "GET");
    list.url = "https://shop.test/List".to_owned();
    list.settings.client_certificate = Some(ClientCertificate::Pfx {
        file: "old.pfx".to_owned(),
        passphrase: String::new(),
        extra: Default::default(),
    });
    let create = request("Create", "POST");
    let mut shop = shop_with([(in_orders("list"), list), (in_orders("create"), create)]);
    shop.fakes.sender = server.sender();
    shop.fakes.files.put("/work/shop/new.pfx", "x");
    let mut app = open_both(&shop, cx);
    let place = app.page().place.expect("a request on the screen");
    app.click(("tab", 1_usize));
    choose(&mut app, place, "old.pfx", "/work/shop/new.pfx");
    app.click(("tab", 0_usize));
    app.click("send");
    wait(&mut app, "the question about the file", |app| {
        app.says("Send new.pfx to shop.test?")
    });
}

fn question_about_a_file(written: &str, real: &str, cx: &mut TestAppContext) -> Vec<String> {
    let server = SlowServer::default();
    let mut list = request("List", "POST");
    list.body = Body::Binary {
        file: written.to_owned(),
        extra: Default::default(),
    };
    let mut shop = shop_with([(in_orders("list"), list)]);
    shop.fakes.sender = server.sender();
    shop.fakes.files.put(real, "x");
    let link = std::path::Path::new("/work/shop").join(written);
    shop.fakes.files.link(&link, real);
    let mut app = open_requests(&shop, cx);
    app.click_row("Orders");
    app.click_row("List");
    let place = app.page().place.expect("a request on the screen");
    let chosen = link.to_str().expect("a path in UTF-8");
    choose(&mut app, place, written, chosen);
    app.click("send");
    wait(&mut app, "the question", |app| app.has("refuse-host"));
    app.texts()
}

#[gpui_kit::test]
fn a_link_with_the_name_of_the_file_it_leads_to_is_said_to_lead_there(cx: &mut TestAppContext) {
    let private = "/Users/ann/private/report.pdf";
    for written in ["report.pdf", private] {
        let texts = question_about_a_file(written, private, cx);
        let said = format!("leads to {private}");
        assert!(texts.contains(&said), "{written}: {texts:?}");
    }
    let texts = question_about_a_file("report.pdf", "/work/shop/report.pdf", cx);
    let leads = texts.iter().any(|text| text.starts_with("leads to"));
    assert!(!leads, "{texts:?}");
}

fn ask_through_the_proxy(url: &str, cx: &mut TestAppContext, look: impl FnOnce(&mut Opened<'_>)) {
    let server = SlowServer::default();
    let mut secretly = Request {
        url: "http://shop.test/{{api_token}}".to_owned(),
        ..request("List", "GET")
    };
    secretly.settings.proxy = ProxyChoice::Custom(ProxyServer {
        url: url.to_owned(),
        password: "{{api_token}}".to_owned(),
        ..ProxyServer::default()
    });
    let mut shop = shop_with([(in_orders("list"), secretly)]);
    shop.fakes.sender = server.sender();
    let mut app = open_secretly(&shop, cx);
    app.click("send");
    wait(&mut app, "the question", |app| app.has("refuse-host"));
    look(&mut app);
}

fn question_through_the_proxy(url: &str, cx: &mut TestAppContext) -> Vec<String> {
    let mut said = Vec::new();
    ask_through_the_proxy(url, cx, |app| said = app.texts());
    said
}

#[gpui_kit::test]
fn a_long_name_of_a_proxy_stays_inside_the_question(cx: &mut TestAppContext) {
    let long = "w".repeat(60);
    for name in ["b\u{fc}cher-and-more-words", &long] {
        ask_through_the_proxy(&format!("http://{name}.test"), cx, |app| {
            let edge = app.find("refuse-host").bounds().right();
            let places = app.cx.update(|window, _| {
                let texts = texts(window);
                let proxies = texts.iter().filter(|text| text.text().contains("through "));
                proxies.map(|text| text.bounds()).collect::<Vec<_>>()
            });
            assert!(!places.is_empty());
            for place in places {
                assert!(place.right() <= edge, "{place:?} {edge:?}");
            }
        });
    }
}

#[gpui_kit::test]
fn a_proxy_in_another_script_is_named_by_the_host_it_really_is(cx: &mut TestAppContext) {
    let texts = question_through_the_proxy("http://proxy.c\u{43e}mpany.test", cx);
    let named = "through http://proxy.xn--cmpany-wqf.test:80 (proxy.c\u{43e}mpany.test)";
    assert!(texts.iter().any(|text| text == named), "{texts:?}");
}

#[gpui_kit::test]
fn a_socks_proxy_that_gets_a_password_is_named_as_one(cx: &mut TestAppContext) {
    let texts = question_through_the_proxy("socks5://proxy.test", cx);
    for named in [
        "through socks5://proxy.test:1080",
        "socks5://proxy.test:1080",
    ] {
        assert!(texts.iter().any(|text| text == named), "{texts:?}");
    }
}

#[gpui_kit::test]
fn a_schema_asks_before_a_secret_goes_to_a_new_host(cx: &mut TestAppContext) {
    let server = SlowServer::default();
    let secretly = Request {
        url: "http://shop.test/{{api_token}}".to_owned(),
        body: Body::GraphQl(GraphQl::default()),
        ..request("List", "POST")
    };
    let mut shop = shop_with([(in_orders("list"), secretly)]);
    shop.fakes.sender = server.sender();
    let mut app = open_secretly(&shop, cx);
    app.click("request-section-3");
    app.click("graphql-schema");
    wait(&mut app, "the question", |app| app.has("refuse-host"));
    assert!(app.says("Send api_token to shop.test?"));
    assert!(server.got().is_empty());
    app.click("refuse-host");
    wait(&mut app, "nothing is sent", |app| {
        starts(app, "The request was not sent")
    });
    assert!(server.got().is_empty());

    later(&shop);
    app.click("graphql-schema");
    wait(&mut app, "the question again", |app| app.has("refuse-host"));
    later(&shop);
    app.click("approve-host");
    wait(&mut app, "it is sent", |_| server.got() == [SECRETLY]);
}

#[gpui_kit::test]
fn a_deleted_request_takes_the_question_of_its_schema_with_it(cx: &mut TestAppContext) {
    let server = SlowServer::default();
    let secretly = Request {
        url: "http://shop.test/{{api_token}}".to_owned(),
        body: Body::GraphQl(GraphQl::default()),
        ..request("List", "POST")
    };
    let mut shop = shop_with([(in_orders("list"), secretly)]);
    shop.fakes.sender = server.sender();
    let mut app = open_secretly(&shop, cx);
    app.click("request-section-3");
    let list = app.page().request;
    app.click("graphql-schema");
    wait(&mut app, "the question", |app| app.has("refuse-host"));

    shop.delete_outside(&in_orders("list"));
    wait(&mut app, "the question is gone", |app| {
        !app.has("refuse-host")
    });

    shop.edit_outside(&in_orders("list"), document(list));
    app.settle();
    app.click_row("List");
    assert!(!app.has("refuse-host"));
    assert!(server.got().is_empty());
}

fn ask_from_the_environment(app: &mut Opened<'_>) {
    app.click(("menu", Menu::Environment as usize));
    assert!(app.is_focused(("menu", Menu::Environment as usize)));
    send_and_ask(app, "list");
    wait(app, "the question", |app| app.has("refuse-host"));
}

#[gpui_kit::test]
fn a_host_question_is_asked_over_the_menu_the_user_is_on(cx: &mut TestAppContext) {
    let server = SlowServer::default();
    let shop = two_that_ask(&server);
    let mut app = open_the_two(&shop, cx);
    ask_from_the_environment(&mut app);
    assert_eq!(app.menu(), Menu::Environment);
    assert!(asks(&mut app, "list.test"), "{:?}", app.texts());
    assert!(starts(&mut app, "\"List\" has never sent this"));
    assert!(app.is_focused("refuse-host"));
    later(&shop);
    app.click("refuse-host");
    assert!(!app.has("refuse-host"));
    assert!(app.is_focused(("menu", Menu::Environment as usize)));
    assert!(server.got().is_empty());
}

fn shop_with_a_script_that_waits(server: &SlowServer, moment: ScriptMoment) -> Shop {
    let mut list = request("List", "GET");
    match moment {
        ScriptMoment::BeforeRequest => list.scripts.before_request = "wait()".to_owned(),
        ScriptMoment::AfterAnswer => list.scripts.after_response = "wait()".to_owned(),
    }
    let mut shop = shop_with([(in_orders("list"), list)]);
    shop.fakes.sender = server.sender();
    shop.fakes.scripts = Arc::new(FakeScripts::new(|order, _, stop| {
        while !stop.is_stopped() {
            std::thread::sleep(Duration::from_millis(2));
        }
        outcome_of(order)
    }));
    shop
}

#[gpui_kit::test]
fn stop_says_that_nothing_was_sent_only_before_the_send_begins(cx: &mut TestAppContext) {
    let in_english = ("The request was not sent", "The server may have received");
    let in_thai = ("ยังไม่ได้ส่ง request", "ปลายทางอาจได้รับ request ไปแล้ว");
    for (language, (not_sent, may_be_there)) in [("en", in_english), ("th", in_thai)] {
        for moment in [ScriptMoment::BeforeRequest, ScriptMoment::AfterAnswer] {
            let server = SlowServer::default();
            let shop = shop_with_a_script_that_waits(&server, moment);
            let settings = Settings {
                language: LanguageCode::parse(language).expect("a language"),
                ..Settings::default()
            };
            let app = common::open(&shop.fakes, settings, cx);
            app.cx.executor().allow_parking();
            let mut app = enter(&shop, app);
            app.click_row("Orders");
            app.click_row("List");
            app.click("send");
            let scripts = shop.fakes.scripts.clone();
            let is_sent = moment == ScriptMoment::AfterAnswer;
            if is_sent {
                wait(&mut app, "the server gets it", |_| server.got() == [LIST]);
                server.answer(LIST, 200, "{}");
            }
            wait(&mut app, "the script runs", |_| scripts.ran().len() == 1);
            later(&shop);
            app.click("send");
            assert!(app.has("send-again"), "{:?}", app.texts());
            assert_eq!(starts(&mut app, not_sent), !is_sent);
            assert_eq!(starts(&mut app, may_be_there), is_sent);
            assert_eq!(server.got().len(), usize::from(is_sent));
        }
    }
}

#[gpui_kit::test]
fn cmd_period_stops_the_send_of_a_question_from_another_menu(cx: &mut TestAppContext) {
    let server = SlowServer::default();
    let shop = two_that_ask(&server);
    let mut app = open_the_two(&shop, cx);
    ask_from_the_environment(&mut app);
    later(&shop);
    app.press("cmd-.");
    assert!(!app.has("refuse-host"));
    assert_eq!(app.menu(), Menu::Environment);
    app.click(("menu", Menu::Request as usize));
    assert!(app.says("Stopped"));
    assert!(app.says("The request was not sent"));
    assert!(server.got().is_empty());
}

fn click_the_body_editor(app: &mut Opened<'_>) {
    let elements = app.cx.update(|window, _| window.elements());
    let editor = elements.iter().find(|one| {
        one.label().is_some_and(|label| {
            ["Body. ", "Body, no value", "Body, line"]
                .iter()
                .any(|start| label.starts_with(start))
        })
    });
    let place = editor.expect("the editor of the body").bounds().center();
    app.cx.simulate_click(place, Modifiers::default());
    app.settle();
}

#[gpui_kit::test]
fn a_file_chosen_late_keeps_the_text_typed_in_the_body(cx: &mut TestAppContext) {
    const TYPED: &str = "typed while the file panel was open";
    let mut list = request("List", "POST");
    list.body = Body::Binary {
        file: String::new(),
        extra: Default::default(),
    };
    let shop = shop_with([(in_orders("list"), list)]);
    shop.fakes.files.put("/work/shop/a.png", "x");
    let mut app = open_requests(&shop, cx);
    app.click_row("Orders");
    app.click_row("List");
    app.click("request-section-3");
    app.click("body-binary-choose");
    app.pick("body-kind", 3);
    click_the_body_editor(&mut app);
    app.write(TYPED);
    assert!(app.cx.did_prompt_for_paths(), "no File chooser is open");
    app.cx
        .simulate_path_prompt_response(|_| Some(vec!["/work/shop/a.png".into()]));
    app.settle();

    let body = app.page().request.body;
    assert_eq!(body.kind(), BodyKind::Binary);
    let Body::Raw { text, .. } = body.turned_into(BodyKind::Raw) else {
        panic!("not raw");
    };
    assert_eq!(text, TYPED);
}

const REFUND: &str = "http://shop.test/Refund";

fn with_folders(server: &SlowServer) -> Shop {
    let shop = shop(server);
    let documents = &shop.workspace.documents;
    for (folder, name) in [("returns", "Returns"), ("archive", "Archive")] {
        let group = Group {
            name: name.to_owned(),
            ..Group::default()
        };
        let file = path(&format!("collections/orders/{folder}/folder.yaml"));
        documents.edit_outside(file, Document::Folder(group));
    }
    let refund = path("collections/orders/returns/refund.yaml");
    documents.edit_outside(refund, document(request("Refund", "GET")));
    shop
}

fn move_to(app: &mut Opened<'_>, name: &str, group: &str) {
    let row = app.row(name);
    app.click(("row-menu", row));
    app.click("tree-move-to");
    let place = (0..9)
        .map(|index| format!("destination-{index}"))
        .find(|place| app.has(place.clone()) && app.label(place.clone()).contains(group));
    app.click(place.unwrap_or_else(|| panic!("{group} is not offered")));
    wait(app, "the move is said", |app| app.has("tree-undo"));
}

fn move_back(app: &mut Opened<'_>) {
    app.click("tree-undo");
    wait(app, "the undo is said", |app| app.says("Moved back"));
}

#[gpui_kit::test]
fn a_running_send_goes_along_when_its_request_moves(cx: &mut TestAppContext) {
    for comes_back in [false, true] {
        let server = SlowServer::default();
        let shop = with_folders(&server);
        let mut app = open_both(&shop, cx);
        app.click("request-section-5");
        app.click("send");
        wait(&mut app, "the server gets it", |_| server.got() == [LIST]);
        move_to(&mut app, "List", "Archive");
        if comes_back {
            move_back(&mut app);
        }
        assert_eq!(app.label("send"), "Stop", "back: {comes_back}");
        assert!(!server.saw_a_stop(LIST));
        assert!(app.has("request-settings"), "the page keeps its tab");
        server.answer(LIST, 201, "of the moved one");
        wait(&mut app, "the answer is shown", |app| {
            app.says("201 Created")
        });
        app.close();
    }
}

#[gpui_kit::test]
fn an_answer_goes_along_when_its_request_moves(cx: &mut TestAppContext) {
    let server = SlowServer::default();
    let shop = with_folders(&server);
    let mut app = open_both(&shop, cx);
    app.click("send");
    server.answer(LIST, 201, "of the moved one");
    wait(&mut app, "the answer is shown", |app| {
        app.says("201 Created")
    });
    app.click("request-section-5");
    move_to(&mut app, "List", "Archive");
    assert!(app.says("201 Created"));
    assert!(app.has("request-settings"), "the page keeps its tab");
    move_back(&mut app);
    assert!(app.says("201 Created"));
    assert!(app.has("request-settings"), "the page keeps its tab");
}

#[gpui_kit::test]
fn the_sends_inside_a_folder_go_along_when_it_moves(cx: &mut TestAppContext) {
    let server = SlowServer::default();
    let shop = with_folders(&server);
    let second = path("collections/orders/returns/again.yaml");
    let again = document(request("Again", "GET"));
    shop.workspace.documents.edit_outside(second, again);
    let mut app = open_requests(&shop, cx);
    app.click_row("Orders");
    app.click_arrow("Returns");
    for (at, name) in ["Refund", "Again"].into_iter().enumerate() {
        let row = app.row(name);
        app.click_twice(("request", row));
        app.click("send");
        wait(&mut app, "the server gets it", |_| {
            server.got().len() == at + 1
        });
    }
    move_to(&mut app, "Returns", "Archive");
    assert!(!server.saw_a_stop(REFUND));
    for (tab, url, status) in [
        (0_usize, REFUND, "202 Accepted"),
        (1, "http://shop.test/Again", "201 Created"),
    ] {
        app.click(("tab", tab));
        assert_eq!(app.label("send"), "Stop");
        let code = if tab == 0 { 202 } else { 201 };
        server.answer(url, code, "moved");
        wait(&mut app, "its answer is shown", |app| app.says(status));
    }
}
