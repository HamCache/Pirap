use std::fmt::Debug;
use std::path::PathBuf;
use std::time::Duration;

use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{Pixels, ScrollDelta, TestAppContext, point, px};
use pirap_application::ports::{Certificate, DocumentStore as _, Proxy, SendOrder};
use pirap_domain::request::{HttpChoice, ProxyChoice, ProxyServer, TlsVersion};
use pirap_domain::{Document, Group, SecretSlot, SecretValue};

use crate::common::Opened;
use crate::common::requests::{document, in_orders, path, request};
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
    wait(app, "the request is sent or asked about", |app| {
        app.has("approve-host") || shop.fakes.sender.orders().len() > before
    });
    if app.has("approve-host") {
        shop.fakes.clock.advance_millis(1_000);
        app.click("approve-host");
    }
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

const PROXY_URL: &str = "http://127.0.0.1:8080";

fn own_proxy(app: &mut Opened<'_>) {
    reveal(app, "config-proxy");
    app.pick("config-proxy", 3);
}

fn own(order: &SendOrder) -> Option<(String, String, String, Vec<String>)> {
    match &order.settings.proxy {
        Proxy::Custom {
            url,
            username,
            password,
            bypass,
        } => Some((
            url.clone(),
            username.clone(),
            password.expose().to_owned(),
            bypass.clone(),
        )),
        Proxy::System | Proxy::Off => None,
    }
}

#[gpui_kit::test]
fn the_chosen_proxy_is_sent(cx: &mut TestAppContext) {
    let shop = shop(request("List", "GET"));
    let mut app = open_settings(&shop, cx);
    is_sent_and_goes_back(
        &mut app,
        &shop,
        "reset-config-proxy",
        |app| {
            reveal(app, "config-proxy");
            app.pick("config-proxy", 2);
        },
        |order| matches!(order.settings.proxy, Proxy::Off),
        true,
    );
}

#[gpui_kit::test]
fn a_request_takes_the_proxy_of_its_collection_until_it_asks_for_the_one_of_this_mac(
    cx: &mut TestAppContext,
) {
    let of_the_collection = ProxyChoice::Custom(ProxyServer {
        url: PROXY_URL.to_owned(),
        ..ProxyServer::default()
    });
    let collection = Document::Collection(Group {
        name: "Orders".to_owned(),
        proxy: of_the_collection,
        ..Group::default()
    });
    let list = document(request("List", "GET"));
    let shop = Shop::with([
        (path("collections/orders/collection.yaml"), collection),
        (in_orders("list"), list),
    ]);
    let mut app = open_settings(&shop, cx);
    let above = Some((PROXY_URL.to_owned(), String::new(), String::new(), vec![]));
    assert_eq!(own(&sent(&mut app, &shop)), above);

    reveal(&mut app, "config-proxy");
    app.pick("config-proxy", 1);
    let order = sent(&mut app, &shop);
    assert!(matches!(order.settings.proxy, Proxy::System));
    assert_eq!(app.request().settings.proxy, ProxyChoice::System);

    app.pick("config-proxy", 0);
    assert_eq!(own(&sent(&mut app, &shop)), above);
    assert!(app.request().settings.is_default());
}

#[gpui_kit::test]
fn each_part_of_an_own_proxy_is_sent_and_goes_back(cx: &mut TestAppContext) {
    let shop = shop(request("List", "GET"));
    let mut app = open_settings(&shop, cx);
    own_proxy(&mut app);
    write(&mut app, "config-proxy-url", "Proxy URL", PROXY_URL);
    write(
        &mut app,
        "config-proxy-bypass",
        "Hosts that skip the proxy",
        "localhost, *.internal",
    );
    write(
        &mut app,
        "config-proxy-username",
        "Proxy user name",
        "clerk",
    );
    write(
        &mut app,
        "proxy/password",
        "Proxy password",
        "made-up-password",
    );
    let hosts = vec!["localhost".to_owned(), "*.internal".to_owned()];
    let typed = (
        PROXY_URL.to_owned(),
        "clerk".to_owned(),
        "made-up-password".to_owned(),
        hosts,
    );
    assert_eq!(own(&sent(&mut app, &shop)), Some(typed));
    assert!(!format!("{:?}", app.request()).contains("made-up-password"));
    click(&mut app, "reset-config-proxy-password");
    click(&mut app, "reset-config-proxy-username");
    click(&mut app, "reset-config-proxy-bypass");
    let left = (
        PROXY_URL.to_owned(),
        String::new(),
        String::new(),
        Vec::new(),
    );
    assert_eq!(own(&sent(&mut app, &shop)), Some(left));
    reveal(&mut app, "config-proxy-username");
    assert!(app.shown_in("Proxy user name").is_empty());
    click(&mut app, "reset-config-proxy");
    assert!(matches!(
        sent(&mut app, &shop).settings.proxy,
        Proxy::System
    ));
    assert!(app.request().settings.is_default());
}

