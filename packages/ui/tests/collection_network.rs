mod common;

use std::path::Path;

use common::requests::{document, enter, in_orders, path, request};
use common::shop::{Shop, dev};
use common::{Opened, open};
use gpui_kit::{ScrollDelta, ScrollEvent, TestAppContext, point, px};
use pirap_application::ports::{CertificateFiles, CertificatePaths, DocumentStore as _};
use pirap_domain::request::{ProxyChoice, ProxyServer};
use pirap_domain::{
    CertificateId, CertificateKind, CertificateRow, DocPath, Document, Group, LanguageCode,
    Presets, RequestKind, SecretSlot, SecretValue, Settings, VarName, Variable,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum By {
    Mouse,
    Keyboard,
}

const WAYS: [(&str, By); 4] = [
    ("en", By::Mouse),
    ("en", By::Keyboard),
    ("th", By::Mouse),
    ("th", By::Keyboard),
];

fn orders() -> DocPath {
    path("collections/orders/collection.yaml")
}

fn refunds() -> DocPath {
    path("collections/orders/refunds/folder.yaml")
}

fn named(name: &str) -> Group {
    Group {
        name: name.to_owned(),
        ..Group::default()
    }
}

fn shop_of(collection: Group, folder: Group) -> Shop {
    Shop::with([
        (dev(), common::shop::dev_document()),
        (orders(), Document::Collection(collection)),
        (refunds(), Document::Folder(folder)),
        (in_orders("list"), document(request("List", "GET"))),
        (
            path("collections/orders/refunds/refund.yaml"),
            document(request("Refund", "POST")),
        ),
    ])
}

fn open_in<'a>(language: &str, shop: &Shop, cx: &'a mut TestAppContext) -> Opened<'a> {
    let settings = Settings {
        language: LanguageCode::parse(language).expect("the app has this language"),
        ..Settings::default()
    };
    let app = open(&shop.fakes, settings, cx);
    app.cx.executor().allow_parking();
    enter(shop, app)
}

fn on_disk(shop: &Shop, path: &DocPath) -> Group {
    let loaded = shop.workspace.documents.load(path);
    let document = loaded.expect("the group is there").document;
    document.group().expect("it is a group").clone()
}

impl Opened<'_> {
    fn open_group(&mut self, name: &str) {
        if name == "Refunds" {
            self.click_arrow("Orders");
        }
        self.click_row(name);
    }

    fn tab_named(&mut self, name: &str) -> String {
        let ids = (0..12).map(|place| format!("group-section-{place}"));
        let shown: Vec<String> = ids.filter(|id| self.has(id.clone())).collect();
        let mut found = shown.into_iter().filter(|id| {
            let label = self.label(id.clone());
            label.starts_with(name)
        });
        found.next().expect("the page has this tab")
    }

    fn show_tab(&mut self, name: &str, by: By) {
        let wanted = self.tab_named(name);
        if by == By::Mouse {
            self.click(wanted);
            return;
        }
        for _ in 0..12 {
            if self.find(wanted.clone()).selected() == Some(true) {
                return;
            }
            let mut ids = (0..12).map(|place| format!("group-section-{place}"));
            let shown = ids
                .find(|id| self.has(id.clone()) && self.find(id.clone()).selected() == Some(true));
            self.tab_to(&shown.expect("one tab is shown"));
            self.press("right");
        }
        panic!("the keyboard does not show the tab {name}");
    }

    fn tab_to(&mut self, id: &str) {
        for _ in 0..140 {
            if self.has(id.to_owned()) && self.is_focused(id.to_owned()) {
                return;
            }
            self.press("tab");
        }
        panic!("the keyboard never reaches {id}: {:?}", self.labels());
    }

    fn click_seen(&mut self, id: &str) {
        let at = self.find(id.to_owned()).bounds().center();
        let size = self.cx.update(|window, _| window.viewport_size());
        if at.y > size.height - px(90.) {
            self.cx.simulate_event(ScrollEvent {
                position: point(at.x, size.height / 2.),
                delta: ScrollDelta::Pixels(point(px(0.), size.height / 2. - at.y)),
                ..ScrollEvent::default()
            });
            self.settle();
        }
        self.click(id.to_owned());
    }

    fn type_in(&mut self, id: &str, text: &str, by: By) {
        match by {
            By::Mouse => self.click_seen(id),
            By::Keyboard => self.tab_to(id),
        }
        if text.is_empty() {
            self.press("cmd-a");
            self.press("backspace");
        } else {
            self.replace(text);
        }
    }

    fn push(&mut self, id: &str, by: By) {
        match by {
            By::Mouse => self.click_seen(id),
            By::Keyboard => {
                self.tab_to(id);
                self.press("enter");
            }
        }
    }

    fn choose(&mut self, id: &str, place: usize, by: By) {
        self.push(id, by);
        match by {
            By::Mouse => self.click(("choice", place)),
            By::Keyboard => {
                self.press("home");
                for _ in 0..place {
                    self.press("down");
                }
                self.press("enter");
            }
        }
    }

    fn save(&mut self, by: By) {
        match by {
            By::Mouse => self.click("save-request"),
            By::Keyboard => self.press("cmd-s"),
        }
        self.wait_until("the group is saved", |app| app.page().item.draft.is_none());
    }

    fn discard(&mut self) {
        self.click("restore-request");
        self.click("confirm-discard");
        self.wait_until("the draft is gone", |app| app.page().item.draft.is_none());
    }

    fn value(&mut self, id: &str) -> Option<String> {
        self.find(id.to_owned()).value().map(str::to_owned)
    }

    fn group(&mut self) -> Group {
        self.page().group.expect("it is a group").group
    }
}

