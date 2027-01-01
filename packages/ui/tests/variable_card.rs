mod common;

use std::sync::Arc;
use std::time::Duration;

use gpui_kit::test::{TestEventExt as _, TestQueryExt as _};
use gpui_kit::{ElementId, MouseButton, TestAppContext, point, px};
use pirap_application::testing::{FakeSender, answer_to};
use pirap_domain::request::Request;
use pirap_ui::shared::{Command, Menu};

use common::Opened;
use common::requests::{in_orders, open_requests, request, shop_with};
use common::shop::{Shop, dev, staging, values};

const CARD: &str = "variable-card";
const IN_THE_ENVIRONMENT: &str = "variable-card-environment";
const EYE: (&str, usize) = ("variable-card-eye", 1);
const COPY: (&str, usize) = ("variable-card-copy", 1);
const OPENS: Duration = Duration::from_millis(260);
const STORED: &str = "demo-token-not-real";
const IN_DEV: &str = "http://localhost:3000";
const IN_STAGING: &str = "https://staging.test";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum By {
    Mouse,
    Keyboard,
}

fn shop_that_asks(url: &str) -> Shop {
    let list = Request {
        url: url.to_owned(),
        ..request("List", "GET")
    };
    let mut shop = shop_with([(in_orders("list"), list)]);
    let documents = &shop.workspace.documents;
    documents.edit_outside(staging(), values(&[("base_url", IN_STAGING)]));
    shop.fakes.sender = Arc::new(FakeSender::new(|order, _| {
        Ok(answer_to(order, 200, &[], b"{}".to_vec()))
    }));
    shop
}

fn open_list<'a>(shop: &Shop, cx: &'a mut TestAppContext) -> Opened<'a> {
    let mut app = open_requests(shop, cx);
    app.send(Command::UseEnvironment(Some(dev())));
    app.click_row("Orders");
    app.click_row("List");
    app
}

impl Opened<'_> {
    fn open_the_card(&mut self, by: By) {
        match by {
            By::Mouse => self.point_at_the_url(),
            By::Keyboard => {
                self.click("url");
                self.press("cmd-left");
                self.press("alt-enter");
            }
        }
        assert!(self.has(CARD), "{by:?}");
    }

    fn point_at_the_url(&mut self) {
        let bounds = self.find("url").bounds();
        let over = point(bounds.left() + px(30.), bounds.center().y);
        self.cx
            .update(|window, cx| window.pointer_move(over, None::<MouseButton>, cx));
        self.settle();
        self.cx.executor().advance_clock(OPENS);
        self.settle();
    }

    fn close_the_card(&mut self) {
        self.press("escape");
        assert!(!self.has(CARD));
    }

    fn tab_to(&mut self, id: impl Into<ElementId>) {
        let id = id.into();
        for _ in 0..80 {
            if self.has(id.clone()) && self.is_focused(id.clone()) {
                return;
            }
            self.press("tab");
        }
        panic!("the keyboard does not reach {id:?}: {:?}", self.labels());
    }

    fn use_it(&mut self, id: (&'static str, usize), by: By) {
        match by {
            By::Mouse => self.click(id),
            By::Keyboard => {
                self.tab_to(id);
                self.press("enter");
            }
        }
    }

    fn switch_environment(&mut self, title: &str, by: By) {
        match by {
            By::Mouse => self.click("environment"),
            By::Keyboard => {
                self.tab_to("environment");
                self.press("down");
                self.press("home");
            }
        }
        let place = (0..3_usize).find(|&place| self.label(("choice", place)).starts_with(title));
        let place = place.unwrap_or_else(|| panic!("no {title} in {:?}", self.labels()));
        match by {
            By::Mouse => self.click(("choice", place)),
            By::Keyboard => {
                for _ in 0..place {
                    self.press("down");
                }
                self.press("enter");
            }
        }
        assert!(self.label("environment").contains(title), "{by:?}");
    }

    fn value_in_the_environment(&mut self) -> String {
        let field = self.find(IN_THE_ENVIRONMENT);
        field.value().unwrap_or_default().to_owned()
    }

    fn shows_anywhere(&mut self, words: &str) -> bool {
        let is_said = self.texts().iter().any(|text| text.contains(words));
        self.cx.update(|window, _| {
            let has = |text: Option<&str>| text.is_some_and(|text| text.contains(words));
            let elements = window.elements();
            is_said || (elements.iter()).any(|one| has(one.label()) || has(one.value()))
        })
    }

    fn hints_in_the_environment(&mut self, words: &str) -> bool {
        let field = self.find(IN_THE_ENVIRONMENT);
        field.placeholder().is_some_and(|hint| hint.contains(words))
    }
}