#[gpui_kit::test]
fn a_proxy_address_that_is_not_allowed_is_explained_and_not_kept(cx: &mut TestAppContext) {
    let shop = shop(request("List", "GET"));
    let mut app = open_settings(&shop, cx);
    own_proxy(&mut app);
    let missing = "Type the address of the proxy. The request is not sent without it";
    assert!(app.says(missing), "{:?}", app.texts());
    write(
        &mut app,
        "config-proxy-url",
        "Proxy URL",
        "ftp://files.test",
    );
    leave(&mut app);
    assert!(app.says("This is not a proxy address, such as http://127.0.0.1:8080"));
    assert_eq!(url_of(&mut app), "");
    write(&mut app, "config-proxy-url", "Proxy URL", PROXY_URL);
    leave(&mut app);
    write(
        &mut app,
        "config-proxy-url",
        "Proxy URL",
        "http://clerk:made-up-password@127.0.0.1",
    );
    leave(&mut app);
    assert!(app.says("Put the user name and password in the fields below, not in the URL"));
    assert_eq!(url_of(&mut app), PROXY_URL);
}

#[gpui_kit::test]
fn an_own_proxy_comes_back_after_another_choice(cx: &mut TestAppContext) {
    let shop = shop(request("List", "GET"));
    let mut app = open_settings(&shop, cx);
    own_proxy(&mut app);
    write(&mut app, "config-proxy-url", "Proxy URL", PROXY_URL);
    reveal(&mut app, "config-proxy");
    app.pick("config-proxy", 0);
    own_proxy(&mut app);
    assert_eq!(url_of(&mut app), PROXY_URL);
}

fn url_of(app: &mut Opened<'_>) -> String {
    match app.request().settings.proxy {
        ProxyChoice::Custom(server) => server.url,
        ProxyChoice::Inherit | ProxyChoice::System | ProxyChoice::Off => panic!("an own proxy"),
    }
}

#[gpui_kit::test]
fn the_proxy_password_is_saved_to_the_secret_file_only(cx: &mut TestAppContext) {
    let shop = shop(request("List", "GET"));
    let mut app = open_settings(&shop, cx);
    own_proxy(&mut app);
    write(&mut app, "config-proxy-url", "Proxy URL", PROXY_URL);
    write(
        &mut app,
        "proxy/password",
        "Proxy password",
        "made-up-password",
    );
    app.click("save-request");
    wait(&mut app, "the request is saved", |app| {
        app.page().item.draft.is_none()
    });
    let on_disk = shop.workspace.documents.load(&in_orders("list"));
    let on_disk = on_disk.expect("the request is there");
    assert_eq!(
        on_disk.secrets.get(&SecretSlot::proxy_password()),
        Some(&SecretValue::new("made-up-password"))
    );
    let written = format!("{:?}", on_disk.document);
    assert!(!written.contains("made-up"), "{written}");
}

fn pem(order: &SendOrder) -> Option<(PathBuf, PathBuf, String)> {
    match &order.settings.client_certificate {
        Some(Certificate::Pem {
            certificate,
            key,
            passphrase,
        }) => Some((
            certificate.clone(),
            key.clone(),
            passphrase.expose().to_owned(),
        )),
        Some(Certificate::Pfx { .. }) | None => None,
    }
}

