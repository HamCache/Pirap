mod common;
#[path = "collection_page/credentials.rs"]
mod credentials;
#[path = "collection_page/vars.rs"]
mod vars;

use common::requests::{document, enter, in_orders, open_requests, path, request};
use common::shop::{Shop, dev};
use common::{Opened, open, open_as_saved, thai};
use gpui_kit::test::{ElementSnapshot, TestQueryExt as _};
use gpui_kit::{Modifiers, TestAppContext};
use pirap_application::ports::DocumentStore as _;
use pirap_domain::request::{AuthKind, Request};
use pirap_domain::{
    AuthData, DocPath, Document, Group, HeaderEntry, LanguageCode, SecretSlot, SecretValue,
    Settings, Variable,
};
use pirap_ui::dev::states::variable;
use pirap_ui::shared::{Command, Menu};

const TABS: usize = 9;
const HEADERS: &str = "Headers";
const AUTH: &str = "Auth";
const SCRIPT: &str = "Script";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum By {
    Mouse,
    Keyboard,
}

fn orders() -> DocPath {
    path("collections/orders/collection.yaml")
}

fn refunds() -> DocPath {
    path("collections/orders/refunds/folder.yaml")
}

fn refund() -> DocPath {
    path("collections/orders/refunds/refund.yaml")
}

fn collection() -> Group {
    Group {
        name: "Orders".to_owned(),
        headers: vec![
            HeaderEntry::new("Accept", "application/json"),
            HeaderEntry::new("X-Tenant", "shop"),
        ],
        ..Group::default()
    }
}

fn folder() -> Group {
    Group {
        name: "Refunds".to_owned(),
        headers: vec![HeaderEntry::new("X-Reason", "refund")],
        ..Group::default()
    }
}

fn login(fields: &[(&str, &str)]) -> AuthData {
    let fields = fields.iter();
    AuthData(
        fields
            .map(|(key, value)| ((*key).to_owned(), (*value).into()))
            .collect(),
    )
}

fn shop_of(collection: Group, folder: Group) -> Shop {
    Shop::with([
        (dev(), common::shop::dev_document()),
        (orders(), Document::Collection(collection)),
        (refunds(), Document::Folder(folder)),
        (in_orders("list"), document(request("List", "GET"))),
        (refund(), document(request("Refund", "POST"))),
    ])
}

fn shop_of_two_levels() -> Shop {
    shop_of(collection(), folder())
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

    fn place_of_tab(&mut self, name: &str) -> String {
        let mut ids = (0..TABS).map(|place| format!("group-section-{place}"));
        let found = ids.find(|id| self.has(id.clone()) && self.label(id.clone()).starts_with(name));
        found.unwrap_or_else(|| panic!("there is no tab {name}: {:?}", self.labels()))
    }

    fn label_of_tab(&mut self, name: &str) -> String {
        let tab = self.place_of_tab(name);
        self.label(tab)
    }

    fn is_shown(&mut self, name: &str) -> bool {
        let tab = self.place_of_tab(name);
        self.find(tab).selected() == Some(true)
    }

    fn shown_tab(&mut self) -> String {
        let mut ids = (0..TABS).map(|place| format!("group-section-{place}"));
        let shown =
            ids.find(|id| self.has(id.clone()) && self.find(id.clone()).selected() == Some(true));
        shown.expect("one tab is shown")
    }

    fn show_tab(&mut self, name: &str, by: By) {
        if by == By::Mouse {
            let tab = self.place_of_tab(name);
            self.click(tab);
            return;
        }
        for _ in 0..TABS {
            if self.is_shown(name) {
                return;
            }
            let shown = self.shown_tab();
            self.tab_to(&shown);
            self.press("right");
        }
        panic!("the keyboard does not show tab {name}");
    }

    fn tab_to(&mut self, id: &str) {
        for _ in 0..120 {
            if self.has(id.to_owned()) && self.is_focused(id.to_owned()) {
                return;
            }
            self.press("tab");
        }
        panic!("the keyboard never reaches {id}: {:?}", self.labels());
    }

    fn type_in(&mut self, id: &'static str, text: &str, by: By) {
        match by {
            By::Mouse => self.click(id),
            By::Keyboard => self.tab_to(id),
        }
        self.replace(text);
    }

    fn choose_login(&mut self, place: usize, by: By) {
        match by {
            By::Mouse => self.pick("auth-kind", place),
            By::Keyboard => {
                self.tab_to("auth-kind");
                self.press("down");
                self.press("home");
                for _ in 0..place {
                    self.press("down");
                }
                self.press("enter");
            }
        }
    }

    fn editor(&mut self) -> ElementSnapshot {
        let elements = self.cx.update(|window, _| window.elements());
        let mut elements = elements.into_iter();
        let found = elements.find(|one| {
            let name = one.label().unwrap_or_default();
            name.starts_with("Post-response.") || name.starts_with("Post-response กด")
        });
        found.expect("the script is shown")
    }

    fn write_a_script(&mut self, text: &str, by: By) {
        match by {
            By::Mouse => {
                let place = self.editor().bounds().center();
                self.cx.simulate_click(place, Modifiers::default());
                self.settle();
            }
            By::Keyboard => {
                for _ in 0..120 {
                    if self.editor().focused() == Some(true) {
                        break;
                    }
                    self.press("tab");
                }
            }
        }
        self.write(text);
    }

    fn save(&mut self, by: By) {
        match by {
            By::Mouse => self.click("save-request"),
            By::Keyboard => self.press("cmd-s"),
        }
        self.wait_until("the group is saved", |app| app.page().item.draft.is_none());
    }

    fn open_the_card_in(&mut self, field: &'static str) {
        self.click(field);
        self.press("cmd-left");
        self.press("alt-enter");
        assert!(self.has("variable-card"), "{:?}", self.labels());
    }

    fn shows(&mut self, text: &str) -> bool {
        self.texts().iter().any(|one| one == text)
    }
}