fn the_card_follows_the_environment(by: By, cx: &mut TestAppContext) {
    let shop = shop_that_asks("{{base_url}}");
    let mut app = open_list(&shop, cx);
    for (title, value) in [("staging", IN_STAGING), ("dev", IN_DEV)] {
        app.switch_environment(title, by);
        app.open_the_card(by);
        assert_eq!(app.value_in_the_environment(), value, "{by:?}");
        app.close_the_card();
    }
}

#[gpui_kit::test]
fn the_card_shows_the_value_of_the_environment_switched_to_by_mouse(cx: &mut TestAppContext) {
    the_card_follows_the_environment(By::Mouse, cx);
}

#[gpui_kit::test]
fn the_card_shows_the_value_of_the_environment_switched_to_by_keyboard(cx: &mut TestAppContext) {
    the_card_follows_the_environment(By::Keyboard, cx);
}

#[gpui_kit::test]
fn a_card_that_is_open_shows_the_value_of_the_next_environment(cx: &mut TestAppContext) {
    let shop = shop_that_asks("{{base_url}}");
    let mut app = open_list(&shop, cx);
    app.open_the_card(By::Keyboard);
    assert_eq!(app.value_in_the_environment(), IN_DEV);
    app.send(Command::UseEnvironment(Some(staging())));
    assert!(app.has(CARD));
    assert_eq!(app.value_in_the_environment(), IN_STAGING);
}

fn a_local_value_wins(by: By, cx: &mut TestAppContext) {
    let shop = shop_that_asks("{{base_url}}");
    shop.put_local(&dev(), "base_url", "http://from-script.test");
    let mut app = open_list(&shop, cx);
    app.open_the_card(by);
    assert!(
        app.says("The value in use is http://from-script.test"),
        "{:?}",
        app.texts()
    );
    assert_eq!(app.value_in_the_environment(), IN_DEV, "the file keeps its");
    app.close_the_card();

    app.click("send");
    app.wait_until("the question about the host", |app| {
        app.settle();
        app.has("approve-host")
    });
    shop.fakes.clock.advance_millis(1000);
    app.click("approve-host");
    app.wait_until("the answer", |app| {
        app.settle();
        app.says("200 OK")
    });
    let orders = shop.fakes.sender.orders();
    assert!(
        orders[0].url.starts_with("http://from-script.test"),
        "{}",
        orders[0].url
    );
}

#[gpui_kit::test]
fn a_value_of_a_script_on_this_mac_wins_over_the_file_by_mouse(cx: &mut TestAppContext) {
    a_local_value_wins(By::Mouse, cx);
}

#[gpui_kit::test]
fn a_value_of_a_script_on_this_mac_wins_over_the_file_by_keyboard(cx: &mut TestAppContext) {
    a_local_value_wins(By::Keyboard, cx);
}

fn recorded(shop: &Shop) -> String {
    format!("{:?}", shop.workspace.history.written())
}

fn a_secret_waits_for_the_eye(by: By, cx: &mut TestAppContext) {
    let shop = shop_that_asks("{{api_token}}");
    let mut app = open_list(&shop, cx);
    app.open_the_card(by);
    assert!(!app.shows_anywhere(STORED), "{by:?}");
    assert!(!recorded(&shop).contains("SecretViewed"));

    app.use_it(EYE, by);
    assert_eq!(app.value_in_the_environment(), STORED, "{by:?}");
    assert!(recorded(&shop).contains("SecretViewed"));

    app.use_it(EYE, by);
    assert!(!app.shows_anywhere(STORED), "{by:?}");
    assert!(!recorded(&shop).contains(STORED));
}

#[gpui_kit::test]
fn a_secret_is_shown_by_the_eye_and_recorded_without_its_value_by_mouse(cx: &mut TestAppContext) {
    a_secret_waits_for_the_eye(By::Mouse, cx);
}