fn with_presets(method: Option<&str>, url: Option<&str>) -> Group {
    Group {
        presets: Presets {
            method: method.map(str::to_owned),
            url: url.map(str::to_owned),
            ..Presets::default()
        },
        ..named("Orders")
    }
}

#[gpui_kit::test]
fn the_presets_of_a_collection_are_saved(cx: &mut TestAppContext) {
    for (language, by) in WAYS {
        let shop = shop_of(named("Orders"), named("Refunds"));
        let mut app = open_in(language, &shop, cx);
        app.open_group("Orders");
        app.show_tab("Presets", by);
        app.choose("preset-method", 1, by);
        app.type_in("preset-url", "https://example.com/", by);
        assert_eq!(on_disk(&shop, &orders()), named("Orders"));
        app.save(by);
        let wanted = with_presets(Some("POST"), Some("https://example.com/"));
        assert_eq!(on_disk(&shop, &orders()), wanted, "{language} {by:?}");
        assert_eq!(app.group(), wanted);
        app.close();
    }
}

#[gpui_kit::test]
fn the_first_method_and_an_empty_url_leave_nothing_in_the_file(cx: &mut TestAppContext) {
    let shop = shop_of(
        with_presets(Some("POST"), Some("/orders")),
        named("Refunds"),
    );
    let mut app = open_in("en", &shop, cx);
    app.open_group("Orders");
    let tab = app.tab_named("Presets");
    assert_eq!(app.label(tab.clone()), "Presets, filled in");
    app.show_tab("Presets", By::Mouse);
    app.choose("preset-method", 0, By::Mouse);
    app.type_in("preset-url", "", By::Mouse);
    app.save(By::Mouse);
    assert_eq!(on_disk(&shop, &orders()), named("Orders"));
    assert_eq!(app.label(tab), "Presets");
}

#[gpui_kit::test]
fn restore_brings_the_saved_presets_back(cx: &mut TestAppContext) {
    let saved = with_presets(Some("DELETE"), Some("/orders"));
    let shop = shop_of(saved.clone(), named("Refunds"));
    let mut app = open_in("en", &shop, cx);
    app.open_group("Orders");
    app.show_tab("Presets", By::Mouse);
    app.choose("preset-method", 1, By::Mouse);
    app.type_in("preset-url", "/other", By::Mouse);
    app.discard();
    assert_eq!(app.group(), saved);
    assert_eq!(app.value("preset-url").as_deref(), Some("/orders"));
    assert_eq!(on_disk(&shop, &orders()), saved);
}

fn own_proxy() -> ProxyChoice {
    ProxyChoice::Custom(ProxyServer {
        url: "http://proxy.example.com:8080".to_owned(),
        username: "ci-user".to_owned(),
        bypass: vec!["localhost".to_owned(), "127.0.0.1".to_owned()],
        ..ProxyServer::default()
    })
}

fn with_proxy(name: &str, proxy: ProxyChoice) -> Group {
    Group {
        proxy,
        ..named(name)
    }
}