#[gpui_kit::test]
fn a_click_on_a_collection_opens_it_and_shows_its_page(cx: &mut TestAppContext) {
    let shop = shop_of_two_levels();
    let mut app = open_requests(&shop, cx);
    app.click_row("Orders");
    assert_eq!(app.tabs(), ["Orders, preview*"]);
    assert!(app.is_shown("Overview"));
    assert_eq!(app.label_of_tab(HEADERS), "Headers 2");
    assert!(app.says("Collection"));
    assert!(app.has(("request", 1_usize)));
    assert!(!app.says("Params"));
}

fn assert_every_tab_saves(language: &str, name: &str, by: By, cx: &mut TestAppContext) {
    let shop = shop_of_two_levels();
    let (group, before, inherits) = match name {
        "Orders" => (orders(), collection(), 0),
        _ => (refunds(), folder(), 1),
    };
    let basic = (AuthKind::ALL.iter()).position(|kind| *kind == AuthKind::Basic);
    let basic = basic.expect("it is a kind") + inherits;
    let mut app = open_in(language, &shop, cx);
    app.open_group(name);
    app.show_tab(HEADERS, by);
    app.type_in("value-0", "typed", by);
    app.show_tab(AUTH, by);
    app.choose_login(basic, by);
    app.type_in("auth-username", "shop-admin", by);
    app.show_tab(SCRIPT, by);
    app.write_a_script("let one = 1;", by);
    assert_eq!(on_disk(&shop, &group), before, "nothing is saved by itself");
    app.save(by);

    let mut wanted = before;
    "typed".clone_into(&mut wanted.headers[0].value);
    wanted.auth = Some(login(&[("type", "basic"), ("username", "shop-admin")]));
    wanted.scripts.after_response = "let one = 1;".to_owned();
    assert_eq!(on_disk(&shop, &group), wanted, "{language} {name} {by:?}");
    let page = app.page().group.expect("it is a group");
    assert_eq!(page.group, wanted);
}

#[gpui_kit::test]
fn every_tab_of_a_collection_saves_by_mouse(cx: &mut TestAppContext) {
    assert_every_tab_saves("en", "Orders", By::Mouse, cx);
}

#[gpui_kit::test]
fn every_tab_of_a_collection_saves_by_keyboard(cx: &mut TestAppContext) {
    assert_every_tab_saves("en", "Orders", By::Keyboard, cx);
}

#[gpui_kit::test]
fn every_tab_of_a_folder_saves_by_mouse(cx: &mut TestAppContext) {
    assert_every_tab_saves("en", "Refunds", By::Mouse, cx);
}

#[gpui_kit::test]
fn every_tab_of_a_folder_saves_by_keyboard(cx: &mut TestAppContext) {
    assert_every_tab_saves("en", "Refunds", By::Keyboard, cx);
}

