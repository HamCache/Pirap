mod common;

use std::time::Duration;

use gpui_kit::test::{TestEventExt as _, TestWindowExt as _};
use gpui_kit::{MouseButton, TestAppContext, point, px};
use pirap_domain::request::{ProxyChoice, ProxyServer, Request};
use pirap_domain::{AuthData, HeaderEntry};

use common::Opened;
use common::requests::{in_orders, open_requests, request, shop_with};
use common::shop::{Shop, dev};
use pirap_ui::shared::Command;

const VARIABLE: &str = "{{base_url}}";
const OPENS: Duration = Duration::from_millis(260);

const PLACES: [(Option<&str>, &str); 5] = [
    (None, "url"),
    (Some("request-section-0"), "value-0"),
    (Some("request-section-2"), "value-0"),
    (Some("request-section-1"), "auth-username"),
    (Some("request-section-5"), "config-proxy-url"),
];

fn row() -> HeaderEntry {
    HeaderEntry::new("X-Base", VARIABLE)
}

fn shop() -> Shop {
    let basic = [("type", "basic"), ("username", VARIABLE)];
    let basic = basic.map(|(name, value)| (name.to_owned(), value.into()));
    let mut list = Request {
        url: VARIABLE.to_owned(),
        headers: vec![row()],
        auth: Some(AuthData(basic.into_iter().collect())),
        ..request("List", "GET")
    };
    list.params = vec![row()];
    list.settings.proxy = ProxyChoice::Custom(ProxyServer {
        url: VARIABLE.to_owned(),
        ..ProxyServer::default()
    });
    shop_with([(in_orders("list"), list)])
}

fn at<'a>(shop: &Shop, section: Option<&'static str>, cx: &'a mut TestAppContext) -> Opened<'a> {
    let mut app = open_requests(shop, cx);
    app.send(Command::UseEnvironment(Some(dev())));
    app.click_row("Orders");
    app.click_row("List");
    if let Some(section) = section {
        app.click(section);
    }
    app
}

fn assert_the_card_shows_the_value(app: &mut Opened<'_>, field: &str) {
    assert!(app.has("variable-card"), "{field}");
    assert_eq!(
        app.find("variable-card-environment").value(),
        Some("http://localhost:3000"),
        "{field}"
    );
}

#[gpui_kit::test]
fn the_keyboard_opens_the_card_from_every_kind_of_field(cx: &mut TestAppContext) {
    let shop = shop();
    let mut app = at(&shop, None, cx);
    for (section, field) in PLACES {
        if let Some(section) = section {
            app.click(section);
        }
        app.click(field);
        app.press("cmd-left");
        app.press("alt-enter");
        assert_the_card_shows_the_value(&mut app, field);
        app.press("escape");
        assert!(!app.has("variable-card"), "{field}");
    }
}

#[gpui_kit::test]
fn the_mouse_opens_the_card_from_every_kind_of_field(cx: &mut TestAppContext) {
    let shop = shop();
    let mut app = at(&shop, None, cx);
    for (section, field) in PLACES {
        if let Some(section) = section {
            app.click(section);
        }
        let bounds = app.find(field).bounds();
        let over = point(
            bounds.left() + px(30.),
            bounds.top() + bounds.size.height / 2.,
        );
        app.cx
            .update(|window, cx| window.pointer_move(over, None::<MouseButton>, cx));
        app.settle();
        app.cx.executor().advance_clock(OPENS);
        app.settle();
        assert_the_card_shows_the_value(&mut app, field);
        app.press("escape");
        assert!(!app.has("variable-card"), "{field}");
    }
}
