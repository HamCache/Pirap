mod common;

use common::requests::{enter, in_orders, path, request, shop_with};
use common::server::SlowServer;
use common::shop::{Shop, dev, head};
use common::{Opened, open};
use gpui_kit::TestAppContext;
use gpui_kit::test::TestWindowExt as _;
use pirap_application::ports::{Appended, DocumentStore as _, HistoryError, HistoryStore as _};
use pirap_application::testing::answer_to;
use pirap_domain::request::{Body, GraphQl, RawLanguage, Request};
use pirap_domain::{
    DocPath, Document, EntryId, Group, HeaderEntry, KeptBodies, LanguageCode, Settings,
};
use pirap_ui::screens::request::model::RequestCommand;
use pirap_ui::shared::{Command, Menu};

const LIST: &str = "http://shop.test/List";
const MADE_UP_SECRET: &str = "demo-token-not-real";
const WINDOW: &str = "history-whole-open";
const IN_THE_DETAIL: &str = "history-newtab";
const IN_THE_WINDOW: &str = "history-whole-newtab";
const GOT_IT: &str = "reopened-got-it";
const OPENED_FROM: [&str; 2] = ["Opened from History", "เปิดจากประวัติ"];

#[derive(Clone, Copy)]
enum With {
    Mouse,
    Keyboard,
}

struct Words {
    code: &'static str,
    open: &'static str,
    opening: &'static str,
    line: &'static str,
    got_it: &'static str,
}

const ENGLISH: Words = Words {
    code: "en",
    open: "Open in new tab",
    opening: "Opening the request",
    line: "Opened from History. Secrets are not kept in History, so those fields are empty. \
           Fill them in before you send.",
    got_it: "Got it",
};

const THAI: Words = Words {
    code: "th",
    open: "เปิดเป็น tab ใหม่",
    opening: "กำลังเปิดคำขอ",
    line: "เปิดจากประวัติ ค่าลับไม่ได้เก็บไว้ในประวัติ ช่องเหล่านั้นจึงว่าง ใส่ค่าก่อนส่ง",
    got_it: "เข้าใจแล้ว",
};

struct Lab<'a> {
    shop: Shop,
    server: SlowServer,
    app: Opened<'a>,
    sent_before: usize,
}

fn raw(text: impl Into<String>) -> Body {
    Body::Raw {
        language: RawLanguage::Json,
        text: text.into(),
        extra: Default::default(),
    }
}