impl Opened<'_> {
    fn type_a_proxy(&mut self, by: By) {
        self.type_in("config-proxy-url", "http://proxy.example.com:8080", by);
        self.type_in("config-proxy-bypass", "localhost, 127.0.0.1", by);
        self.type_in("config-proxy-username", "ci-user", by);
        self.type_in("proxy/password", "made-up-password", by);
    }
}

fn kept_password(shop: &Shop, path: &DocPath) -> Option<SecretValue> {
    let loaded = shop.workspace.documents.load(path);
    let secrets = loaded.expect("the group is there").secrets;
    secrets.get(&SecretSlot::proxy_password()).cloned()
}

#[gpui_kit::test]
fn the_proxy_of_a_collection_is_saved_and_its_password_stays_out_of_the_file(
    cx: &mut TestAppContext,
) {
    for (language, by) in WAYS {
        let shop = shop_of(named("Orders"), named("Refunds"));
        let mut app = open_in(language, &shop, cx);
        app.open_group("Orders");
        app.show_tab("Proxy", by);
        app.choose("config-proxy", 2, by);
        app.type_a_proxy(by);
        app.save(by);
        let wanted = with_proxy("Orders", own_proxy());
        assert_eq!(on_disk(&shop, &orders()), wanted, "{language} {by:?}");
        let password = SecretValue::new("made-up-password".to_owned());
        assert_eq!(kept_password(&shop, &orders()), Some(password));
        assert!(!app.says("made-up-password"));
        assert!(!format!("{:?}", app.page()).contains("made-up"));
        app.close();
    }
}

#[gpui_kit::test]
fn a_collection_that_uses_the_proxy_of_this_mac_keeps_no_proxy_in_its_file(
    cx: &mut TestAppContext,
) {
    let shop = shop_of(with_proxy("Orders", own_proxy()), named("Refunds"));
    let mut app = open_in("en", &shop, cx);
    app.open_group("Orders");
    let tab = app.tab_named("Proxy");
    assert_eq!(app.label(tab.clone()), "Proxy, filled in");
    app.show_tab("Proxy", By::Mouse);
    app.click("config-proxy");
    assert!(!app.says("Inherit"), "nothing is above a Collection");
    app.click(("choice", 0usize));
    assert!(!app.has("config-proxy-url"));
    app.choose("config-proxy", 2, By::Mouse);
    let url = "http://proxy.example.com:8080";
    assert_eq!(app.value("config-proxy-url").as_deref(), Some(url));
    app.choose("config-proxy", 0, By::Mouse);
    app.save(By::Mouse);
    assert_eq!(on_disk(&shop, &orders()), named("Orders"));
    assert_eq!(app.label(tab), "Proxy");
}

#[gpui_kit::test]
fn restore_brings_the_saved_proxy_back(cx: &mut TestAppContext) {
    let saved = with_proxy("Orders", own_proxy());
    let shop = shop_of(saved.clone(), named("Refunds"));
    let mut app = open_in("en", &shop, cx);
    app.open_group("Orders");
    app.show_tab("Proxy", By::Mouse);
    app.type_in("config-proxy-username", "someone", By::Mouse);
    app.type_in("proxy/password", "made-up-password", By::Mouse);
    app.discard();
    assert_eq!(app.group(), saved);
    let shown = app.value("config-proxy-username");
    assert_eq!(shown.as_deref(), Some("ci-user"));
    assert_eq!(kept_password(&shop, &orders()), None);
}

#[gpui_kit::test]
fn an_address_is_all_that_was_typed_and_the_key_saves_it(cx: &mut TestAppContext) {
    for (name, tab, file) in [
        ("Orders", "Proxy", orders()),
        ("Refunds", "Settings", refunds()),
    ] {
        for by in [By::Mouse, By::Keyboard] {
            let shop = shop_of(
                with_proxy("Orders", own_proxy()),
                with_proxy("Refunds", own_proxy()),
            );
            let mut app = open_in("en", &shop, cx);
            app.open_group(name);
            app.show_tab(tab, by);
            app.type_in("config-proxy-url", "http://127.0.0.1:9", by);
            app.press("cmd-s");
            let url = || {
                let proxy = on_disk(&shop, &file).proxy;
                proxy.server().map(|server| server.url.clone())
            };
            app.wait_until("the address is in the file", |_| {
                url().as_deref() == Some("http://127.0.0.1:9")
            });
            assert!(app.page().item.draft.is_none(), "{name} {by:?}");
            app.close();
        }
    }
}