#[gpui_kit::test]
fn a_secret_is_shown_by_the_eye_and_recorded_without_its_value_by_keyboard(
    cx: &mut TestAppContext,
) {
    a_secret_waits_for_the_eye(By::Keyboard, cx);
}

fn a_copy_is_recorded(by: By, cx: &mut TestAppContext) {
    let shop = shop_that_asks("{{api_token}}");
    let mut app = open_list(&shop, cx);
    app.open_the_card(by);
    app.use_it(COPY, by);
    let copied = shop.fakes.clipboard.copied();
    assert_eq!(copied.len(), 1, "{by:?}");
    assert_eq!(copied[0].expose(), STORED);
    let recorded = recorded(&shop);
    assert!(recorded.contains("SecretCopied"), "{recorded}");
    assert!(!recorded.contains("SecretViewed"), "{recorded}");
    assert!(!recorded.contains(STORED), "{by:?}");
}

#[gpui_kit::test]
fn a_copied_secret_is_recorded_without_its_value_by_mouse(cx: &mut TestAppContext) {
    a_copy_is_recorded(By::Mouse, cx);
}

#[gpui_kit::test]
fn a_copied_secret_is_recorded_without_its_value_by_keyboard(cx: &mut TestAppContext) {
    a_copy_is_recorded(By::Keyboard, cx);
}

#[gpui_kit::test]
fn a_variable_that_has_no_value_says_so(cx: &mut TestAppContext) {
    let shop = shop_that_asks("{{nowhere}}");
    let mut app = open_list(&shop, cx);
    for by in [By::Mouse, By::Keyboard] {
        app.open_the_card(by);
        assert_eq!(app.value_in_the_environment(), "", "{by:?}");
        assert!(
            app.hints_in_the_environment("No value. Type to add one"),
            "{by:?}"
        );
        assert!(!app.shows_anywhere("The value in use"), "{by:?}");
        app.close_the_card();
    }
}

#[gpui_kit::test]
fn a_secret_that_was_never_typed_on_this_mac_says_so(cx: &mut TestAppContext) {
    let list = Request {
        url: "{{api_token}}".to_owned(),
        ..request("List", "GET")
    };
    let shop = Shop::with([
        (dev(), common::shop::dev_document()),
        (in_orders("list"), common::requests::document(list)),
        (
            common::requests::path("collections/orders/collection.yaml"),
            pirap_domain::Document::Collection(pirap_domain::Group {
                name: "Orders".to_owned(),
                ..pirap_domain::Group::default()
            }),
        ),
    ]);
    let mut app = open_list(&shop, cx);
    for by in [By::Mouse, By::Keyboard] {
        app.open_the_card(by);
        assert!(
            app.hints_in_the_environment("No value on this Mac"),
            "{:?}",
            app.placeholders()
        );
        app.close_the_card();
    }
}

fn open_restored<'a>(shop: &Shop, cx: &'a mut TestAppContext) -> Opened<'a> {
    open_list(shop, cx).close();
    let mut app = shop.open_as_saved(Menu::Request, cx);
    app.open_the_card(By::Keyboard);
    app
}

fn go_to_another_menu_and_back(app: &mut Opened<'_>) {
    app.press("cmd-5");
    assert_eq!(app.menu(), Menu::History);
    app.press("cmd-1");
    assert_eq!(app.menu(), Menu::Request);
}

#[gpui_kit::test]
fn a_secret_revealed_on_a_restored_tab_is_hidden_by_another_menu(cx: &mut TestAppContext) {
    let shop = shop_that_asks("{{api_token}}");
    let mut app = open_restored(&shop, cx);
    app.click(EYE);
    assert!(app.shows_anywhere(STORED));
    go_to_another_menu_and_back(&mut app);
    assert!(!app.shows_anywhere(STORED));
    assert!(!app.has(CARD));
}

#[gpui_kit::test]
fn a_value_typed_on_a_restored_tab_is_saved_by_another_menu(cx: &mut TestAppContext) {
    let shop = shop_that_asks("{{api_token}}");
    let mut app = open_restored(&shop, cx);
    app.write("made-up-typed");
    go_to_another_menu_and_back(&mut app);
    let kept = shop.secret_on_disk(&dev(), "api_token");
    let kept = kept.expect("the secret is there");
    assert_eq!(kept.expose(), "made-up-typed");
}