#[gpui_kit::test]
fn every_tab_of_a_collection_saves_by_mouse_in_thai(cx: &mut TestAppContext) {
    assert_every_tab_saves("th", "Orders", By::Mouse, cx);
}

#[gpui_kit::test]
fn every_tab_of_a_collection_saves_by_keyboard_in_thai(cx: &mut TestAppContext) {
    assert_every_tab_saves("th", "Orders", By::Keyboard, cx);
}

#[gpui_kit::test]
fn every_tab_of_a_folder_saves_by_mouse_in_thai(cx: &mut TestAppContext) {
    assert_every_tab_saves("th", "Refunds", By::Mouse, cx);
}

#[gpui_kit::test]
fn every_tab_of_a_folder_saves_by_keyboard_in_thai(cx: &mut TestAppContext) {
    assert_every_tab_saves("th", "Refunds", By::Keyboard, cx);
}

#[gpui_kit::test]
fn restore_brings_the_saved_collection_back(cx: &mut TestAppContext) {
    let shop = shop_of_two_levels();
    let mut app = open_requests(&shop, cx);
    app.click_row("Orders");
    assert!(!app.has("restore-request"));
    assert_eq!(app.find("save-request").disabled(), Some(true));
    app.show_tab(HEADERS, By::Mouse);
    app.type_in("value-0", "typed", By::Mouse);
    assert!(app.says("Draft, not saved"));
    assert_eq!(app.label(("tab", 0_usize)), "Orders, draft");
    app.click("restore-request");
    app.click("confirm-discard");
    assert_eq!(app.page().request.headers, collection().headers);
    assert!(!app.says("Draft, not saved"));
    assert_eq!(on_disk(&shop, &orders()), collection());
}

#[gpui_kit::test]
fn closing_a_changed_folder_asks_and_the_kept_draft_comes_back(cx: &mut TestAppContext) {
    let shop = shop_of_two_levels();
    let mut app = open_requests(&shop, cx);
    app.open_group("Refunds");
    app.type_in("value-0", "typed", By::Mouse);
    app.press("cmd-w");
    assert!(app.says("Close \"Refunds\" without saving?"));
    assert!(app.says("Keep it as a draft and reopen it from the list on the left."));
    app.click("keep-and-close");
    assert!(app.tabs().is_empty());
    app.click_row("Refunds");
    assert_eq!(app.page().request.headers[0].value, "typed");
    assert!(app.says("Draft, not saved"));

    app.press("cmd-w");
    app.click("discard-and-close");
    app.click_row("Refunds");
    assert_eq!(app.page().request.headers[0].value, "refund");
    assert_eq!(on_disk(&shop, &refunds()), folder());
}

#[gpui_kit::test]
fn a_restart_brings_the_page_and_its_draft_back(cx: &mut TestAppContext) {
    let shop = shop_of_two_levels();
    let mut app = open_requests(&shop, cx);
    app.open_group("Refunds");
    let row = app.row("Orders");
    app.click_twice(("request", row));
    app.show_tab(HEADERS, By::Mouse);
    app.type_in("value-0", "typed", By::Mouse);
    let before = app.tabs();
    app.close();

    let mut again = enter(&shop, open_as_saved(&shop.fakes, cx));
    assert_eq!(again.tabs(), before);
    assert!(before.contains(&"Orders, draft*".to_owned()), "{before:?}");
    assert_eq!(again.label_of_tab(HEADERS), "Headers 2");
    assert_eq!(again.page().request.headers[0].value, "typed");
}

#[gpui_kit::test]
fn a_click_opens_shows_and_closes_and_the_arrow_only_opens_and_closes(cx: &mut TestAppContext) {
    let shop = shop_of_two_levels();
    let mut app = open_requests(&shop, cx);
    let inside = ("request", 1_usize);
    assert_eq!(app.label(("row-arrow", 0_usize)), "Expand Orders");
    app.click_arrow("Orders");
    assert!(app.has(inside));
    assert!(app.tabs().is_empty());
    assert_eq!(app.label(("row-arrow", 0_usize)), "Collapse Orders");
    app.click_row("Orders");
    assert!(app.has(inside), "a page that was not shown is shown first");
    assert_eq!(app.tabs(), ["Orders, preview*"]);
    app.click_row("Orders");
    assert!(!app.has(inside));
    assert_eq!(app.tabs(), ["Orders, preview*"]);
    app.click_row("Orders");
    assert!(app.has(inside), "a closed group opens again");
    app.click_arrow("Orders");
    assert!(!app.has(inside));
}