fn choose(app: &mut Opened<'_>, shop: &Shop, id: &'static str, file: &str) {
    let path = shop.root.as_path().join(file);
    shop.fakes.files.put(&path, "made-up content");
    click(app, id);
    assert!(app.cx.did_prompt_for_paths());
    app.cx
        .simulate_path_prompt_response(|_| Some(vec![path.clone()]));
    app.settle();
}

#[gpui_kit::test]
fn a_certificate_that_is_not_checked_is_sent_so_and_says_the_risk(cx: &mut TestAppContext) {
    let shop = shop(request("List", "GET"));
    let mut app = open_settings(&shop, cx);
    let risk = "Not checked: anyone between you and the server can read and change the request";
    is_sent_and_goes_back(
        &mut app,
        &shop,
        "reset-config-verify-tls",
        |app| {
            click(app, "config-verify-tls");
            assert!(app.says(risk), "{:?}", app.texts());
        },
        |order| order.settings.verify_tls,
        false,
    );
    assert!(!app.says(risk));
}

#[gpui_kit::test]
fn the_files_and_passphrase_of_a_client_certificate_are_sent(cx: &mut TestAppContext) {
    let shop = shop(request("List", "GET"));
    let mut app = open_settings(&shop, cx);
    reveal(&mut app, "config-certificate");
    app.pick("config-certificate", 1);
    choose(
        &mut app,
        &shop,
        "choose-certificate-file",
        "certs/client.pem",
    );
    choose(&mut app, &shop, "choose-key-file", "certs/client.key");
    write(
        &mut app,
        "certificate/passphrase",
        "Certificate passphrase",
        "made-up-passphrase",
    );
    let (certificate, key, passphrase) = pem(&sent(&mut app, &shop)).expect("a PEM certificate");
    assert!(certificate.ends_with("certs/client.pem"), "{certificate:?}");
    assert!(key.ends_with("certs/client.key"), "{key:?}");
    assert_eq!(passphrase, "made-up-passphrase");
    assert!(!format!("{:?}", app.request()).contains("made-up"));
    click(&mut app, "reset-config-passphrase");
    let left = pem(&sent(&mut app, &shop)).expect("a PEM certificate");
    assert_eq!(left.2, "");
    click(&mut app, "reset-config-key-file");
    reveal(&mut app, "choose-key-file");
    assert!(app.says("No file chosen"), "{:?}", app.texts());
    click(&mut app, "reset-config-certificate");
    assert!(sent(&mut app, &shop).settings.client_certificate.is_none());
    assert!(app.request().settings.is_default());
}

#[gpui_kit::test]
fn a_pfx_file_is_sent(cx: &mut TestAppContext) {
    let shop = shop(request("List", "GET"));
    let mut app = open_settings(&shop, cx);
    is_sent_and_goes_back(
        &mut app,
        &shop,
        "reset-config-certificate",
        |app| {
            reveal(app, "config-certificate");
            app.pick("config-certificate", 2);
            choose(app, &shop, "choose-pfx-file", "certs/client.pfx");
        },
        |order| match &order.settings.client_certificate {
            Some(Certificate::Pfx { file, .. }) => file.ends_with("certs/client.pfx"),
            Some(Certificate::Pem { .. }) | None => false,
        },
        true,
    );
}

#[gpui_kit::test]
fn the_versions_that_are_turned_off_are_sent_but_never_all(cx: &mut TestAppContext) {
    let shop = shop(request("List", "GET"));
    let mut app = open_settings(&shop, cx);
    is_sent_and_goes_back(
        &mut app,
        &shop,
        "reset-config-versions",
        |app| {
            click(app, "config-tls-1-2");
            click(app, "config-tls-1-3");
        },
        |order| order.settings.tls_versions_off.clone(),
        vec![TlsVersion::V1_0, TlsVersion::V1_1, TlsVersion::V1_2],
    );
}

