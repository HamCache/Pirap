mod common;

use common::requests::{enter, in_orders, request, shop_with};
use common::server::SlowServer;
use common::shop::{Shop, dev};
use common::{Opened, open};
use gpui_kit::TestAppContext;
use gpui_kit::base::test_support::texts;
use gpui_kit::test::TestQueryExt as _;
use pirap_application::ports::{Appended, HistoryError, HistoryStore as _};
use pirap_application::testing::answer_to;
use pirap_domain::request::{Body, FormRow, FormValue, RawLanguage, Request};
use pirap_domain::{EntryId, HeaderEntry, KeptContent, KeptRow, LanguageCode, Redactor, Settings};
use pirap_ui::shared::{Command, Menu};

const LIST: &str = "http://shop.test/List";
const ANSWER: &str = r#"{"first":"seed","second":"seed"}"#;
const PRETTY: &str = "{\n  \"first\": \"seed\",\n  \"second\": \"seed\"\n}";
const ASKED: &str = r#"{"asked":"tea"}"#;
const PRETTY_ASKED: &str = "{\n  \"asked\": \"tea\"\n}";
const OPEN: &str = "history-whole-open";
const CLOSE: &str = "history-whole-close";
const CUT: &str = "Cut at 1 MB History keeps only the first part of a body. The whole was 4.2 MB.";
const MADE_UP_SECRET: &str = "demo-token-not-real";

#[derive(Clone, Copy)]
enum With {
    Mouse,
    Keyboard,
}

struct Words {
    code: &'static str,
    open: &'static str,
    parts: [&'static str; 4],
    close: &'static str,
    secrets: &'static str,
}

const ENGLISH: Words = Words {
    code: "en",
    open: "View full request and response",
    parts: [
        "Answer body",
        "Answer headers 1",
        "Request body",
        "Request headers",
    ],
    close: "Close the window",
    secrets: "Secrets always show as ***",
};

const THAI: Words = Words {
    code: "th",
    open: "ดูคำขอและคำตอบเต็ม",
    parts: [
        "Body ของคำตอบ",
        "Headers ของคำตอบ 1",
        "Body ของคำขอ",
        "Headers ของคำขอ",
    ],
    close: "ปิดหน้าต่าง",
    secrets: "ค่าลับแสดงเป็น *** เสมอ",
};

fn raw(text: &str) -> Body {
    Body::Raw {
        language: RawLanguage::Json,
        text: text.to_owned(),
        extra: Default::default(),
    }
}

fn asking(body: Body) -> Request {
    Request {
        body,
        ..request("List", "POST")
    }
}

fn shop_serving(request: Request, content_type: &str, answer: impl Into<Vec<u8>>) -> Shop {
    let server = SlowServer::default();
    let mut shop = shop_with([(in_orders("list"), request)]);
    shop.fakes.sender = server.sender();
    let (content_type, answer) = (content_type.to_owned(), answer.into());
    server.reply(LIST, move |order| {
        let headers = [("content-type", content_type.as_str())];
        Ok(answer_to(order, 200, &headers, answer.clone()))
    });
    shop
}

fn json_shop() -> Shop {
    let mut asked = asking(raw(ASKED));
    asked.headers = vec![HeaderEntry::new("X-Asked", "tea")];
    shop_serving(asked, "application/json", ANSWER)
}

fn open_in<'a>(code: &str, shop: &Shop, cx: &'a mut TestAppContext) -> Opened<'a> {
    let settings = Settings {
        language: LanguageCode::parse(code).expect("the app has this language"),
        ..Settings::default()
    };
    let app = open(&shop.fakes, settings, cx);
    app.cx.executor().allow_parking();
    enter(shop, app)
}

fn sent<'a>(code: &str, shop: &Shop, cx: &'a mut TestAppContext) -> Opened<'a> {
    let mut app = open_in(code, shop, cx);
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
    app.settle_until("the entry", |app| app.has(OPEN));
    app
}

fn opened<'a>(shop: &Shop, cx: &'a mut TestAppContext) -> Opened<'a> {
    let mut app = sent("en", shop, cx);
    app.click(OPEN);
    app.settle_until("the window", |app| app.has("modal-panel"));
    app.settle();
    app
}