#[gpui_kit::test]
fn the_keyboard_opens_a_group_and_shows_its_page(cx: &mut TestAppContext) {
    let shop = shop_of_two_levels();
    let mut app = open_requests(&shop, cx);
    let (row, inside) = (("request", 0_usize), ("request", 1_usize));
    for _ in 0..80 {
        if app.is_focused(row) {
            break;
        }
        app.press("tab");
    }
    app.press("right");
    assert!(app.has(inside));
    assert!(app.tabs().is_empty());
    app.press("left");
    assert!(!app.has(inside));
    app.press("enter");
    assert!(app.has(inside));
    assert_eq!(app.tabs(), ["Orders, preview*"]);
    app.press("enter");
    assert_eq!(app.tabs(), ["Orders*"]);
    assert!(app.has(inside), "the first press on it keeps its tab");
    app.press("enter");
    assert!(!app.has(inside));
}

#[gpui_kit::test]
fn a_double_click_keeps_the_tab_of_a_group(cx: &mut TestAppContext) {
    let shop = shop_of_two_levels();
    let mut app = open_requests(&shop, cx);
    app.click_twice(("request", 0_usize));
    assert_eq!(app.tabs(), ["Orders*"]);
    assert!(app.has(("request", 1_usize)), "it stays open");
    app.click_row("List");
    assert_eq!(app.tabs(), ["Orders", "GET List, preview*"]);
}

#[gpui_kit::test]
fn a_folder_says_which_headers_come_from_above(cx: &mut TestAppContext) {
    let shop = shop_of_two_levels();
    let mut app = open_requests(&shop, cx);
    app.open_group("Refunds");
    assert!(app.says("Folder in Orders"));
    assert!(app.says("2 more come from the Collection: Accept, X-Tenant"));
    app.click_row("Orders");
    app.show_tab(HEADERS, By::Mouse);
    assert!(!app.texts().iter().any(|text| text.contains("more come")));
}

#[gpui_kit::test]
fn a_collection_says_who_uses_its_login_and_has_nothing_to_inherit(cx: &mut TestAppContext) {
    let collection = Group {
        auth: Some(login(&[("type", "basic"), ("username", "shop-admin")])),
        ..collection()
    };
    let shop = shop_of(collection, folder());
    let mut app = open_requests(&shop, cx);
    app.click_row("Orders");
    app.show_tab(AUTH, By::Mouse);
    assert_eq!(app.label_of_tab(AUTH), "Auth, filled in");
    assert!(app.says("Requests set to \"Inherit from Orders\" use this: 2 of 2"));
    app.pick("auth-kind", 0);
    assert_eq!(app.page().request.auth, None);
    assert!(app.says("Requests that inherit from here send no credentials."));

    app.click("restore-request");
    app.click("confirm-discard");
    app.click_row("Refunds");
    app.show_tab(AUTH, By::Mouse);
    assert!(app.says("Now Basic Auth from Orders. Requests set to Inherit use this folder first"));
    app.pick("auth-kind", 1);
    let none = Some(login(&[("type", "none")]));
    assert_eq!(app.page().request.auth, none);
    app.pick("auth-kind", 0);
    assert_eq!(app.page().request.auth, None);
}

#[gpui_kit::test]
fn a_secret_of_a_folder_goes_to_its_secret_file_only(cx: &mut TestAppContext) {
    let folder = Group {
        auth: Some(login(&[("type", "basic"), ("username", "shop-admin")])),
        ..folder()
    };
    let shop = shop_of(collection(), folder.clone());
    let mut app = open_requests(&shop, cx);
    app.open_group("Refunds");
    app.show_tab(AUTH, By::Mouse);
    app.tab_to("auth-username");
    app.press("tab");
    app.write("made-up-password");
    let written = format!("{:?}", app.page());
    assert!(!written.contains("made-up-password"));
    app.save(By::Mouse);
    let loaded = shop
        .workspace
        .documents
        .load(&refunds())
        .expect("it is there");
    let slot = SecretSlot::auth_field("password");
    assert_eq!(
        loaded.secrets.get(&slot),
        Some(&SecretValue::new("made-up-password"))
    );
    assert_eq!(loaded.document, Document::Folder(folder));
}