#[gpui_kit::test]
fn the_named_ciphers_are_sent_and_a_wrong_name_is_not(cx: &mut TestAppContext) {
    let shop = shop(request("List", "GET"));
    let mut app = open_settings(&shop, cx);
    is_sent_and_goes_back(
        &mut app,
        &shop,
        "reset-config-ciphers",
        |app| {
            let label = "Cipher suites";
            write(app, "config-ciphers", label, "TLS_AES_256_GCM_SHA384");
            leave(app);
            write(app, "config-ciphers", label, "no such suite!");
            assert!(app.says("A suite name has letters, digits, - and _ only"));
        },
        |order| order.settings.ciphers.clone(),
        vec!["TLS_AES_256_GCM_SHA384".to_owned()],
    );
    write(
        &mut app,
        "config-ciphers",
        "Cipher suites",
        "ECDHE-RSA-AES128-GCM-SHA256",
    );
    click(&mut app, "config-tls-1-2");
    reveal(&mut app, "config-ciphers");
    assert!(app.says("No suite here fits a TLS version that is on"));
}

fn tab_to(app: &mut Opened<'_>, id: &'static str) {
    for _ in 0..120 {
        app.press("tab");
        if app.has(id) && app.is_focused(id) {
            return;
        }
    }
    panic!("the keyboard never reaches {id}");
}

#[gpui_kit::test]
fn the_keyboard_reaches_a_low_row_scrolls_to_it_and_brings_it_back(cx: &mut TestAppContext) {
    let shop = shop(request("List", "GET"));
    let mut app = open_settings(&shop, cx);
    assert!(!is_seen(&mut app, "config-verify-tls"));
    tab_to(&mut app, "config-verify-tls");
    assert!(is_seen(&mut app, "config-verify-tls"));
    app.press("space");
    assert!(!app.request().settings.verify_tls);
    app.press("shift-tab");
    assert!(app.is_focused("reset-config-verify-tls"));
    app.press("enter");
    assert!(app.request().settings.verify_tls);
    assert!(app.is_focused("config-verify-tls"));
}

fn type_keys(app: &mut Opened<'_>, text: &str) {
    for one in text.chars() {
        match one {
            ' ' => app.press("space"),
            one => app.press(&one.to_string()),
        }
    }
}

fn type_in(app: &mut Opened<'_>, id: &'static str, label: &str, text: &str) {
    reveal(app, id);
    app.click_label(label);
    app.press("cmd-a");
    if text.is_empty() {
        app.press("backspace");
    }
    type_keys(app, text);
}

fn leave(app: &mut Opened<'_>) {
    app.press("tab");
}

#[gpui_kit::test]
fn a_number_that_goes_wrong_while_it_is_typed_keeps_what_was_there(cx: &mut TestAppContext) {
    let shop = shop(request("List", "GET"));
    let mut app = open_settings(&shop, cx);
    type_in(&mut app, "config-timeout", "Timeout (ms)", "5000");
    assert_eq!(app.request().settings.timeout_ms, 5_000);
    leave(&mut app);
    type_in(&mut app, "config-timeout", "Timeout (ms)", "10s");
    assert_eq!(app.request().settings.timeout_ms, 5_000);
    assert!(app.says("Type whole milliseconds, 0 or more"));
    type_in(&mut app, "config-most-redirects", "Maximum redirects", "7x");
    assert_eq!(app.request().settings.most_redirects, 10);
    type_in(&mut app, "config-timeout", "Timeout (ms)", "");
    assert_eq!(app.request().settings.timeout_ms, 0);
    assert!(!app.says("Type whole milliseconds, 0 or more"));
}

#[gpui_kit::test]
fn an_address_that_goes_wrong_while_it_is_typed_keeps_what_was_there(cx: &mut TestAppContext) {
    let shop = shop(request("List", "GET"));
    let mut app = open_settings(&shop, cx);
    own_proxy(&mut app);
    type_in(&mut app, "config-proxy-url", "Proxy URL", PROXY_URL);
    leave(&mut app);
    assert_eq!(url_of(&mut app), PROXY_URL);
    for wrong in ["http://proxy.corp:80808", "ftp://files.test"] {
        type_in(&mut app, "config-proxy-url", "Proxy URL", wrong);
        leave(&mut app);
        assert_eq!(url_of(&mut app), PROXY_URL, "{wrong}");
    }
    type_in(&mut app, "config-ciphers", "Cipher suites", "AES !");
    assert_eq!(app.request().settings.ciphers, Vec::<String>::new());
}

