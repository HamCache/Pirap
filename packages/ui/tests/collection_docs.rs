mod common;

use std::io::{Read as _, Write as _};
use std::net::{TcpListener, TcpStream};
use std::pin::Pin;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, channel};
use std::time::Duration;

use common::requests::{document, enter, in_orders, open_requests, path, request};
use common::shop::{Shop, dev, dev_document, staging, values};
use common::{Opened, open};
use gpui_kit::http_client::http::HeaderValue;
use gpui_kit::http_client::{AsyncBody, HttpClient, Request, Response, Url};
use gpui_kit::{Modifiers, TestAppContext, point, px, size};
use pirap_application::ports::DocumentStore as _;
use pirap_domain::{DocPath, Document, Group, LanguageCode, Settings, Variable};
use pirap_ui::dev::states::variable;
use pirap_ui::screens::request::model::RequestCommand;
use pirap_ui::shared::{Command, Menu};

const TABS: usize = 9;
const FAR_ENOUGH: usize = 120;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum By {
    Mouse,
    Keyboard,
}

struct Straight;

impl HttpClient for Straight {
    fn user_agent(&self) -> Option<&HeaderValue> {
        None
    }

    fn proxy(&self) -> Option<&Url> {
        None
    }

    fn send(
        &self,
        request: Request<AsyncBody>,
    ) -> Pin<Box<dyn Future<Output = gpui_kit::Result<Response<AsyncBody>>> + Send>> {
        let uri = request.uri().clone();
        Box::pin(async move {
            let place = uri.authority().expect("a place to ask").to_string();
            let mut stream = TcpStream::connect(place)?;
            write!(stream, "GET {} HTTP/1.1\r\n\r\n", uri.path())?;
            Ok(Response::builder().status(404).body(AsyncBody::empty())?)
        })
    }
}

struct PictureServer {
    place: String,
    asked: Receiver<String>,
}

impl PictureServer {
    fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("a free port");
        let place = listener.local_addr().expect("an address").to_string();
        let (tell, asked) = channel();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let mut text = String::new();
                if let Ok(mut stream) = stream {
                    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
                    let _ = stream.read_to_string(&mut text);
                }
                if tell.send(text).is_err() {
                    return;
                }
            }
        });
        Self { place, asked }
    }

    fn first_visit(&self) -> String {
        let _ = TcpStream::connect(&self.place).and_then(|mut stream| write!(stream, "the end"));
        let visit = self.asked.recv_timeout(Duration::from_secs(10));
        visit.expect("the last visit comes through")
    }
}

fn orders() -> DocPath {
    path("collections/orders/collection.yaml")
}

fn refunds() -> DocPath {
    path("collections/orders/refunds/folder.yaml")
}

fn group(name: &str) -> Group {
    Group {
        name: name.to_owned(),
        ..Group::default()
    }
}

fn documented(name: &str, docs: &str) -> Group {
    Group {
        docs: docs.to_owned(),
        ..group(name)
    }
}

fn shop_of(collection: Group, folder: Group) -> Shop {
    Shop::with([
        (dev(), dev_document()),
        (staging(), values(&[("host", "http://staging.test")])),
        (orders(), Document::Collection(collection)),
        (refunds(), Document::Folder(folder)),
        (in_orders("list"), document(request("List", "GET"))),
        (
            path("collections/orders/refunds/refund.yaml"),
            document(request("Refund", "POST")),
        ),
    ])
}

fn plain_shop() -> Shop {
    shop_of(group("Orders"), group("Refunds"))
}