#[gpui_kit::test]
fn the_script_tab_says_when_it_runs_and_has_no_switch(cx: &mut TestAppContext) {
    let shop = shop_of_two_levels();
    let mut app = open_requests(&shop, cx);
    for (name, order) in [
        ("Orders", "Runs before the folder and request scripts."),
        (
            "Refunds",
            "Runs after the Collection script and before the request script.",
        ),
    ] {
        app.click_row(name);
        app.show_tab(SCRIPT, By::Mouse);
        let hint = format!("{order} Write tests with pm.test in Post-response");
        assert!(app.says(&hint), "{:?}", app.texts());
        assert!(!app.has("script-run"));
    }
}

#[gpui_kit::test]
fn each_group_remembers_its_tab(cx: &mut TestAppContext) {
    let shop = shop_of_two_levels();
    let mut app = open_requests(&shop, cx);
    app.click_row("Orders");
    app.show_tab(SCRIPT, By::Mouse);
    app.click_row("Refunds");
    assert!(app.is_shown(HEADERS));
    app.show_tab(AUTH, By::Mouse);
    app.click_row("Orders");
    assert!(app.is_shown(SCRIPT));
}

#[gpui_kit::test]
fn nothing_is_sent_from_the_page_of_a_group(cx: &mut TestAppContext) {
    let shop = shop_of_two_levels();
    let mut app = open_requests(&shop, cx);
    app.click_row("Orders");
    assert!(!app.has("url"));
    assert!(!app.has("send"));
    app.press("cmd-enter");
    let page = app.page();
    assert!(!page.reply.is_sending());
    assert_eq!(
        page.reply,
        pirap_ui::screens::request::outcome::Reply::NotSent
    );
}

#[gpui_kit::test]
fn the_card_of_a_variable_opens_the_folder_that_holds_it(cx: &mut TestAppContext) {
    let folder = Group {
        variables: vec![Variable::plain(variable("host"), "http://folder.test")],
        ..folder()
    };
    let refund_request = Request {
        url: "{{host}}".to_owned(),
        ..request("Refund", "POST")
    };
    let shop = shop_of(collection(), folder);
    shop.workspace
        .documents
        .edit_outside(refund(), document(refund_request));
    let mut app = open_requests(&shop, cx);
    app.click_arrow("Orders");
    app.click_arrow("Refunds");
    app.click_row("Refund");
    app.click_arrow("Orders");
    app.open_the_card_in("url");
    app.click("variable-card-elsewhere");
    assert_eq!(app.menu(), Menu::Request);
    assert_eq!(app.page().item.path, refunds());
    assert!(app.says("Folder in Orders"));
    app.row("Refunds");
}

#[gpui_kit::test]
fn a_card_on_a_header_of_a_collection_shows_its_own_variable(cx: &mut TestAppContext) {
    let collection = Group {
        headers: vec![HeaderEntry::new("Accept", "{{kind}}")],
        variables: vec![Variable::plain(variable("kind"), "text/plain")],
        ..collection()
    };
    let shop = shop_of(collection, folder());
    let mut app = open_requests(&shop, cx);
    app.send(Command::UseEnvironment(Some(dev())));
    app.click_row("Orders");
    app.show_tab(HEADERS, By::Mouse);
    app.open_the_card_in("value-0");
    let card = app.find("variable-card-collection");
    assert_eq!(card.value(), Some("text/plain"));
    app.show_tab(AUTH, By::Mouse);
    assert!(!app.has("variable-card"), "the card closes with its tab");
}

#[gpui_kit::test]
fn the_page_is_in_thai(cx: &mut TestAppContext) {
    let shop = shop_of_two_levels();
    let mut app = open_in("th", &shop, cx);
    app.open_group("Refunds");
    app.type_in("value-0", "typed", By::Mouse);
    assert!(app.shows("โฟลเดอร์ใน Orders"));
    assert!(app.shows("ร่าง ยังไม่บันทึก"));
    assert!(app.shows("รับจาก Collection อีก 2 รายการ: Accept, X-Tenant"));
    assert_eq!(app.label(("tab", 0_usize)), "Refunds, ร่าง");
    let arrow = app.label(("row-arrow", 0_usize));
    assert!(thai(&arrow), "{arrow}");
}
