mod common;

use std::sync::Arc;

use gpui_kit::test::TestQueryExt as _;
use gpui_kit::{ElementId, Modifiers, TestAppContext};
use pirap_application::ports::{Credentials, ScriptMoment};
use pirap_application::testing::{FakeScripts, FakeSender, answer_to, outcome_of};
use pirap_domain::request::Request;
use pirap_domain::{AuthData, Document, Group, Variable};
use pirap_ui::dev::states::variable;

use common::Opened;
use common::requests::{document, in_orders, open_requests, path, request};
use common::shop::Shop;

const ORDERS: &str = "collections/orders/collection.yaml";
const REFUNDS: &str = "collections/orders/refunds/folder.yaml";
const IN_REFUNDS: &str = "collections/orders/refunds/refund.yaml";
const USERS: &str = "collections/users/collection.yaml";
const AUTH: &str = "request-section-1";
const INHERIT: usize = 0;
const NO_AUTH: usize = 1;
const OF_THE_COLLECTION: &str = "Bearer made-up-of-orders";
const OF_THE_FOLDER: &str = "Bearer made-up-of-refunds";
const NOTHING: &str = "nothing";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum By {
    Mouse,
    Keyboard,
}

fn bearer(token: &str) -> Option<AuthData> {
    let fields = [("type", "bearer"), ("token", token)];
    let fields = fields.map(|(key, value)| (key.to_owned(), value.into()));
    Some(AuthData(fields.into_iter().collect()))
}

fn group(name: &str, token: &str) -> Group {
    let mut group = Group {
        name: name.to_owned(),
        auth: bearer("{{token}}"),
        variables: vec![Variable::plain(variable("token"), token)],
        ..Group::default()
    };
    group.scripts.before_request = format!("before {name}");
    group.scripts.after_response = format!("after {name}");
    group
}

fn scripted(name: &str) -> Request {
    let mut request = request(name, "GET");
    request.scripts.before_request = format!("before {name}");
    request.scripts.after_response = format!("after {name}");
    request
}

fn shop_of(orders: Group, refunds: Group) -> Shop {
    let mut shop = Shop::with([
        (path(ORDERS), Document::Collection(orders)),
        (in_orders("list"), document(scripted("List"))),
        (path(REFUNDS), Document::Folder(refunds)),
        (path(IN_REFUNDS), document(scripted("Refund"))),
    ]);
    shop.fakes.scripts = Arc::new(FakeScripts::new(|order, _, _| outcome_of(order)));
    shop.fakes.sender = Arc::new(FakeSender::new(|order, _| {
        Ok(answer_to(order, 200, &[], b"{}".to_vec()))
    }));
    shop
}

fn shop() -> Shop {
    shop_of(
        group("Orders", "made-up-of-orders"),
        group("Refunds", "made-up-of-refunds"),
    )
}

fn open_tree<'a>(shop: &Shop, cx: &'a mut TestAppContext) -> Opened<'a> {
    let mut app = open_requests(shop, cx);
    app.click_arrow("Orders");
    app.click_arrow("Refunds");
    app
}

impl Opened<'_> {
    fn tab_to(&mut self, id: impl Into<ElementId>) {
        let id = id.into();
        for _ in 0..120 {
            if self.has(id.clone()) && self.is_focused(id.clone()) {
                return;
            }
            self.press("tab");
        }
        panic!("the keyboard does not reach {id:?}: {:?}", self.labels());
    }

    fn turn(&mut self, dropdown: &'static str, choice: usize, by: By) {
        if by == By::Mouse {
            return self.pick(dropdown, choice);
        }
        self.tab_to(dropdown);
        self.press("down");
        self.press("home");
        for _ in 0..choice {
            self.press("down");
        }
        self.press("enter");
    }

    fn turn_to(&mut self, dropdown: &'static str, title: &str, by: By) {
        self.click(dropdown);
        let places = (0..30_usize).take_while(|&place| self.has(("choice", place)));
        let places = places.count();
        let place = (0..places).find(|&place| self.label(("choice", place)).starts_with(title));
        let place = place.unwrap_or_else(|| panic!("no {title} in {:?}", self.labels()));
        self.press("escape");
        self.turn(dropdown, place, by);
    }

    fn send_it(&mut self, shop: &Shop, by: By) {
        shop.fakes.clock.advance_millis(1000);
        let before = shop.fakes.sender.orders().len();
        match by {
            By::Mouse => self.click("send"),
            By::Keyboard => self.press("cmd-enter"),
        }
        self.wait_until("the answer", |app| {
            app.settle();
            if app.has("approve-host") {
                shop.fakes.clock.advance_millis(1000);
                app.click("approve-host");
            }
            shop.fakes.sender.orders().len() > before && app.says("200 OK")
        });
    }

    fn login_it_sends(&mut self, shop: &Shop, by: By) -> String {
        self.send_it(shop, by);
        let orders = shop.fakes.sender.orders();
        match &orders.last().expect("it was sent").credentials {
            Credentials::Text { value, .. } => value.expose().to_owned(),
            Credentials::None => NOTHING.to_owned(),
            other => panic!("another kind of login: {other:?}"),
        }
    }

    fn write_in(&mut self, label: &str, text: &str) {
        let place = self.cx.update(|window, _| {
            let elements = window.elements();
            let named = elements.iter().rfind(|one| one.label() == Some(label));
            named.map(|one| one.bounds().center())
        });
        let place = place.unwrap_or_else(|| panic!("no {label} in {:?}", self.labels()));
        self.cx.simulate_click(place, Modifiers::default());
        self.settle();
        self.replace(text);
    }

    fn show_tab_of_the_group(&mut self, name: &str) {
        let tab = (0..9_usize).find(|tab| {
            let id = format!("group-section-{tab}");
            self.has(id.clone()) && self.label(id).starts_with(name)
        });
        let tab = tab.unwrap_or_else(|| panic!("no tab {name} in {:?}", self.labels()));
        self.click(format!("group-section-{tab}"));
    }
}