fn with_a_secret() -> Request {
    Request {
        headers: vec![
            HeaderEntry::new("X-Made-Up", "{{api_token}}"),
            HeaderEntry::new("X-Asked", "tea"),
        ],
        body: raw(r#"{"asked":"tea","echo":"{{api_token}}"}"#),
        ..request("List", "POST")
    }
}

fn with_body(body: Body) -> Request {
    Request {
        body,
        ..request("List", "POST")
    }
}

impl<'a> Lab<'a> {
    fn sent(code: &str, request: Request, cx: &'a mut TestAppContext) -> Self {
        let server = SlowServer::default();
        let mut shop = shop_with([(in_orders("list"), request)]);
        let first = Group {
            name: "Before the others".to_owned(),
            ..Group::default()
        };
        shop.workspace.documents.edit_outside(
            path("collections/before/collection.yaml"),
            Document::Collection(first),
        );
        shop.fakes.sender = server.sender();
        server.reply(LIST, |order| Ok(answer_to(order, 200, &[], b"{}".to_vec())));
        let settings = Settings {
            language: LanguageCode::parse(code).expect("the app has this language"),
            ..Settings::default()
        };
        let app = open(&shop.fakes, settings, cx);
        app.cx.executor().allow_parking();
        let mut app = enter(&shop, app);
        app.send(Command::UseEnvironment(Some(dev())));
        app.click_row("Orders");
        app.click_row("List");
        app.click("send");
        app.settle_until("the answer", |app| {
            if app.has("approve-host") {
                shop.fakes.clock.advance_millis(1_000);
                app.click("approve-host");
            }
            app.says("200 OK")
        });
        app.click(("menu", Menu::History as usize));
        app.click(("segment", 0_usize));
        app.settle_until("the entry", |app| app.has(WINDOW));
        let sent_before = server.got().len();
        assert_eq!(sent_before, 1);
        Self {
            shop,
            server,
            app,
            sent_before,
        }
    }

    fn reopened(request: Request, cx: &'a mut TestAppContext) -> Self {
        let mut lab = Self::sent("en", request, cx);
        lab.app.click(IN_THE_DETAIL);
        lab.wait_for_the_tab();
        lab
    }

    fn reopened_when_kept_as(
        keep: impl FnOnce(KeptBodies) -> Option<KeptBodies>,
        cx: &'a mut TestAppContext,
    ) -> Self {
        let mut lab = Self::sent("en", with_a_secret(), cx);
        let history = lab.shop.workspace.history.clone();
        let mut entry = history.written().pop().expect("the send is in History");
        entry.stamp.id = EntryId::new(u128::MAX);
        entry.bodies = entry.bodies.and_then(keep);
        let appended = history.append(entry).expect("the history can be written");
        assert_eq!(appended, Appended::Written);
        lab.app.click(("menu", Menu::Request as usize));
        lab.app.click(("menu", Menu::History as usize));
        lab.app
            .settle_until("both entries", |app| app.has(("entry", 1_usize)));
        lab.app.click(("entry", 0_usize));
        lab.app.click(IN_THE_DETAIL);
        lab.wait_for_the_tab();
        lab
    }

    fn wait_for_the_tab(&mut self) {
        let is_open = |app: &mut Opened<'_>| app.menu() == Menu::Request && app.has_line();
        self.app.settle_until("the tab", is_open);
        self.app.settle();
    }

    fn path(&mut self) -> DocPath {
        let path = self.app.page().item.path;
        assert!(path.is_unsaved(), "{path}");
        path
    }

    fn draft_on_disk(&mut self) -> String {
        let path = self.path();
        let documents = self.shop.workspace.documents.clone();
        let load = || documents.load_draft(&head("main").branch, &path);
        self.app.settle_until("the draft is on disk", |_| {
            load().is_ok_and(|draft| draft.is_some())
        });
        format!("{:?}", load())
    }

    fn asserts_that_nothing_was_sent(&self) {
        assert_eq!(self.server.got().len(), self.sent_before);
    }
}

impl Opened<'_> {
    fn line(&mut self) -> String {
        let texts = self.texts();
        let is_the_line = |text: &&String| OPENED_FROM.iter().any(|from| text.starts_with(from));
        texts.iter().find(is_the_line).cloned().unwrap_or_default()
    }

    fn has_line(&mut self) -> bool {
        !self.line().is_empty()
    }

    fn act(&mut self, id: &'static str, with: With) {
        match with {
            With::Mouse => self.click(id),
            With::Keyboard => {
                let is_reached = (0..90).any(|_| {
                    let is_there = self.has(id) && self.is_focused(id);
                    if !is_there {
                        self.press("tab");
                    }
                    is_there
                });
                assert!(is_reached, "tab does not reach {id}: {:?}", self.labels());
                self.press("enter");
            }
        }
    }

    fn header(&mut self, name: &str) -> HeaderEntry {
        let headers = self.page().request.headers;
        let found = headers.iter().find(|header| header.name == name);
        found
            .unwrap_or_else(|| panic!("no {name} in {headers:?}"))
            .clone()
    }
}

fn opens_from(button: &'static str, words: &Words, with: With, cx: &mut TestAppContext) {
    let mut lab = Lab::sent(words.code, with_a_secret(), cx);
    if button == IN_THE_WINDOW {
        lab.app.act(WINDOW, with);
        lab.app.settle_until("the window", |app| app.has(button));
    }
    assert_eq!(lab.app.label(button), words.open);
    let tabs_before = lab.tabs_behind();
    lab.app.act(button, with);
    lab.wait_for_the_tab();

    assert!(!lab.app.has("modal-panel"), "the window is closed");
    assert_eq!(lab.app.tabs().len(), tabs_before + 1);
    assert_eq!(lab.app.line(), words.line);
    let request = lab.app.page().request;
    assert_eq!(
        (request.method.as_str(), request.url.as_str()),
        ("POST", LIST)
    );
    let hidden = lab.app.header("X-Made-Up");
    assert_eq!((hidden.value.as_str(), hidden.enabled), ("", false));
    let plain = lab.app.header("X-Asked");
    assert_eq!((plain.value.as_str(), plain.enabled), ("tea", true));
    assert!(lab.app.has("show-added"), "the headers are shown");

    let shown = format!("{request:?} {:?} {:?}", lab.app.texts(), lab.app.labels());
    let draft = lab.draft_on_disk();
    assert!(draft.contains("X-Made-Up"), "{draft}");
    for place in [shown, draft] {
        assert!(!place.contains(MADE_UP_SECRET) && !place.contains("***"));
    }

    assert_eq!(lab.app.label(GOT_IT), words.got_it);
    lab.app.act(GOT_IT, with);
    assert!(!lab.app.has_line());
    lab.asserts_that_nothing_was_sent();
}