#[gpui_kit::test]
fn an_address_typed_and_not_left_is_saved_with_the_collection(cx: &mut TestAppContext) {
    let shop = shop_of(with_proxy("Orders", own_proxy()), named("Refunds"));
    let mut app = open_in("en", &shop, cx);
    app.open_group("Orders");
    app.show_tab("Proxy", By::Mouse);
    app.type_in("config-proxy-username", "someone", By::Mouse);
    app.type_in("config-proxy-url", "http://127.0.0.1:9", By::Mouse);
    app.press("cmd-s");
    app.wait_until("the group is saved", |app| app.page().item.draft.is_none());
    let proxy = on_disk(&shop, &orders()).proxy;
    let url = proxy.server().map(|server| server.url.as_str());
    assert_eq!(url, Some("http://127.0.0.1:9"));
}

#[gpui_kit::test]
fn the_settings_of_a_folder_are_saved(cx: &mut TestAppContext) {
    for (language, by) in WAYS {
        let collection = with_presets(Some("PUT"), Some("/orders"));
        let shop = shop_of(collection, named("Refunds"));
        let mut app = open_in(language, &shop, cx);
        app.open_group("Refunds");
        app.show_tab("Settings", by);
        assert!(app.says("pirap/collections/orders/refunds/"));
        app.type_in("folder-name", "Returns", by);
        app.choose("folder-presets", 1, by);
        assert_eq!(app.value("preset-url").as_deref(), Some("/orders"));
        app.choose("preset-method", 1, by);
        app.type_in("preset-url", "/refunds", by);
        app.choose("config-proxy", 3, by);
        app.type_a_proxy(by);
        app.save(by);
        let wanted = Group {
            presets: Presets {
                kind: Some(RequestKind::Http),
                ..with_presets(Some("POST"), Some("/refunds")).presets
            },
            ..with_proxy("Returns", own_proxy())
        };
        assert_eq!(on_disk(&shop, &refunds()), wanted, "{language} {by:?}");
        let password = SecretValue::new("made-up-password".to_owned());
        assert_eq!(kept_password(&shop, &refunds()), Some(password));
        app.close();
    }
}

#[gpui_kit::test]
fn a_folder_that_inherits_again_keeps_nothing_of_its_own(cx: &mut TestAppContext) {
    let folder = Group {
        presets: with_presets(Some("POST"), Some("")).presets,
        ..with_proxy("Refunds", ProxyChoice::Off)
    };
    let shop = shop_of(named("Orders"), folder);
    let mut app = open_in("en", &shop, cx);
    app.open_group("Refunds");
    app.show_tab("Settings", By::Mouse);
    assert!(app.says("1 request"));
    app.choose("folder-presets", 0, By::Mouse);
    assert!(!app.has("preset-url"));
    app.choose("config-proxy", 0, By::Mouse);
    app.save(By::Mouse);
    assert_eq!(on_disk(&shop, &refunds()), named("Refunds"));
}

#[gpui_kit::test]
fn an_empty_name_is_explained_and_the_folder_keeps_its_old_one(cx: &mut TestAppContext) {
    let shop = shop_of(named("Orders"), named("Refunds"));
    let mut app = open_in("en", &shop, cx);
    app.open_group("Refunds");
    app.show_tab("Settings", By::Mouse);
    app.type_in("folder-name", "", By::Mouse);
    assert!(app.says("Type a name. Until then the folder keeps its old one"));
    assert_eq!(app.group().name, "Refunds");
    app.type_in("folder-name", "Returns", By::Mouse);
    assert!(app.says("The name in the list"));
    app.discard();
    assert_eq!(app.group().name, "Refunds");
    assert_eq!(app.value("folder-name").as_deref(), Some("Refunds"));
}

fn certificate(id: &str, host: &str, kind: CertificateKind) -> CertificateRow {
    CertificateRow {
        host: host.to_owned(),
        ..CertificateRow::new(CertificateId::parse(id).expect("a plain id"), kind)
    }
}

fn with_certificates(rows: Vec<CertificateRow>) -> Group {
    Group {
        client_certificates: rows,
        ..named("Orders")
    }
}

fn two_certificates() -> Group {
    with_certificates(vec![
        certificate("pay", "pay.example.com", CertificateKind::Pem),
        certificate("any", "*.partner.example.com", CertificateKind::Pfx),
    ])
}