#[gpui_kit::test]
fn a_request_sends_the_login_of_the_nearest_group(cx: &mut TestAppContext) {
    let mut refunds = group("Refunds", "made-up-of-refunds");
    refunds.auth = bearer("{{token}}-nearest");
    let shop = shop_of(group("Orders", "made-up-of-orders"), refunds);
    let mut app = open_tree(&shop, cx);
    for by in [By::Mouse, By::Keyboard] {
        app.click_row("List");
        assert_eq!(app.login_it_sends(&shop, by), OF_THE_COLLECTION, "{by:?}");
        app.click_row("Refund");
        let sent = app.login_it_sends(&shop, by);
        assert_eq!(sent, format!("{OF_THE_FOLDER}-nearest"), "{by:?}");
    }
}

#[gpui_kit::test]
fn a_folder_without_a_login_lets_the_one_of_the_collection_through(cx: &mut TestAppContext) {
    let mut refunds = group("Refunds", "made-up-of-orders");
    refunds.auth = None;
    let shop = shop_of(group("Orders", "made-up-of-orders"), refunds);
    let mut app = open_tree(&shop, cx);
    app.click_row("Refund");
    app.click(AUTH);
    assert_eq!(app.label("auth-kind"), "Auth type: Inherit from Orders");
    assert_eq!(app.login_it_sends(&shop, By::Mouse), OF_THE_COLLECTION);
}

fn no_auth_stops_the_inherited_login(by: By, cx: &mut TestAppContext) {
    let shop = shop();
    let mut app = open_tree(&shop, cx);
    for (name, inherited) in [("List", OF_THE_COLLECTION), ("Refund", OF_THE_FOLDER)] {
        app.click_row(name);
        app.click(AUTH);
        app.turn("auth-kind", NO_AUTH, by);
        assert_eq!(app.login_it_sends(&shop, by), NOTHING, "{name} {by:?}");
        app.turn("auth-kind", INHERIT, by);
        assert_eq!(app.login_it_sends(&shop, by), inherited, "{name} {by:?}");
    }
}

#[gpui_kit::test]
fn no_auth_chosen_by_mouse_sends_no_login_and_inherit_brings_it_back(cx: &mut TestAppContext) {
    no_auth_stops_the_inherited_login(By::Mouse, cx);
}

#[gpui_kit::test]
fn no_auth_chosen_by_keyboard_sends_no_login_and_inherit_brings_it_back(cx: &mut TestAppContext) {
    no_auth_stops_the_inherited_login(By::Keyboard, cx);
}

fn a_login_saved_on_a_group_reaches_its_requests(by: By, cx: &mut TestAppContext) {
    let plain = |name: &str| Group {
        name: name.to_owned(),
        ..Group::default()
    };
    for (on, asks, others) in [("Orders", "List", "Refund"), ("Refunds", "Refund", "List")] {
        let shop = shop_of(plain("Orders"), plain("Refunds"));
        let mut app = open_tree(&shop, cx);
        app.click_row(asks);
        assert_eq!(app.login_it_sends(&shop, by), NOTHING, "{on} {by:?}");

        app.click_row(on);
        app.show_tab_of_the_group("Auth");
        app.turn_to("auth-kind", "Bearer", by);
        app.write_in("Token", "made-up-typed");
        match by {
            By::Mouse => app.click("save-request"),
            By::Keyboard => app.press("cmd-s"),
        }
        app.wait_until("the group is saved", |app| {
            app.settle();
            app.page().item.draft.is_none()
        });

        open_the_row(&mut app, asks);
        let sent = app.login_it_sends(&shop, by);
        assert_eq!(sent, "Bearer made-up-typed", "{on} {by:?}");
        open_the_row(&mut app, others);
        let expected = if on == "Orders" {
            "Bearer made-up-typed"
        } else {
            NOTHING
        };
        assert_eq!(app.login_it_sends(&shop, by), expected, "{on} {by:?}");
        app.close();
    }
}