fn versioned_shop() -> Shop {
    let collection = Group {
        version: "1.4.0".to_owned(),
        ..group("Orders")
    };
    shop_of(collection, group("Refunds"))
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

    fn tab_names(&mut self) -> Vec<String> {
        let mut names = Vec::new();
        for place in 0..TABS {
            let id = format!("group-section-{place}");
            if self.has(id.clone()) {
                names.push(self.label(id));
            }
        }
        names
    }

    fn show_tab(&mut self, name: &str, by: By) {
        let names = self.tab_names();
        let wanted = names.iter().position(|one| one.starts_with(name));
        let wanted = wanted.unwrap_or_else(|| panic!("there is no tab {name}: {names:?}"));
        if by == By::Mouse {
            return self.click(format!("group-section-{wanted}"));
        }
        self.tab_to("group-section-0");
        for _ in 0..wanted {
            self.press("right");
        }
        let tab = self.find(format!("group-section-{wanted}"));
        assert_eq!(tab.selected(), Some(true), "{name}");
    }

    fn tab_to(&mut self, id: &'static str) {
        for _ in 0..FAR_ENOUGH {
            if self.has(id) && self.is_focused(id) {
                return;
            }
            self.press("tab");
        }
        panic!("the keyboard never reaches {id}: {:?}", self.labels());
    }

    fn use_it(&mut self, id: &'static str, by: By) {
        match by {
            By::Mouse => self.click(id),
            By::Keyboard => {
                self.tab_to(id);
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

    fn finish_writing(&mut self, by: By) {
        if by == By::Keyboard {
            self.press("escape");
        }
        self.use_it("docs-editor-done", by);
    }

    fn shown(&mut self) -> Vec<String> {
        let texts = self.texts().into_iter();
        texts.map(|text| text.replace('\u{200b}', "")).collect()
    }

    fn shows(&mut self, text: &str) -> bool {
        self.shown().iter().any(|one| one == text)
    }

    fn assert_shows(&mut self, wanted: &[&str]) {
        let shown = self.shown();
        for text in wanted {
            assert!(
                shown.iter().any(|one| one == text),
                "{text} is not in {shown:?}"
            );
        }
    }

    fn click_words(&mut self, words: &str) {
        let place = self.cx.update(|window, _| {
            let shown = gpui_kit::base::test_support::texts(window);
            let found = shown
                .iter()
                .find(|text| text.text().replace('\u{200b}', "") == words);
            found.map(|text| text.bounds())
        });
        let bounds = place.unwrap_or_else(|| panic!("{words} is shown"));
        let place = point(bounds.left() + px(4.), bounds.center().y);
        self.cx.simulate_click(place, Modifiers::default());
        self.settle();
    }
}

#[gpui_kit::test]
fn a_collection_opens_on_its_facts(cx: &mut TestAppContext) {
    let collection = Group {
        version: "1.4.0".to_owned(),
        variables: vec![
            Variable::plain(variable("host"), "http://shop.test"),
            Variable::plain(variable("tenant"), "shop"),
        ],
        ..documented("Orders", "# Orders API")
    };
    let shop = shop_of(collection, group("Refunds"));
    let mut app = open_requests(&shop, cx);
    app.open_group("Orders");
    assert_eq!(app.tab_names()[0], "Overview");
    assert_eq!(app.find("group-section-0").selected(), Some(true));
    app.assert_shows(&[
        "Location",
        "pirap/collections/orders/",
        "Show in Finder",
        "Version",
        "1.4.0",
        "Change",
        "2 shared",
        "2 Vars in this Collection",
        "2 requests, 1 folder",
        "Documentation",
        "Orders API",
    ]);
}

#[gpui_kit::test]
fn the_facts_are_in_thai(cx: &mut TestAppContext) {
    let shop = versioned_shop();
    let mut app = open_in("th", &shop, cx);
    app.open_group("Orders");
    app.assert_shows(&[
        "ที่อยู่",
        "pirap/collections/orders/",
        "แสดงใน Finder",
        "เวอร์ชัน",
        "1.4.0",
        "เปลี่ยน",
        "2 ชุดส่วนกลาง",
        "ยังไม่มี Vars ของ Collection นี้",
        "2 รายการ, 1 โฟลเดอร์",
        "ยังไม่มีเอกสาร",
        "เริ่มจากแม่แบบ",
        "เขียนเอง",
    ]);
}

#[gpui_kit::test]
fn an_empty_collection_says_what_it_does_not_have(cx: &mut TestAppContext) {
    let shop = Shop::with([
        (dev(), dev_document()),
        (orders(), Document::Collection(group("Orders"))),
    ]);
    let mut app = open_requests(&shop, cx);
    app.open_group("Orders");
    app.assert_shows(&[
        "Not set",
        "Set",
        "1 shared",
        "No Vars in this Collection",
        "No requests yet",
        "No documentation yet",
    ]);
    assert!(!app.has("docs-edit"));
}

fn assert_the_version_changes(language: &str, by: By, cx: &mut TestAppContext) {
    let shop = plain_shop();
    let mut app = open_in(language, &shop, cx);
    app.open_group("Orders");
    app.use_it("group-version-change", by);
    assert!(app.is_focused("group-version"));
    app.write(" 2.0.0 ");
    app.press("enter");
    assert!(!app.has("group-version"));
    assert!(app.is_focused("group-version-change"));
    assert!(app.shows("2.0.0"));
    assert_eq!(on_disk(&shop, &orders()), group("Orders"));
    app.save(by);
    assert_eq!(on_disk(&shop, &orders()).version, "2.0.0");

    app.use_it("group-version-change", by);
    app.press("cmd-a");
    app.press("backspace");
    app.press("enter");
    app.save(by);
    assert_eq!(on_disk(&shop, &orders()), group("Orders"));
}

#[gpui_kit::test]
fn the_version_changes_by_mouse(cx: &mut TestAppContext) {
    assert_the_version_changes("en", By::Mouse, cx);
}

#[gpui_kit::test]
fn the_version_changes_by_keyboard(cx: &mut TestAppContext) {
    assert_the_version_changes("en", By::Keyboard, cx);
}

#[gpui_kit::test]
fn the_version_changes_by_mouse_in_thai(cx: &mut TestAppContext) {
    assert_the_version_changes("th", By::Mouse, cx);
}

#[gpui_kit::test]
fn the_version_changes_by_keyboard_in_thai(cx: &mut TestAppContext) {
    assert_the_version_changes("th", By::Keyboard, cx);
}

#[gpui_kit::test]
fn escape_brings_the_version_back(cx: &mut TestAppContext) {
    let shop = versioned_shop();
    let mut app = open_requests(&shop, cx);
    app.open_group("Orders");
    app.click("group-version-change");
    app.replace("9");
    assert_eq!(app.page().group.expect("a group").group.version, "9");
    app.press("escape");
    assert!(!app.has("group-version"));
    assert!(app.is_focused("group-version-change"));
    assert!(app.shows("1.4.0"));
    assert!(app.page().item.draft.is_none());
}

#[gpui_kit::test]
fn nothing_moves_when_the_version_is_typed(cx: &mut TestAppContext) {
    let shop = versioned_shop();
    let mut app = open_requests(&shop, cx);
    app.open_group("Orders");
    let before = app.find("group-environments").bounds();
    app.click("group-version-change");
    assert_eq!(app.find("group-environments").bounds(), before);
}

#[gpui_kit::test]
fn the_shared_environments_lead_to_their_menu(cx: &mut TestAppContext) {
    for by in [By::Mouse, By::Keyboard] {
        let shop = plain_shop();
        let mut app = open_requests(&shop, cx);
        app.open_group("Orders");
        app.use_it("group-environments", by);
        assert_eq!(app.menu(), Menu::Environment, "{by:?}");
        app.close();
    }
}

#[gpui_kit::test]
fn the_link_under_the_location_asks_finder_for_the_folder(cx: &mut TestAppContext) {
    for by in [By::Mouse, By::Keyboard] {
        let mut app = open(&common::Fakes::default(), Settings::default(), cx);
        app.show("group-overview");
        let sent = app.sent();
        app.use_it("group-show-in-finder", by);
        let wanted = RequestCommand::ShowInFinder(orders());
        assert_eq!(sent.take(), [Command::Request(wanted)], "{by:?}");
        app.close();
    }
}

fn assert_the_template_waits_for_save(language: &str, part: &str, by: By, cx: &mut TestAppContext) {
    let shop = plain_shop();
    let mut app = open_in(language, &shop, cx);
    app.open_group("Orders");
    app.use_it("docs-template", by);
    assert!(app.has("docs-editor-done"));
    let docs = app.page().request.docs;
    assert!(docs.starts_with("# Orders\n"), "{docs}");
    assert!(docs.contains(part), "{docs}");
    assert!(!docs.contains('\u{200b}'), "{docs:?}");
    assert_eq!(on_disk(&shop, &orders()), group("Orders"));
    app.save(by);
    assert_eq!(on_disk(&shop, &orders()), documented("Orders", &docs));
}

#[gpui_kit::test]
fn the_template_is_not_written_before_save_by_mouse(cx: &mut TestAppContext) {
    assert_the_template_waits_for_save("en", "## Before you start", By::Mouse, cx);
}

#[gpui_kit::test]
fn the_template_is_not_written_before_save_by_keyboard(cx: &mut TestAppContext) {
    assert_the_template_waits_for_save("en", "## Rules", By::Keyboard, cx);
}

#[gpui_kit::test]
fn the_template_is_in_thai(cx: &mut TestAppContext) {
    for by in [By::Mouse, By::Keyboard] {
        assert_the_template_waits_for_save("th", "## ก่อนเริ่มใช้", by, cx);
    }
}

fn assert_docs_are_written_read_and_saved(
    language: &str,
    name: &str,
    by: By,
    cx: &mut TestAppContext,
) {
    let (place, tab) = match name {
        "Orders" => (
            orders(),
            if language == "th" {
                "ภาพรวม"
            } else {
                "Overview"
            },
        ),
        _ => (refunds(), "Docs"),
    };
    let shop = plain_shop();
    let mut app = open_in(language, &shop, cx);
    app.open_group(name);
    app.show_tab(tab, by);
    app.use_it("docs-start", by);
    app.write("# How to start");
    assert_eq!(on_disk(&shop, &place), group(name));
    app.save(by);
    assert_eq!(on_disk(&shop, &place), documented(name, "# How to start"));

    app.finish_writing(by);
    assert!(app.shows("How to start"), "{:?}", app.shown());
    assert!(!app.has("docs-editor-done"));
    app.use_it("docs-edit", by);
    app.replace("New words");
    app.save(by);
    assert_eq!(on_disk(&shop, &place), documented(name, "New words"));
}

#[gpui_kit::test]
fn the_docs_of_a_collection_by_mouse(cx: &mut TestAppContext) {
    assert_docs_are_written_read_and_saved("en", "Orders", By::Mouse, cx);
}

#[gpui_kit::test]
fn the_docs_of_a_collection_by_keyboard(cx: &mut TestAppContext) {
    assert_docs_are_written_read_and_saved("en", "Orders", By::Keyboard, cx);
}

#[gpui_kit::test]
fn the_docs_of_a_folder_by_mouse(cx: &mut TestAppContext) {
    assert_docs_are_written_read_and_saved("en", "Refunds", By::Mouse, cx);
}

#[gpui_kit::test]
fn the_docs_of_a_folder_by_keyboard(cx: &mut TestAppContext) {
    assert_docs_are_written_read_and_saved("en", "Refunds", By::Keyboard, cx);
}

#[gpui_kit::test]
fn the_docs_of_a_collection_in_thai(cx: &mut TestAppContext) {
    for by in [By::Mouse, By::Keyboard] {
        assert_docs_are_written_read_and_saved("th", "Orders", by, cx);
    }
}

#[gpui_kit::test]
fn the_docs_of_a_folder_in_thai(cx: &mut TestAppContext) {
    for by in [By::Mouse, By::Keyboard] {
        assert_docs_are_written_read_and_saved("th", "Refunds", by, cx);
    }
}

#[gpui_kit::test]
fn the_editor_takes_the_place_of_the_facts(cx: &mut TestAppContext) {
    let shop = shop_of(documented("Orders", "Words"), group("Refunds"));
    let mut app = open_requests(&shop, cx);
    app.open_group("Orders");
    app.click("docs-edit");
    assert!(!app.has("group-version-change"));
    app.click("docs-editor-done");
    assert!(app.has("group-version-change"));
}

#[gpui_kit::test]
fn a_picture_in_the_docs_asks_its_server_for_nothing(cx: &mut TestAppContext) {
    for name in ["Orders", "Refunds"] {
        let server = PictureServer::start();
        let docs = format!("# Map\n\n![Map](http://{}/map.png)", server.place);
        let shop = shop_of(documented("Orders", &docs), documented("Refunds", &docs));
        cx.update(|cx| cx.set_http_client(Arc::new(Straight)));
        let mut app = open_requests(&shop, cx);
        app.open_group(name);
        if name == "Refunds" {
            app.show_tab("Docs", By::Mouse);
        }
        assert!(app.shows("Map"), "{:?}", app.shown());
        app.click("docs-edit");
        for panes in [1_usize, 2] {
            app.click(("switch", panes));
            app.settle();
        }
        assert_eq!(server.first_visit(), "the end", "{name}");
        app.close();
    }
}

#[gpui_kit::test]
fn a_link_in_the_docs_opens_in_the_browser(cx: &mut TestAppContext) {
    let docs = "[the guide](https://docs.example.test/orders)";
    let shop = shop_of(documented("Orders", docs), group("Refunds"));
    let mut app = open_requests(&shop, cx);
    app.open_group("Orders");
    app.click_words("the guide");
    let opened = shop.fakes.browser.opened();
    assert_eq!(opened, ["https://docs.example.test/orders"]);
}

#[gpui_kit::test]
fn the_smallest_window_keeps_the_facts_beside_the_docs(cx: &mut TestAppContext) {
    let shop = versioned_shop();
    let mut app = open_requests(&shop, cx);
    app.cx.simulate_resize(size(px(900.), px(624.)));
    app.settle();
    app.open_group("Orders");
    let change = app.find("group-version-change").bounds();
    let start = app.find("docs-start").bounds();
    let template = app.find("docs-template").bounds();
    assert!(change.right() < template.left().min(start.left()));
    assert!(template.right().max(start.right()) <= px(900.));
    assert!(start.bottom() <= px(624.));
}

#[gpui_kit::test]
fn a_credential_in_the_docs_leads_back_to_its_line(cx: &mut TestAppContext) {
    for name in ["Orders", "Refunds"] {
        let docs = "# Login\n\npassword = \"made-up-0f1e2d3c4b5a69788796\"";
        let shop = plain_shop();
        let mut app = open_requests(&shop, cx);
        app.open_group(name);
        app.change(pirap_ui::screens::request::model::RequestChange::Docs(
            docs.to_owned(),
        ));
        app.show_tab("Headers", By::Mouse);
        app.press("cmd-s");
        app.click_words("Go to line 3");
        app.write("here ");
        let typed = app.page().request.docs;
        assert!(typed.contains("\nhere password"), "{name}: {typed}");
        app.close();
    }
}
