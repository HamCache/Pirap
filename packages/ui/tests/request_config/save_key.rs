use gpui_kit::TestAppContext;
use pirap_application::ports::DocumentStore as _;
use pirap_domain::request::{Body, ProxyChoice, ProxyServer, RawLanguage, Request};
use pirap_domain::{Document, HeaderEntry};

use crate::common::Opened;
use crate::common::requests::{in_orders, request};
use crate::common::shop::Shop;
use crate::{BODY, DOCS, HEADERS, SCRIPT, SETTINGS, open_list, shop};

fn filled() -> Request {
    Request {
        headers: vec![HeaderEntry {
            extra: Default::default(),
            name: "X-Mode".to_owned(),
            value: "old".to_owned(),
            enabled: true,
            description: String::new(),
        }],
        body: Body::Raw {
            language: RawLanguage::Text,
            text: "old".to_owned(),
            extra: Default::default(),
        },
        ..request("List", "POST")
    }
}

fn saved(shop: &Shop) -> Request {
    let loaded = shop.workspace.documents.load(&in_orders("list"));
    match loaded.expect("the request is there").document {
        Document::Request(request) => *request,
        other => panic!("not a request: {other:?}"),
    }
}

fn assert_the_key_saves(app: &mut Opened<'_>, shop: &Shop) {
    let typed = app.request();
    assert_ne!(saved(shop), typed);
    app.press("cmd-s");
    assert!(app.page().item.draft.is_none(), "{:?}", app.texts());
    assert_eq!(saved(shop), typed);
}

#[gpui_kit::test]
fn command_s_saves_from_the_url(cx: &mut TestAppContext) {
    let shop = shop(filled());
    let mut app = open_list(&shop, cx);
    app.click("url");
    app.replace("http://new.test");
    assert_the_key_saves(&mut app, &shop);
}

#[gpui_kit::test]
fn command_s_saves_from_a_cell_and_from_an_editor(cx: &mut TestAppContext) {
    let shop = shop(filled());
    let mut app = open_list(&shop, cx);
    app.section(HEADERS);
    app.click("value-0");
    app.replace("new");
    assert_the_key_saves(&mut app, &shop);
    app.section(BODY);
    app.write_in("Body", "new words");
    assert_the_key_saves(&mut app, &shop);
}

#[gpui_kit::test]
fn command_s_saves_when_no_field_has_the_keyboard(cx: &mut TestAppContext) {
    let shop = shop(filled());
    let mut app = open_list(&shop, cx);
    app.click("url");
    app.replace("http://new.test");
    app.section(DOCS);
    assert_the_key_saves(&mut app, &shop);
}

#[gpui_kit::test]
fn command_s_does_nothing_when_there_is_nothing_to_save(cx: &mut TestAppContext) {
    let shop = shop(filled());
    let mut app = open_list(&shop, cx);
    let (texts, writes) = (app.texts(), shop.workspace.documents.draft_writes());
    app.click("url");
    app.press("cmd-s");
    assert_eq!(app.texts(), texts);
    assert_eq!(shop.workspace.documents.draft_writes(), writes);
    assert_eq!(saved(&shop), filled());
}

#[gpui_kit::test]
fn command_s_saves_from_a_script(cx: &mut TestAppContext) {
    let shop = shop(filled());
    let mut app = open_list(&shop, cx);
    app.section(SCRIPT);
    app.write_in("Post-response", "let a = 1;");
    assert_the_key_saves(&mut app, &shop);
    assert_eq!(saved(&shop).scripts.after_response, "let a = 1;");
}

#[gpui_kit::test]
fn command_s_saves_an_address_that_is_still_typed(cx: &mut TestAppContext) {
    let mut list = filled();
    list.settings.proxy = ProxyChoice::Custom(ProxyServer {
        url: "http://old.test:1".to_owned(),
        ..ProxyServer::default()
    });
    let shop = shop(list);
    let mut app = open_list(&shop, cx);
    app.section(SETTINGS);
    app.click("config-proxy-url");
    app.replace("http://127.0.0.1:9");
    app.press("cmd-s");
    let proxy = saved(&shop).settings.proxy;
    let url = proxy.server().map(|server| server.url.as_str());
    assert_eq!(url, Some("http://127.0.0.1:9"));
    assert!(app.page().item.draft.is_none());
}