fn open_the_row(app: &mut Opened<'_>, name: &str) {
    if !app.labels().iter().any(|label| label.contains(name)) {
        app.click_arrow("Refunds");
    }
    app.click_row(name);
}

#[gpui_kit::test]
fn a_login_saved_on_a_group_by_mouse_reaches_its_requests(cx: &mut TestAppContext) {
    a_login_saved_on_a_group_reaches_its_requests(By::Mouse, cx);
}

#[gpui_kit::test]
fn a_login_saved_on_a_group_by_keyboard_reaches_its_requests(cx: &mut TestAppContext) {
    a_login_saved_on_a_group_reaches_its_requests(By::Keyboard, cx);
}

#[gpui_kit::test]
fn the_scripts_run_from_the_collection_through_the_folder_to_the_request(cx: &mut TestAppContext) {
    let shop = shop();
    let mut app = open_tree(&shop, cx);
    for by in [By::Mouse, By::Keyboard] {
        app.click_row("Refund");
        let before = shop.fakes.scripts.ran().len();
        app.send_it(&shop, by);
        let ran = shop.fakes.scripts.ran();
        let ran: Vec<_> = ran[before..]
            .iter()
            .map(|order| (order.moment, order.source.as_str()))
            .collect();
        let expected = [
            (ScriptMoment::BeforeRequest, "before Orders"),
            (ScriptMoment::BeforeRequest, "before Refunds"),
            (ScriptMoment::BeforeRequest, "before Refund"),
            (ScriptMoment::AfterAnswer, "after Orders"),
            (ScriptMoment::AfterAnswer, "after Refunds"),
            (ScriptMoment::AfterAnswer, "after Refund"),
        ];
        assert_eq!(ran, expected, "{by:?}");
    }
}

fn two_collections_with_a_key() -> Shop {
    let keyed = |name: &str, key: &str| Group {
        name: name.to_owned(),
        variables: vec![Variable::plain(variable("x_api_key"), key)],
        ..Group::default()
    };
    let list = Request {
        url: "http://shop.test/{{x_api_key}}".to_owned(),
        ..request("List", "GET")
    };
    let mut shop = Shop::with([
        (
            path(ORDERS),
            Document::Collection(keyed("Orders", "made-up-of-orders")),
        ),
        (in_orders("list"), document(list)),
        (
            path(USERS),
            Document::Collection(keyed("Users", "made-up-of-users")),
        ),
    ]);
    shop.fakes.sender = Arc::new(FakeSender::new(|order, _| {
        Ok(answer_to(order, 200, &[], b"{}".to_vec()))
    }));
    shop
}

fn a_moved_request_keeps_its_key(by: By, cx: &mut TestAppContext) {
    let shop = two_collections_with_a_key();
    let mut app = open_requests(&shop, cx);
    app.click_row("Orders");
    app.click_row("List");
    app.send_it(&shop, by);

    let row = app.row("List");
    match by {
        By::Mouse => {
            app.click(("row-menu", row));
            app.click("tree-move-to");
            app.click("destination-1");
        }
        By::Keyboard => {
            app.tab_to(("request", row));
            app.press("shift-f10");
            for _ in 0..3 {
                app.press("down");
            }
            app.press("enter");
            app.press("enter");
        }
    }
    app.wait_until("the question is asked", |app| {
        app.settle();
        app.has("confirm-across")
    });
    match by {
        By::Mouse => app.click("confirm-across"),
        By::Keyboard => {
            app.tab_to("confirm-across");
            app.press("enter");
        }
    }
    app.wait_until("the move is said", |app| {
        app.settle();
        app.says("Moved \"List\" to \"Users\" with the variables it uses")
    });
    app.click_row("Users");
    app.click_row("List");
    assert!(app.page().item.path.as_str().contains("/users/"));
    app.send_it(&shop, by);

    let orders = shop.fakes.sender.orders();
    let urls: Vec<&str> = orders.iter().map(|order| order.url.as_str()).collect();
    let as_before = "http://shop.test/made-up-of-orders";
    assert_eq!(urls, [as_before, as_before], "{by:?}");
}

#[gpui_kit::test]
fn a_request_moved_by_mouse_still_sends_its_old_key(cx: &mut TestAppContext) {
    a_moved_request_keeps_its_key(By::Mouse, cx);
}

#[gpui_kit::test]
fn a_request_moved_by_keyboard_still_sends_its_old_key(cx: &mut TestAppContext) {
    a_moved_request_keeps_its_key(By::Keyboard, cx);
}