fn paths_kept(shop: &Shop) -> CertificatePaths {
    let paths = shop.workspace.documents.load_certificates(&orders());
    paths.expect("the paths can be read")
}

fn pem_files() -> CertificateFiles {
    CertificateFiles::Pem {
        certificate: "/keys/pay.pem".to_owned(),
        key: "/keys/pay.key".to_owned(),
    }
}

impl Opened<'_> {
    fn answer_with(&mut self, shop: &Shop, file: &str) {
        shop.fakes.files.put(file, "x");
        self.wait_until("the File chooser is open", |app| {
            app.cx.did_prompt_for_paths()
        });
        self.cx
            .simulate_path_prompt_response(|_| Some(vec![file.into()]));
        self.settle();
    }

    fn hosts(&mut self) -> Vec<String> {
        let rows = self.group().client_certificates.into_iter();
        rows.map(|row| row.host).collect()
    }
}

#[gpui_kit::test]
fn a_certificate_is_saved_and_its_paths_and_passphrase_stay_out_of_the_file(
    cx: &mut TestAppContext,
) {
    for (language, by) in WAYS {
        let shop = shop_of(named("Orders"), named("Refunds"));
        let mut app = open_in(language, &shop, cx);
        app.open_group("Orders");
        app.show_tab("Client Certificates", by);
        app.push("certificate-add", by);
        let id = app.group().client_certificates[0].id.clone();
        assert!(app.is_focused(format!("certificate-host-{id}")));
        app.replace("pay.example.com");
        app.push(&format!("certificate-file-{id}"), by);
        app.answer_with(&shop, "/keys/pay.pem");
        app.push(&format!("certificate-key-{id}"), by);
        app.answer_with(&shop, "/keys/pay.key");
        app.type_in(&format!("certificate/{id}"), "made-up-words", by);
        app.save(by);
        let row = CertificateRow {
            host: "pay.example.com".to_owned(),
            ..CertificateRow::new(id.clone(), CertificateKind::Pem)
        };
        let wanted = with_certificates(vec![row]);
        assert_eq!(on_disk(&shop, &orders()), wanted, "{language} {by:?}");
        assert_eq!(paths_kept(&shop), [(id.clone(), pem_files())].into());
        let slot = SecretSlot::certificate_of_a_row(&id);
        let secrets = shop.workspace.documents.load(&orders());
        let secrets = secrets.expect("the Collection is there").secrets;
        assert_eq!(secrets.get(&slot), Some(&SecretValue::new("made-up-words")));
        assert!(!format!("{:?}", app.page()).contains("made-up"));
        app.wait_until("both files are found", |app| {
            !app.has("certificates-missing")
        });
        app.close();
    }
}

#[gpui_kit::test]
fn a_bar_names_the_host_whose_files_are_not_on_this_mac_until_they_are_chosen(
    cx: &mut TestAppContext,
) {
    for (language, by) in WAYS {
        let shop = shop_of(two_certificates(), named("Refunds"));
        let mut app = open_in(language, &shop, cx);
        app.open_group("Orders");
        app.show_tab("Client Certificates", by);
        app.wait_until("the files are looked up", |app| {
            app.has("certificates-missing")
        });
        let bar = app.label("certificates-missing");
        assert!(bar.contains("pay.example.com"), "{bar}");
        app.push("certificates-choose", by);
        app.answer_with(&shop, "/keys/pay.pem");
        app.answer_with(&shop, "/keys/pay.key");
        app.wait_until("the bar names the next host", |app| {
            let bar = app.label("certificates-missing");
            bar.contains("*.partner.example.com")
        });
        app.push("certificates-choose", by);
        app.answer_with(&shop, "/keys/partner.p12");
        app.wait_until("no files are missing", |app| {
            !app.has("certificates-missing")
        });
        assert!(app.says("pay.pem") && app.says("partner.p12"));
        assert!(app.page().item.draft.is_none(), "paths are not a draft");
        assert_eq!(on_disk(&shop, &orders()), two_certificates());
        app.close();
    }
}