#[gpui_kit::test]
fn a_login_typed_into_a_proxy_address_never_reaches_the_request(cx: &mut TestAppContext) {
    let shop = shop(request("List", "GET"));
    let mut app = open_settings(&shop, cx);
    own_proxy(&mut app);
    type_in(
        &mut app,
        "config-proxy-url",
        "Proxy URL",
        "http://clerk:1234",
    );
    assert_eq!(url_of(&mut app), "");
    type_keys(&mut app, "@127.0.0.1");
    leave(&mut app);
    assert_eq!(url_of(&mut app), "");
    assert!(app.says("Put the user name and password in the fields below, not in the URL"));
}

#[gpui_kit::test]
fn coming_back_to_settings_shows_the_value_the_request_holds(cx: &mut TestAppContext) {
    let shop = shop(request("List", "GET"));
    let mut app = open_settings(&shop, cx);
    type_in(
        &mut app,
        "config-most-redirects",
        "Maximum redirects",
        "soon",
    );
    app.section(crate::HEADERS);
    app.section(SETTINGS);
    reveal(&mut app, "config-most-redirects");
    assert_eq!(app.shown_in("Maximum redirects"), "10");
    assert!(!app.says("Type a whole number, 0 or more"));
}

#[gpui_kit::test]
fn reset_forgets_the_proxy_that_was_left_behind(cx: &mut TestAppContext) {
    for reset in ["reset-settings", "reset-config-proxy"] {
        let shop = shop(request("List", "GET"));
        let mut app = open_settings(&shop, cx);
        own_proxy(&mut app);
        write(&mut app, "config-proxy-url", "Proxy URL", PROXY_URL);
        leave(&mut app);
        write(
            &mut app,
            "proxy/password",
            "Proxy password",
            "made-up-password",
        );
        click(&mut app, reset);
        own_proxy(&mut app);
        assert_eq!(url_of(&mut app), "", "{reset}");
        write(&mut app, "config-proxy-url", "Proxy URL", PROXY_URL);
        leave(&mut app);
        let (_, _, password, _) = own(&sent(&mut app, &shop)).expect("an own proxy");
        assert_eq!(password, "", "{reset}");
    }
}

fn pfx_passphrase(order: &SendOrder) -> Option<String> {
    match &order.settings.client_certificate {
        Some(Certificate::Pfx { passphrase, .. }) => Some(passphrase.expose().to_owned()),
        Some(Certificate::Pem { .. }) | None => None,
    }
}

#[gpui_kit::test]
fn one_press_hides_a_proxy_password_that_was_just_typed(cx: &mut TestAppContext) {
    let shop = shop(request("List", "GET"));
    let mut app = open_settings(&shop, cx);
    own_proxy(&mut app);
    let (eye, label, secret) = ("show-proxy/password", "Proxy password", "made-up-password");
    write(&mut app, "proxy/password", label, secret);
    app.one_slow_press_hides(eye, label, secret);
}

#[gpui_kit::test]
fn one_press_hides_a_passphrase_that_was_just_typed(cx: &mut TestAppContext) {
    let shop = shop(request("List", "GET"));
    let mut app = open_settings(&shop, cx);
    reveal(&mut app, "config-certificate");
    app.pick("config-certificate", 1);
    let (eye, label, secret) = (
        "show-certificate/passphrase",
        "Certificate passphrase",
        "made-up-passphrase",
    );
    write(&mut app, "certificate/passphrase", label, secret);
    app.one_slow_press_hides(eye, label, secret);
}