impl Lab<'_> {
    fn tabs_behind(&mut self) -> usize {
        let shell = self.app.shell.clone();
        shell.read_with(self.app.cx, |shell, cx| {
            shell.request.read(cx).model.menu.tabs.len()
        })
    }
}

#[gpui_kit::test]
fn the_detail_opens_a_tab_by_mouse_in_english(cx: &mut TestAppContext) {
    opens_from(IN_THE_DETAIL, &ENGLISH, With::Mouse, cx);
}

#[gpui_kit::test]
fn the_detail_opens_a_tab_by_keyboard_in_english(cx: &mut TestAppContext) {
    opens_from(IN_THE_DETAIL, &ENGLISH, With::Keyboard, cx);
}

#[gpui_kit::test]
fn the_detail_opens_a_tab_by_mouse_in_thai(cx: &mut TestAppContext) {
    opens_from(IN_THE_DETAIL, &THAI, With::Mouse, cx);
}

#[gpui_kit::test]
fn the_detail_opens_a_tab_by_keyboard_in_thai(cx: &mut TestAppContext) {
    opens_from(IN_THE_DETAIL, &THAI, With::Keyboard, cx);
}

#[gpui_kit::test]
fn the_window_opens_a_tab_by_mouse_in_english(cx: &mut TestAppContext) {
    opens_from(IN_THE_WINDOW, &ENGLISH, With::Mouse, cx);
}

#[gpui_kit::test]
fn the_window_opens_a_tab_by_keyboard_in_english(cx: &mut TestAppContext) {
    opens_from(IN_THE_WINDOW, &ENGLISH, With::Keyboard, cx);
}

#[gpui_kit::test]
fn the_window_opens_a_tab_by_mouse_in_thai(cx: &mut TestAppContext) {
    opens_from(IN_THE_WINDOW, &THAI, With::Mouse, cx);
}

#[gpui_kit::test]
fn the_window_opens_a_tab_by_keyboard_in_thai(cx: &mut TestAppContext) {
    opens_from(IN_THE_WINDOW, &THAI, With::Keyboard, cx);
}

#[gpui_kit::test]
fn a_graphql_body_comes_back_as_graphql(cx: &mut TestAppContext) {
    let asked = GraphQl {
        query: "query Tea($size: Int) { tea(size: $size) { name } }".to_owned(),
        variables: r#"{"size":2}"#.to_owned(),
        operation: "Tea".to_owned(),
        ..GraphQl::default()
    };
    let mut lab = Lab::reopened(with_body(Body::GraphQl(asked.clone())), cx);
    let Body::GraphQl(body) = lab.app.page().request.body else {
        panic!("the body is not GraphQL");
    };
    assert_eq!(body.query, asked.query);
    assert_eq!(body.operation, asked.operation);
    let variables = body.variables.split_whitespace().collect::<String>();
    assert_eq!(variables, asked.variables);
}