#[gpui_kit::test]
fn certificate_rows_are_moved_switched_off_changed_and_removed(cx: &mut TestAppContext) {
    for (language, by) in WAYS {
        let shop = shop_of(two_certificates(), named("Refunds"));
        let mut app = open_in(language, &shop, cx);
        app.open_group("Orders");
        let tab = app.tab_named("Client Certificates");
        assert!(app.label(tab.clone()).contains('2'));
        app.show_tab("Client Certificates", by);
        app.push("certificate-down-pay", by);
        assert_eq!(app.hosts(), ["*.partner.example.com", "pay.example.com"]);
        app.push("certificate-up-pay", by);
        assert_eq!(app.hosts(), ["pay.example.com", "*.partner.example.com"]);
        app.push("certificate-use-pay", by);
        app.choose("certificate-kind-pay", 1, by);
        assert!(app.has("certificate-pfx-pay"));
        app.push("certificate-remove-any", by);
        app.save(by);
        let row = CertificateRow {
            enabled: false,
            ..certificate("pay", "pay.example.com", CertificateKind::Pfx)
        };
        let wanted = with_certificates(vec![row]);
        assert_eq!(on_disk(&shop, &orders()), wanted, "{language} {by:?}");
        assert!(app.label(tab).contains('1'));
        app.close();
    }
}

#[gpui_kit::test]
fn restore_brings_the_saved_certificates_back(cx: &mut TestAppContext) {
    let shop = shop_of(two_certificates(), named("Refunds"));
    let mut app = open_in("en", &shop, cx);
    app.open_group("Orders");
    app.show_tab("Client Certificates", By::Mouse);
    app.type_in("certificate-host-pay", "other.example.com", By::Mouse);
    app.push("certificate-remove-any", By::Mouse);
    app.discard();
    assert_eq!(app.group(), two_certificates());
    let host = app.value("certificate-host-pay");
    assert_eq!(host.as_deref(), Some("pay.example.com"));
    assert!(app.has("certificate-host-any"));
}

fn with_a_secret(name: &str, group: Group) -> Group {
    let name = VarName::parse(name).expect("a variable can have this name");
    Group {
        variables: vec![Variable::secret(name)],
        ..group
    }
}

fn a_shop_with_secrets() -> Shop {
    let collection = Group {
        client_certificates: two_certificates().client_certificates,
        ..with_a_secret("partner_key", with_proxy("Orders", own_proxy()))
    };
    let folder = with_a_secret("refund_pin", with_proxy("Refunds", own_proxy()));
    let shop = shop_of(collection, folder);
    shop.put_secret(&orders(), "partner_key", "made-up-partner");
    shop
}

#[gpui_kit::test]
fn every_secret_is_listed_with_its_place_and_a_missing_one_is_filled_in(cx: &mut TestAppContext) {
    for (language, by) in WAYS {
        let words = match language {
            "en" => [
                "Missing",
                "Hidden value: partner_key",
                "Refunds: Vars",
                "Passphrase for pay.example.com",
            ],
            _ => [
                "ยังไม่มีค่า",
                "ค่าถูกซ่อน: partner_key",
                "Refunds: ตัวแปร",
                "Passphrase ของ pay.example.com",
            ],
        };
        let shop = a_shop_with_secrets();
        let mut app = open_in(language, &shop, cx);
        app.open_group("Orders");
        let tab = app.tab_named("Secrets");
        assert!(app.label(tab).contains('6'));
        app.show_tab("Secrets", by);
        for text in ["partner_key", "refund_pin"].iter().chain(&words) {
            let is_shown = app.says(text) || app.labels().iter().any(|label| label == text);
            assert!(is_shown, "{language}: {text} {:?}", app.texts());
        }
        let missing = |app: &mut Opened<'_>| {
            let texts = app.texts().into_iter();
            texts.filter(|text| text == words[0]).count()
        };
        assert_eq!(missing(&mut app), 5);
        app.type_in("proxy/password", "made-up-password", by);
        app.type_in("certificate/pay", "made-up-words", by);
        assert_eq!(missing(&mut app), 3);
        app.save(by);
        let password = SecretValue::new("made-up-password");
        assert_eq!(kept_password(&shop, &orders()), Some(password));
        assert!(!format!("{:?}", on_disk(&shop, &orders())).contains("made-up"));
        assert!(!format!("{:?}", app.page()).contains("made-up"));
        assert!(!app.says("made-up"));
        app.close();
    }
}