#[gpui_kit::test]
fn each_kind_of_certificate_keeps_its_own_passphrase(cx: &mut TestAppContext) {
    let shop = shop(request("List", "GET"));
    let mut app = open_settings(&shop, cx);
    reveal(&mut app, "config-certificate");
    app.pick("config-certificate", 1);
    choose(
        &mut app,
        &shop,
        "choose-certificate-file",
        "certs/client.pem",
    );
    choose(&mut app, &shop, "choose-key-file", "certs/client.key");
    write(
        &mut app,
        "certificate/passphrase",
        "Certificate passphrase",
        "made-up-pem",
    );
    reveal(&mut app, "config-certificate");
    app.pick("config-certificate", 2);
    choose(&mut app, &shop, "choose-pfx-file", "certs/client.pfx");
    assert_eq!(pfx_passphrase(&sent(&mut app, &shop)), Some(String::new()));
    reveal(&mut app, "config-certificate");
    app.pick("config-certificate", 1);
    let (_, _, passphrase) = pem(&sent(&mut app, &shop)).expect("a PEM certificate");
    assert_eq!(passphrase, "made-up-pem");
    click(&mut app, "reset-config-certificate");
    reveal(&mut app, "config-certificate");
    app.pick("config-certificate", 1);
    choose(
        &mut app,
        &shop,
        "choose-certificate-file",
        "certs/client.pem",
    );
    choose(&mut app, &shop, "choose-key-file", "certs/client.key");
    let (_, _, passphrase) = pem(&sent(&mut app, &shop)).expect("a PEM certificate");
    assert_eq!(passphrase, "");
}

#[gpui_kit::test]
fn a_value_without_a_row_leaves_no_mark_and_outlives_reset(cx: &mut TestAppContext) {
    let mut first = request("List", "GET");
    first.settings.server_cipher_order = true;
    let shop = shop(first);
    let mut app = open_settings(&shop, cx);
    assert_eq!(app.section_name(SETTINGS), "Settings");
    assert_eq!(app.find("reset-settings").disabled(), Some(true));
    click(&mut app, "config-strict-http");
    click(&mut app, "reset-settings");
    assert!(app.request().settings.server_cipher_order);
    assert!(!app.request().settings.strict_http);
}

#[gpui_kit::test]
fn an_address_is_kept_when_send_or_another_tab_is_clicked_right_after_it(cx: &mut TestAppContext) {
    let shop = shop(request("List", "GET"));
    let mut app = open_settings(&shop, cx);
    own_proxy(&mut app);

    type_in(&mut app, "config-proxy-url", "Proxy URL", PROXY_URL);
    let (url, ..) = own(&sent(&mut app, &shop)).expect("an own proxy");
    assert_eq!(url, PROXY_URL);

    type_in(
        &mut app,
        "config-proxy-url",
        "Proxy URL",
        "http://proxy.corp:8080",
    );
    app.section(crate::HEADERS);
    assert_eq!(url_of(&mut app), "http://proxy.corp:8080");
}

#[gpui_kit::test]
fn reset_forgets_the_passphrase_of_the_kind_that_was_left(cx: &mut TestAppContext) {
    for reset in ["reset-settings", "reset-config-certificate"] {
        let shop = shop(request("List", "GET"));
        let mut app = open_settings(&shop, cx);
        reveal(&mut app, "config-certificate");
        app.pick("config-certificate", 1);
        let (slot, label) = ("certificate/passphrase", "Certificate passphrase");
        write(&mut app, slot, label, "made-up-pem");
        reveal(&mut app, "config-certificate");
        app.pick("config-certificate", 2);
        click(&mut app, reset);
        reveal(&mut app, "config-certificate");
        app.pick("config-certificate", 1);
        let (id, file) = ("choose-certificate-file", "certs/client.pem");
        choose(&mut app, &shop, id, file);
        choose(&mut app, &shop, "choose-key-file", "certs/client.key");
        let (_, _, passphrase) = pem(&sent(&mut app, &shop)).expect("a PEM certificate");
        assert_eq!(passphrase, "", "{reset}");
    }
}

#[gpui_kit::test]
fn reset_forgets_the_password_of_a_proxy_that_was_left(cx: &mut TestAppContext) {
    for reset in ["reset-settings", "reset-config-proxy"] {
        let shop = shop(request("List", "GET"));
        let mut app = open_settings(&shop, cx);
        own_proxy(&mut app);
        let (slot, label) = ("proxy/password", "Proxy password");
        write(&mut app, slot, label, "made-up-password");
        reveal(&mut app, "config-proxy");
        app.pick("config-proxy", 2);
        click(&mut app, reset);
        own_proxy(&mut app);
        write(&mut app, "config-proxy-url", "Proxy URL", PROXY_URL);
        leave(&mut app);
        let (_, _, password, _) = own(&sent(&mut app, &shop)).expect("an own proxy");
        assert_eq!(password, "", "{reset}");
    }
}
