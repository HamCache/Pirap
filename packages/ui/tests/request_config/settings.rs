use std::fmt::Debug;
use std::time::Duration;

use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{Pixels, ScrollDelta, TestAppContext, point, px};
use pirap_application::ports::SendOrder;
use pirap_domain::request::HttpChoice;

use crate::common::Opened;
use crate::common::requests::request;
use crate::common::shop::Shop;
use crate::{SETTINGS, open_list, shop, wait};

fn open_settings<'a>(shop: &Shop, cx: &'a mut TestAppContext) -> Opened<'a> {
    let mut app = open_list(shop, cx);
    app.section(SETTINGS);
    app
}

const STEP: Pixels = px(-120.);

fn is_seen(app: &mut Opened<'_>, id: &'static str) -> bool {
    app.cx.update(|window, _| {
        let panel = window.find("request-settings").bounds();
        window.try_find(id).is_some_and(|found| {
            let bounds = found.bounds();
            bounds.top() >= panel.top() && bounds.bottom() <= panel.bottom()
        })
    })
}

fn roll(app: &mut Opened<'_>, by: Pixels) {
    app.cx.update(|window, cx| {
        let delta = ScrollDelta::Pixels(point(px(0.), by));
        window.scroll("request-settings", delta, cx);
    });
    app.settle();
}

fn click(app: &mut Opened<'_>, id: &'static str) {
    reveal(app, id);
    app.click(id);
}

fn reveal(app: &mut Opened<'_>, id: &'static str) {
    if is_seen(app, id) {
        return;
    }
    roll(app, px(10_000.));
    for _ in 0..40 {
        if is_seen(app, id) {
            return;
        }
        roll(app, STEP);
    }
    panic!("{id} is never seen");
}

fn write(app: &mut Opened<'_>, id: &'static str, label: &str, text: &str) {
    reveal(app, id);
    app.write_in(label, text);
}

fn sent(app: &mut Opened<'_>, shop: &Shop) -> SendOrder {
    let before = shop.fakes.sender.orders().len();
    shop.fakes.clock.advance_millis(1_000);
    app.click("send");
    wait(app, "the request is sent", |app| {
        shop.fakes.sender.orders().len() > before && app.label("send") == "Send"
    });
    shop.fakes.sender.orders().pop().expect("an order")
}