impl Opened<'_> {
    fn tab_to(&mut self, id: &'static str) {
        for _ in 0..60 {
            if self.has(id) && self.is_focused(id) {
                return;
            }
            self.press("tab");
        }
        panic!("tab does not reach {id}: {:?}", self.labels());
    }

    fn act(&mut self, id: &'static str, with: With) {
        match with {
            With::Mouse => self.click(id),
            With::Keyboard => {
                self.tab_to(id);
                self.press("enter");
            }
        }
    }

    fn part(&mut self, name: &str) {
        let elements = self.cx.update(|window, _| window.elements());
        let part = elements
            .iter()
            .find(|one| one.label().is_some_and(|label| label.starts_with(name)))
            .unwrap_or_else(|| panic!("no {name}"));
        let place = part.bounds().center();
        self.cx
            .simulate_click(place, gpui_kit::Modifiers::default());
        self.settle();
    }

    fn code(&mut self) -> String {
        let elements = self.cx.update(|window, _| window.elements());
        let body = elements
            .iter()
            .filter(|one| one.label().is_some_and(|label| label.starts_with("Body")))
            .find_map(|one| one.value().map(ToOwned::to_owned));
        body.unwrap_or_else(|| panic!("no body in {:?}", self.labels()))
    }

    fn everything(&mut self) -> String {
        format!("{:?} {:?}", self.texts(), self.labels())
    }
}

fn goes_through_the_window(words: &Words, with: With, cx: &mut TestAppContext) {
    let shop = json_shop();
    let mut app = sent(words.code, &shop, cx);
    assert_eq!(app.label(OPEN), words.open);
    app.act(OPEN, with);
    app.settle_until("the body", |app| app.has("answer-copy"));
    assert!(app.is_focused(CLOSE));
    assert_eq!(app.label(CLOSE), words.close);
    assert!(app.says(words.secrets), "{:?}", app.texts());
    assert!(app.says(LIST));
    assert!(app.says("200"));
    for part in words.parts {
        let labels = app.labels();
        assert!(
            labels.iter().any(|label| label.starts_with(part)),
            "{part}: {labels:?}"
        );
    }
    assert!(!app.has("answer-save"), "History has no save dialog");
    assert_eq!(app.code(), PRETTY);

    app.act("answer-find", with);
    assert!(app.is_focused("answer-body-query"));
    app.write("seed");
    assert!(app.everything().contains("1 "), "{:?}", app.texts());
    app.press("escape");
    assert!(app.has("modal-panel"), "escape only closes the search");

    app.act("answer-copy", with);
    assert_eq!(app.clipboard().as_deref(), Some(PRETTY));

    app.act(CLOSE, with);
    assert!(!app.has("modal-panel"));
    assert!(app.is_focused(OPEN), "the focus goes back to the button");
}

#[gpui_kit::test]
fn the_window_works_by_mouse_in_english(cx: &mut TestAppContext) {
    goes_through_the_window(&ENGLISH, With::Mouse, cx);
}

#[gpui_kit::test]
fn the_window_works_by_keyboard_in_english(cx: &mut TestAppContext) {
    goes_through_the_window(&ENGLISH, With::Keyboard, cx);
}

#[gpui_kit::test]
fn the_window_works_by_mouse_in_thai(cx: &mut TestAppContext) {
    goes_through_the_window(&THAI, With::Mouse, cx);
}

#[gpui_kit::test]
fn the_window_works_by_keyboard_in_thai(cx: &mut TestAppContext) {
    goes_through_the_window(&THAI, With::Keyboard, cx);
}

#[gpui_kit::test]
fn each_part_shows_its_own_side(cx: &mut TestAppContext) {
    let mut app = opened(&json_shop(), cx);
    app.part("Answer headers");
    assert!(app.says("content-type"), "{:?}", app.texts());
    assert!(!app.has("answer-copy"));
    app.part("Request body");
    assert_eq!(app.code(), PRETTY_ASKED);
    app.act("answer-copy", With::Mouse);
    assert_eq!(app.clipboard().as_deref(), Some(PRETTY_ASKED));
    app.part("Request headers");
    assert!(app.says("X-Asked"), "{:?}", app.texts());
    app.part("Answer body");
    assert_eq!(app.code(), PRETTY);
}

#[gpui_kit::test]
fn a_search_finds_each_place(cx: &mut TestAppContext) {
    let mut app = opened(&json_shop(), cx);
    app.click("answer-find");
    app.write("seed");
    assert!(app.says("1 of 2"), "{:?}", app.texts());
    app.press("enter");
    assert!(app.says("2 of 2"), "{:?}", app.texts());
}