#[gpui_kit::test]
fn a_cut_body_is_told_in_the_line(cx: &mut TestAppContext) {
    let cut = |mut bodies: KeptBodies| {
        let body = bodies.request.as_mut().expect("the body was kept");
        body.is_cut = true;
        Some(bodies)
    };
    let mut lab = Lab::reopened_when_kept_as(cut, cx);
    let line = lab.app.line();
    assert!(line.contains("only the first 1 MB of the body"), "{line}");
    let Body::Raw { text, .. } = lab.app.page().request.body else {
        panic!("the body is not text");
    };
    assert!(text.contains(r#""asked":"tea""#), "{text}");
}

#[gpui_kit::test]
fn a_body_that_was_not_kept_is_told_in_the_line(cx: &mut TestAppContext) {
    let mut lab = Lab::reopened_when_kept_as(|_| None, cx);
    let line = lab.app.line();
    assert!(
        line.contains("The body and the secrets are not kept"),
        "{line}"
    );
    assert_eq!(lab.app.page().request.body, Body::default());
}

#[gpui_kit::test]
fn got_it_closes_the_line_of_that_tab_only(cx: &mut TestAppContext) {
    let mut lab = Lab::reopened(with_a_secret(), cx);
    let first = lab.path();
    lab.app.click(("menu", Menu::History as usize));
    lab.app
        .settle_until("the entry", |app| app.has(IN_THE_DETAIL));
    lab.app.click(IN_THE_DETAIL);
    lab.wait_for_the_tab();
    let second = lab.path();
    assert_ne!(first, second);
    lab.app.click(GOT_IT);
    assert!(!lab.app.has_line());
    let tabs = lab.app.tabs().len();
    lab.app.click(("tab", tabs - 2));
    assert_eq!(lab.path(), first);
    assert!(lab.app.has_line(), "the other tab keeps its line");
    lab.app.click(("tab", tabs - 1));
    assert!(!lab.app.has_line(), "a closed line stays closed");
}

#[gpui_kit::test]
fn save_starts_at_the_group_of_the_old_request(cx: &mut TestAppContext) {
    let mut lab = Lab::reopened(with_a_secret(), cx);
    lab.app.click(GOT_IT);
    lab.app.click("save-request");
    let place = lab.app.find("save-where");
    let place = format!("{:?} {:?}", place.label(), place.value());
    assert!(place.contains("Orders"), "{place}");
    lab.app.write("Tea again");
    lab.app.click("save-here");
    lab.app.settle_until("the request is saved", |app| {
        !app.page().item.path.is_unsaved()
    });
    let saved = lab.app.page().item.path;
    assert_eq!(saved.enclosing_group(), Some(in_orders("collection")));
    lab.asserts_that_nothing_was_sent();
}

#[gpui_kit::test]
fn a_new_request_does_not_take_over_the_line_of_a_discarded_one(cx: &mut TestAppContext) {
    let mut lab = Lab::reopened(with_a_secret(), cx);
    let old = lab.path();
    lab.app.click("discard-request");
    lab.app.click("confirm-discard");
    lab.app
        .settle_until("the draft is gone", |app| !app.has_line());
    lab.app.send(Command::Request(RequestCommand::Create));
    assert_eq!(lab.path(), old, "the name is used again");
    assert!(!lab.app.has_line());
}

#[gpui_kit::test]
fn an_entry_that_is_slow_to_read_says_that_it_opens_and_opens_once(cx: &mut TestAppContext) {
    let mut lab = Lab::sent("en", with_a_secret(), cx);
    let before = lab.tabs_behind();
    for _ in 0..2 {
        lab.app.cx.update(|window, cx| {
            window.click(IN_THE_DETAIL, cx);
            window.render_frame(cx);
        });
    }
    assert_eq!(lab.app.label(IN_THE_DETAIL), ENGLISH.opening);
    lab.app.settle();
    lab.wait_for_the_tab();
    assert_eq!(lab.tabs_behind(), before + 1);
    lab.app.click(("menu", Menu::History as usize));
    lab.app
        .settle_until("the entry", |app| app.has(IN_THE_DETAIL));
    assert_eq!(lab.app.label(IN_THE_DETAIL), ENGLISH.open);
}

fn says_that_it_cannot_open(button: &'static str, cx: &mut TestAppContext) {
    let mut lab = Lab::sent("en", with_a_secret(), cx);
    if button == IN_THE_WINDOW {
        lab.app.click(WINDOW);
    }
    let before = lab.tabs_behind();
    let history = lab.shop.workspace.history.clone();
    history.refuse_reads(Some(HistoryError::Permission("pirap/history".into())));
    lab.app.click(button);
    lab.app.settle_until("the trouble", |app| {
        let texts = app.texts();
        texts
            .iter()
            .any(|text| text.starts_with("Can't open this entry"))
    });
    assert_eq!(lab.app.menu(), Menu::History);
    assert_eq!(lab.tabs_behind(), before);
    history.refuse_reads(None);
    lab.app.click(button);
    lab.wait_for_the_tab();
}

#[gpui_kit::test]
fn the_detail_says_when_an_entry_cannot_be_read_and_tries_again(cx: &mut TestAppContext) {
    says_that_it_cannot_open(IN_THE_DETAIL, cx);
}

#[gpui_kit::test]
fn the_window_says_when_an_entry_cannot_be_read_and_tries_again(cx: &mut TestAppContext) {
    says_that_it_cannot_open(IN_THE_WINDOW, cx);
}