fn is_sent_and_goes_back<T: PartialEq + Debug>(
    app: &mut Opened<'_>,
    shop: &Shop,
    reset: &'static str,
    change: impl FnOnce(&mut Opened<'_>),
    read: impl Fn(&SendOrder) -> T,
    changed: T,
) {
    let first = read(&sent(app, shop));
    assert_ne!(first, changed);
    change(app);
    assert_eq!(read(&sent(app, shop)), changed, "before {reset}");
    click(app, reset);
    assert_eq!(read(&sent(app, shop)), first);
    assert!(app.request().settings.is_default());
}

#[gpui_kit::test]
fn the_chosen_http_version_is_sent(cx: &mut TestAppContext) {
    let shop = shop(request("List", "GET"));
    let mut app = open_settings(&shop, cx);
    is_sent_and_goes_back(
        &mut app,
        &shop,
        "reset-config-http",
        |app| app.pick("config-http", 2),
        |order| order.settings.http,
        HttpChoice::Http2,
    );
}

#[gpui_kit::test]
fn the_typed_timeout_is_sent(cx: &mut TestAppContext) {
    let shop = shop(request("List", "GET"));
    let mut app = open_settings(&shop, cx);
    is_sent_and_goes_back(
        &mut app,
        &shop,
        "reset-config-timeout",
        |app| write(app, "config-timeout", "Timeout (ms)", "1500"),
        |order| order.settings.timeout,
        Some(Duration::from_millis(1_500)),
    );
    assert_eq!(app.shown_in("Timeout (ms)"), "0");
}

#[gpui_kit::test]
fn a_timeout_that_is_no_number_is_explained_and_not_sent(cx: &mut TestAppContext) {
    let shop = shop(request("List", "GET"));
    let mut app = open_settings(&shop, cx);
    write(&mut app, "config-timeout", "Timeout (ms)", "soon");
    assert!(
        app.says("Type whole milliseconds, 0 or more"),
        "{:?}",
        app.texts()
    );
    assert!(app.request().settings.is_default());
    assert_eq!(sent(&mut app, &shop).settings.timeout, None);
    click(&mut app, "reset-config-timeout");
    assert_eq!(app.shown_in("Timeout (ms)"), "0");
    assert!(!app.says("Type whole milliseconds, 0 or more"));
}

#[gpui_kit::test]
fn cookies_that_are_off_are_left_out(cx: &mut TestAppContext) {
    let shop = shop(request("List", "GET"));
    let mut app = open_settings(&shop, cx);
    is_sent_and_goes_back(
        &mut app,
        &shop,
        "reset-config-cookies",
        |app| click(app, "config-cookies"),
        |order| order.cookies.is_some(),
        false,
    );
}

#[gpui_kit::test]
fn redirects_that_are_not_followed_are_sent_so(cx: &mut TestAppContext) {
    let shop = shop(request("List", "GET"));
    let mut app = open_settings(&shop, cx);
    is_sent_and_goes_back(
        &mut app,
        &shop,
        "reset-config-follow-redirects",
        |app| click(app, "config-follow-redirects"),
        |order| order.settings.follow_redirects,
        false,
    );
}

#[gpui_kit::test]
fn the_typed_number_of_redirects_is_sent(cx: &mut TestAppContext) {
    let shop = shop(request("List", "GET"));
    let mut app = open_settings(&shop, cx);
    is_sent_and_goes_back(
        &mut app,
        &shop,
        "reset-config-most-redirects",
        |app| {
            write(app, "config-most-redirects", "Maximum redirects", "3");
            write(app, "config-most-redirects", "Maximum redirects", "-1");
            assert!(
                app.says("Type a whole number, 0 or more"),
                "{:?}",
                app.texts()
            );
            write(app, "config-most-redirects", "Maximum redirects", "4");
        },
        |order| order.settings.most_redirects,
        4,
    );
}

#[gpui_kit::test]
fn the_other_switches_are_sent(cx: &mut TestAppContext) {
    type Read = fn(&SendOrder) -> bool;
    let switches: [(&'static str, &'static str, Read); 5] = [
        ("config-keep-method", "reset-config-keep-method", |order| {
            order.settings.keep_method
        }),
        ("config-send-auth", "reset-config-send-auth", |order| {
            order.settings.send_auth_to_other_hosts
        }),
        (
            "config-drop-referer",
            "reset-config-drop-referer",
            |order| order.settings.drop_referer,
        ),
        ("config-encode-url", "reset-config-encode-url", |order| {
            order.settings.encode_url
        }),
        ("config-strict-http", "reset-config-strict-http", |order| {
            order.settings.strict_http
        }),
    ];
    let shop = shop(request("List", "GET"));
    let mut app = open_settings(&shop, cx);
    for (id, reset, read) in switches {
        let changed = !read(&sent(&mut app, &shop));
        is_sent_and_goes_back(&mut app, &shop, reset, |app| click(app, id), read, changed);
    }
}

#[gpui_kit::test]
fn settings_all_go_back_to_the_first_values(cx: &mut TestAppContext) {
    let shop = shop(request("List", "GET"));
    let mut app = open_settings(&shop, cx);
    let first = sent(&mut app, &shop).settings;
    write(&mut app, "config-timeout", "Timeout (ms)", "1500");
    click(&mut app, "config-strict-http");
    write(
        &mut app,
        "config-most-redirects",
        "Maximum redirects",
        "many",
    );
    click(&mut app, "reset-settings");
    assert!(app.request().settings.is_default());
    assert_eq!(app.shown_in("Timeout (ms)"), "0");
    assert_eq!(app.shown_in("Maximum redirects"), "10");
    assert_eq!(sent(&mut app, &shop).settings, first);
}