#[gpui_kit::test]
fn a_secret_stays_hidden_in_every_part(cx: &mut TestAppContext) {
    let mut asked = asking(raw(r#"{"echo":"{{api_token}}"}"#));
    asked.headers = vec![HeaderEntry::new("X-Made-Up", "{{api_token}}")];
    let answer = format!(r#"{{"echo":"{MADE_UP_SECRET}"}}"#);
    let shop = shop_serving(asked, "application/json", answer);
    let mut app = opened(&shop, cx);
    for part in [
        "Answer body",
        "Answer headers",
        "Request body",
        "Request headers",
    ] {
        app.part(part);
        let shown = app.everything();
        assert!(!shown.contains(MADE_UP_SECRET), "{part}");
        if part.ends_with("body") {
            let code = app.code();
            assert!(code.contains("***"), "{part}: {code}");
            assert!(!code.contains(MADE_UP_SECRET), "{part}");
        }
    }
    assert!(app.says("X-Made-Up"), "{:?}", app.texts());
}

fn form_row(name: impl Into<String>, value: &str) -> FormRow {
    FormRow {
        name: name.into(),
        value: FormValue::Value(value.to_owned()),
        content_type: String::new(),
        enabled: true,
        description: String::new(),
        extra: Default::default(),
    }
}

fn form(rows: Vec<FormRow>) -> Body {
    Body::FormData {
        rows,
        extra: Default::default(),
    }
}

fn keep_a_form_of(count: usize, shop: &Shop) {
    let history = &shop.workspace.history;
    let mut entry = history.written().pop().expect("the send is in History");
    entry.stamp.id = EntryId::new(u128::MAX);
    let request = entry.bodies.as_mut().and_then(|kept| kept.request.as_mut());
    let Some(KeptContent::FormData { rows }) = request.map(|kept| &mut kept.content) else {
        panic!("the form is in History");
    };
    let hiding = Redactor::new([]);
    let named = |row: usize| KeptRow {
        name: hiding.redact(&format!("field-{row}")),
        ..rows[0].clone()
    };
    *rows = (0..count).map(named).collect();
    let appended = history.append(entry).expect("the history can be written");
    assert_eq!(appended, Appended::Written);
}

fn rows_drawn(app: &mut Opened<'_>) -> Vec<String> {
    let drawn = app.cx.update(|window, _| texts(window));
    let drawn = drawn.iter().map(|text| text.text().to_owned());
    drawn.filter(|text| text.starts_with("field-")).collect()
}

#[gpui_kit::test]
fn a_form_shows_its_rows(cx: &mut TestAppContext) {
    let asked = asking(form(vec![form_row("size", "large")]));
    let shop = shop_serving(asked, "text/plain", "done");
    let mut app = opened(&shop, cx);
    assert_eq!(app.code(), "done");
    app.part("Request body");
    assert!(app.says("size"), "{:?}", app.texts());
    assert!(app.says("large"), "{:?}", app.texts());
}

#[gpui_kit::test]
fn only_the_form_rows_in_view_are_drawn(cx: &mut TestAppContext) {
    let asked = asking(form(vec![form_row("size", "large")]));
    let shop = shop_serving(asked, "text/plain", "done");
    let mut app = sent("en", &shop, cx);
    keep_a_form_of(3_000, &shop);
    app.click(("menu", Menu::Request as usize));
    app.click(("menu", Menu::History as usize));
    app.settle_until("both entries", |app| app.has(("entry", 1_usize)));
    app.click(("entry", 0_usize));
    app.click(OPEN);
    app.settle_until("the window", |app| app.has("modal-panel"));
    app.part("Request body");
    let drawn = rows_drawn(&mut app);
    assert!((5..60).contains(&drawn.len()), "{} are drawn", drawn.len());
    assert_eq!(drawn[0], "field-0");

    app.tab_to("history-whole-table");
    app.press("end");
    let drawn = rows_drawn(&mut app);
    assert!((5..60).contains(&drawn.len()), "{} are drawn", drawn.len());
    assert_eq!(drawn[drawn.len() - 1], "field-2999");

    app.part("Request headers");
    app.part("Request body");
    assert_eq!(rows_drawn(&mut app)[0], "field-0");
}

#[gpui_kit::test]
fn a_request_without_a_body_says_so(cx: &mut TestAppContext) {
    let shop = shop_serving(request("List", "GET"), "text/plain", "");
    let mut app = opened(&shop, cx);
    assert!(app.says("The response has no body."), "{:?}", app.texts());
    app.part("Request body");
    assert!(app.says("This request has no body."), "{:?}", app.texts());
}

#[gpui_kit::test]
fn a_body_that_is_not_text_is_named_and_sized(cx: &mut TestAppContext) {
    let shop = shop_serving(asking(raw(ASKED)), "image/png", vec![0_u8, 159, 146, 150]);
    let mut app = opened(&shop, cx);
    assert!(app.says("This body is not text"), "{:?}", app.texts());
    assert!(
        app.says("image/png, 4 B. History does not keep such a body. Send again to see it."),
        "{:?}",
        app.texts()
    );
}

#[gpui_kit::test]
fn a_picture_made_of_text_is_drawn(cx: &mut TestAppContext) {
    let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" width="40" height="30"><rect width="40" height="30"/></svg>"#;
    let shop = shop_serving(asking(raw(ASKED)), "image/svg+xml", svg);
    let mut app = opened(&shop, cx);
    app.settle_until("the picture", |app| {
        app.settle();
        app.has("answer-picture")
    });
}

#[gpui_kit::test]
fn a_cut_body_says_how_big_it_was(cx: &mut TestAppContext) {
    let mut app = open(&common::Fakes::default(), Settings::default(), cx);
    app.show("hist-cut");
    assert!(app.says(CUT), "{:?}", app.texts());
    app.part("Request body");
    assert!(!app.says(CUT));
}

#[gpui_kit::test]
fn an_entry_without_bodies_says_what_is_still_there(cx: &mut TestAppContext) {
    let mut app = open(&common::Fakes::default(), Settings::default(), cx);
    app.show("hist-nobody");
    assert!(app.says("This entry was saved before Pirap kept bodies"));
    app.part("Answer headers");
    assert!(app.says("x-request-id"), "{:?}", app.texts());
}

#[gpui_kit::test]
fn a_request_without_an_answer_has_two_parts(cx: &mut TestAppContext) {
    let mut app = open(&common::Fakes::default(), Settings::default(), cx);
    app.show("hist-request-failed");
    app.click(OPEN);
    let labels = app.labels();
    assert!(labels.iter().any(|label| label == "Request body"));
    assert!(!labels.iter().any(|label| label.starts_with("Answer")));
    assert!(app.says("localhost:3000 refused the connection"));
}

#[gpui_kit::test]
fn an_event_that_is_not_a_request_has_no_window(cx: &mut TestAppContext) {
    let mut app = open(&common::Fakes::default(), Settings::default(), cx);
    app.show("hist-list");
    assert!(!app.has(OPEN));
    app.show("hist-request");
    assert!(app.has(OPEN));
}

#[gpui_kit::test]
fn history_that_cannot_be_read_offers_another_try(cx: &mut TestAppContext) {
    let shop = json_shop();
    let mut app = sent("en", &shop, cx);
    let refusal = HistoryError::Permission("pirap/history".into());
    shop.workspace.history.refuse_reads(Some(refusal));
    app.click(OPEN);
    app.settle_until("the trouble", |app| app.has("history-whole-again"));
    assert!(app.says("Can't read the bodies of this entry"));
    shop.workspace.history.refuse_reads(None);
    app.click("history-whole-again");
    app.settle_until("the body", |app| app.has("answer-copy"));
    assert_eq!(app.code(), PRETTY);
}

#[gpui_kit::test]
fn another_workspace_closes_the_window(cx: &mut TestAppContext) {
    let shop = json_shop();
    let other = shop.fakes.add_workspace("/made-up/other");
    let mut app = opened(&shop, cx);
    app.send(Command::OpenWorkspace(other));
    app.settle_until("the other workspace", |app| !app.says("shop"));
    assert!(!app.has("modal-panel"));
}

#[gpui_kit::test]
fn long_headers_scroll_by_keyboard(cx: &mut TestAppContext) {
    let mut asked = asking(raw(ASKED));
    asked.headers = (0..60)
        .map(|number| HeaderEntry::new(format!("X-Row-{number}"), "1"))
        .collect();
    let shop = shop_serving(asked, "application/json", ANSWER);
    let mut app = opened(&shop, cx);
    app.part("Request headers");
    assert!(app.says("X-Row-0"));
    assert!(!app.says("X-Row-59"));
    app.tab_to("history-whole-table");
    app.press("end");
    assert!(app.says("X-Row-59"));
    assert!(!app.says("X-Row-0"));
    app.press("home");
    assert!(app.says("X-Row-0"));
}