#[gpui_kit::test]
fn a_missing_secret_of_a_folder_opens_the_tab_that_keeps_it(cx: &mut TestAppContext) {
    for (language, by) in WAYS {
        let shop = a_shop_with_secrets();
        let mut app = open_in(language, &shop, cx);
        app.open_group("Orders");
        app.show_tab("Secrets", by);
        let folder = refunds();
        app.push(&format!("enter-{folder}-proxy/password"), by);
        assert_eq!(app.page().item.path, folder, "{language} {by:?}");
        assert!(app.has("folder-name"), "the Settings tab is shown");
        app.type_in("proxy/password", "made-up-password", by);
        app.save(by);
        assert!(kept_password(&shop, &folder).is_some());
        app.close();
    }
}

#[gpui_kit::test]
fn a_missing_secret_variable_opens_the_variables_of_its_group(cx: &mut TestAppContext) {
    for (language, by) in WAYS {
        for (group, name) in [(orders(), "partner_key"), (refunds(), "refund_pin")] {
            let shop = shop_of(
                with_a_secret("partner_key", named("Orders")),
                with_a_secret("refund_pin", named("Refunds")),
            );
            let mut app = open_in(language, &shop, cx);
            app.open_group("Orders");
            app.show_tab("Secrets", by);
            let id = VarName::parse(name).expect("a variable can have this name");
            app.push(
                &format!("enter-{group}-{}", SecretSlot::variable(&id).as_str()),
                by,
            );
            assert_eq!(app.page().item.path, group, "{language} {by:?}");
            let vars = if language == "th" {
                "ตัวแปร"
            } else {
                "Vars"
            };
            let tab = app.tab_named(vars);
            assert_eq!(app.find(tab).selected(), Some(true), "{language} {by:?}");
            assert!(app.has(("variable-value", 0_usize)), "{language} {by:?}");
            app.click(("variable-value", 0_usize));
            app.replace("made-up-typed");
            app.press("enter");
            app.save(by);
            let kept = shop.secret_on_disk(&group, name);
            assert_eq!(kept, Some(SecretValue::new("made-up-typed")), "{language}");
            app.close();
        }
    }
}

#[gpui_kit::test]
fn restore_takes_back_a_secret_typed_in_the_list(cx: &mut TestAppContext) {
    let shop = a_shop_with_secrets();
    let mut app = open_in("en", &shop, cx);
    app.open_group("Orders");
    app.show_tab("Secrets", By::Mouse);
    app.type_in("proxy/password", "made-up-password", By::Mouse);
    app.discard();
    assert_eq!(kept_password(&shop, &orders()), None);
    assert_eq!(app.value("proxy/password").as_deref(), Some(""));
}

fn wait(app: &mut Opened<'_>, what: &str, is_so: impl Fn(&mut Opened<'_>) -> bool) {
    app.wait_until(what, |app| {
        app.settle();
        is_so(app)
    });
}

fn with_every_file<'a>(shop: &Shop, cx: &'a mut TestAppContext) -> Opened<'a> {
    let mut app = open_in("en", shop, cx);
    app.open_group("Orders");
    app.show_tab("Client Certificates", By::Mouse);
    wait(&mut app, "the files are missing", |app| {
        app.has("certificates-missing")
    });
    app.push("certificates-choose", By::Mouse);
    app.answer_with(shop, "/keys/pay.pem");
    app.answer_with(shop, "/keys/pay.key");
    wait(&mut app, "no files are missing", |app| {
        !app.has("certificates-missing")
    });
    app
}

fn one_certificate() -> Group {
    with_certificates(vec![certificate(
        "pay",
        "pay.example.com",
        CertificateKind::Pem,
    )])
}

#[gpui_kit::test]
fn a_certificate_file_that_goes_and_comes_back_is_noticed(cx: &mut TestAppContext) {
    let shop = shop_of(one_certificate(), named("Refunds"));
    let mut app = with_every_file(&shop, cx);
    shop.fakes.files.remove(Path::new("/keys/pay.pem"));
    shop.files_changed();
    wait(&mut app, "the bar is back", |app| {
        app.has("certificates-missing")
    });
    shop.fakes.files.put("/keys/pay.pem", "x");
    shop.files_changed();
    wait(&mut app, "the bar is gone", |app| {
        !app.has("certificates-missing")
    });
}

#[gpui_kit::test]
fn another_branch_looks_for_the_certificate_files_again(cx: &mut TestAppContext) {
    let shop = shop_of(one_certificate(), named("Refunds"));
    let mut app = with_every_file(&shop, cx);
    shop.fakes.files.remove(Path::new("/keys/pay.pem"));
    shop.switch_git_to("feature");
    wait(&mut app, "the bar is back", |app| {
        app.has("certificates-missing")
    });
}
