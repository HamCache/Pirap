#![expect(clippy::unwrap_used, reason = "a failed step of a test should stop it")]

mod common;

use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use common::pages::{FAKE_PAGE, FakePages};
use common::requests::{document, enter, in_orders, path, request, shop_with};
use common::server::SlowServer;
use common::shop::{Shop, dev};
use common::{Opened, open_as_saved};
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{Bounds, ElementId, Modifiers, Pixels, TestAppContext, px, size};
use pirap_application::ports::{
    AppStore as _, AppStoreError, DocumentStore as _, PageAnswer, PageHost, PageScript,
    ScriptMoment, TemplateFault, Visual, VisualPage, VisualProblem,
};
use pirap_application::testing::{FakeScripts, FakeSender, answer_to, outcome_of};
use pirap_components::Toast;
use pirap_domain::{
    ContentHash, DocKind, DocPath, Document, Group, HeaderEntry, LanguageCode, Settings,
};
use pirap_text::Msg;
use pirap_ui::desk::pages::{PageEvent, WhyNoPage};
use pirap_ui::shared::{Command, Menu};

const LANGUAGES: [&str; 2] = ["en", "th"];
const VISUALIZE: &str = "answer-parts-4";
const BODY: &str = "answer-parts-0";
const PAGE: &str = "script-page";
const CDN: &str = "https://cdn.example.test";
const ALLOW: &str = "allow-page-host";
const REFUSE: &str = "refuse-page-host";
const CHANGE: (&str, usize) = ("page-hosts", 0);
const URL_OF_LIST: &str = "http://shop.test/List";
const SCRIPT: &str = "const order = pm.response.json();
const page = `
<table>
  <tr><th>SKU</th></tr>
  {{#each items}}
  <tr><td>{{sku}}</td></tr>
</table>`;

pm.visualizer.set(page, order);";

#[derive(Clone, Default)]
struct Drawing(Arc<Mutex<Option<Visual>>>);

impl Drawing {
    fn is_now(&self, visual: Option<Visual>) {
        *self.0.lock().unwrap() = visual;
    }

    fn now(&self) -> Option<Visual> {
        self.0.lock().unwrap().clone()
    }
}

fn page(html: &str) -> Visual {
    Visual::Page(VisualPage {
        html: html.to_owned(),
        data: "{}".to_owned(),
        template: ContentHash::of(html.as_bytes()),
    })
}

fn order_page() -> Visual {
    page("<h1>Order 1042</h1>")
}

fn page_that_asks_the_cdn() -> Visual {
    page(&format!("<script src=\"{CDN}/chart.js\"></script>"))
}

fn unclosed() -> Visual {
    Visual::Problem(VisualProblem {
        fault: TemplateFault::Unclosed {
            opened: "{{#each items}}".to_owned(),
            missing: "{{/each}}".to_owned(),
            template_line: 4,
            after_line: 5,
        },
        line: Some(5),
    })
}

fn too_large() -> Visual {
    Visual::Problem(VisualProblem {
        fault: TemplateFault::TooLarge {
            most_bytes: 5 * 1024 * 1024,
        },
        line: Some(9),
    })
}

fn shop_that_draws(visual: Option<Visual>) -> (Shop, Drawing) {
    let drawing = Drawing::default();
    drawing.is_now(visual);
    let mut list = request("List", "GET");
    SCRIPT.clone_into(&mut list.scripts.after_response);
    let create = request("Create", "POST");
    let mut shop = shop_with([(in_orders("list"), list), (in_orders("create"), create)]);
    let draws = drawing.clone();
    shop.fakes.scripts = Arc::new(FakeScripts::new(move |order, _, _| {
        let mut outcome = outcome_of(order);
        if order.moment == ScriptMoment::AfterAnswer {
            outcome.visual = draws.now();
        }
        outcome
    }));
    shop.fakes.sender = Arc::new(FakeSender::new(|order, _| {
        Ok(answer_to(order, 200, &[], b"{}".to_vec()))
    }));
    (shop, drawing)
}

fn open_list<'a>(shop: &Shop, language: &str, cx: &'a mut TestAppContext) -> Opened<'a> {
    shop.fakes.save(&Settings {
        language: LanguageCode::parse(language).unwrap(),
        ..Settings::default()
    });
    let app = open_as_saved(&shop.fakes, cx);
    app.cx.executor().allow_parking();
    let mut app = enter(shop, app);
    app.click_row("Orders");
    app.click_row("List");
    app
}

fn answered<'a>(shop: &Shop, language: &str, cx: &'a mut TestAppContext) -> Opened<'a> {
    let mut app = open_list(shop, language, cx);
    app.click("send");
    app.comes("the answer", |app| app.has(VISUALIZE));
    app
}

fn with_the_page<'a>(shop: &Shop, language: &str, cx: &'a mut TestAppContext) -> Opened<'a> {
    let mut app = answered(shop, language, cx);
    app.click(VISUALIZE);
    app.comes("the page", |app| app.has(FAKE_PAGE));
    app
}

fn with_the_question<'a>(shop: &Shop, language: &str, cx: &'a mut TestAppContext) -> Opened<'a> {
    let mut app = with_the_page(shop, language, cx);
    app.comes("the question", |app| app.has(ALLOW));
    app
}

fn kept(shop: &Shop) -> Vec<(String, bool)> {
    let answers = shop.fakes.app.page_answers(&shop.root).unwrap();
    let mut kept: Vec<_> = answers
        .into_iter()
        .map(|answer| (answer.host.origin().to_owned(), answer.is_allowed))
        .collect();
    kept.sort();
    kept
}

fn last_reaches(shop: &Shop) -> bool {
    let opened = shop.fakes.pages.opened();
    let cdn = PageHost::of(CDN).unwrap();
    opened.last().unwrap().allowed.contains(&cdn)
}

impl Opened<'_> {
    fn answer(&mut self, shop: &Shop, id: impl Into<ElementId>, by_keyboard: bool) {
        let id = id.into();
        shop.fakes.clock.advance_millis(1000);
        if !by_keyboard {
            return self.click(id);
        }
        for _ in 0..100 {
            if self.is_focused(id.clone()) {
                return self.press("enter");
            }
            self.press("tab");
        }
        panic!("Tab does not reach {id}: {:?}", self.labels());
    }

    fn opens_create_beside_it(&mut self) {
        let row = self.row("List");
        self.click_twice(("request", row));
        self.click_row("Create");
    }

    fn comes(&mut self, what: &str, is_so: impl Fn(&mut Self) -> bool) {
        let started = Instant::now();
        loop {
            self.settle();
            if is_so(self) {
                return;
            }
            let is_late = started.elapsed() > Duration::from_secs(20);
            assert!(!is_late, "{what}: {:?}", self.texts());
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    fn tab_to(&mut self, id: &'static str) {
        for _ in 0..100 {
            if self.has(id) && self.is_focused(id) {
                return;
            }
            self.press("tab");
        }
        panic!("Tab does not reach {id}: {:?}", self.labels());
    }

    fn open_the_tab_with_the_keyboard(&mut self) {
        self.tab_to(BODY);
        for _ in 0..4 {
            self.press("right");
        }
        assert_eq!(self.find(VISUALIZE).selected(), Some(true));
    }

    fn after_response(&mut self) -> String {
        self.page().request.scripts.after_response
    }

    fn is_small(&mut self) {
        let window = self.cx.update(|window, _| window.window_handle());
        self.cx
            .simulate_window_resize(window, size(px(900.), px(624.)));
        self.settle();
    }

    fn bounds(&mut self, id: impl Into<ElementId>) -> Bounds<Pixels> {
        self.find(id).bounds()
    }

    fn press_where_it_covers_the_page(&mut self, id: impl Into<ElementId>) {
        let covered = self.bounds(id).intersect(&self.bounds(PAGE));
        assert!(
            covered.size.width > px(2.) && covered.size.height > px(2.),
            "it does not cover the page: {covered:?}"
        );
        self.cx
            .simulate_click(covered.center(), Modifiers::default());
        self.settle();
    }
}

#[gpui_kit::test]
fn the_page_of_a_script_is_shown_to_the_mouse_and_the_keyboard(cx: &mut TestAppContext) {
    for (language, name, offline) in [
        (
            "en",
            "Page that the script made",
            "This page is not connected to the internet",
        ),
        ("th", "หน้าที่ script สร้าง", "หน้านี้ไม่ได้ต่ออินเทอร์เน็ต"),
    ] {
        for by_keyboard in [false, true] {
            let (shop, _) = shop_that_draws(Some(order_page()));
            let mut app = answered(&shop, language, cx);
            assert!(shop.fakes.pages.opened().is_empty());
            if by_keyboard {
                app.open_the_tab_with_the_keyboard();
            } else {
                app.click(VISUALIZE);
            }
            app.comes("the page", |app| app.has(FAKE_PAGE));
            assert_eq!(app.label(PAGE), name);
            assert!(app.says(offline), "{:?}", app.texts());
            let opened = shop.fakes.pages.opened();
            assert_eq!(opened.len(), 1);
            assert!(opened[0].document.contains("<h1>Order 1042</h1>"));
            app.tab_to(PAGE);
            app.close();
        }
    }
}

#[gpui_kit::test]
fn tab_goes_past_the_page_both_ways(cx: &mut TestAppContext) {
    let (shop, _) = shop_that_draws(Some(order_page()));
    let mut app = with_the_page(&shop, "en", cx);
    for key in ["tab", "shift-tab"] {
        app.tab_to(PAGE);
        app.press(key);
        assert!(!app.is_focused(PAGE), "{key} stays on the page");
    }
}

#[gpui_kit::test]
fn a_host_that_waits_for_an_answer_stays_blocked(cx: &mut TestAppContext) {
    for (language, words, allow, refuse) in [
        (
            "en",
            [
                "Let this page connect to cdn.example.test?",
                "The page in the Visualize tab of List asks for a file from this host",
                "/chart.js",
                "A script that runs in this page",
                "The page can load files from this host, and can send the data of the answer to \
                 it. Pirap asks again when the template changes.",
                "The page still shows, without the parts that need this file",
                "This page cannot read your files, variables or secrets",
                "This page is waiting for your answer",
            ],
            "Allow this host",
            "Do not allow",
        ),
        (
            "th",
            [
                "ให้หน้านี้ต่อ cdn.example.test ไหม?",
                "หน้าในแท็บ Visualize ของ List ขอไฟล์จาก host นี้",
                "/chart.js",
                "script ที่จะรันในหน้านี้",
                "หน้านี้รับไฟล์จาก host นี้ได้ และส่งข้อมูลในคำตอบไปที่ host นี้ได้ \
                 พิราบถามใหม่เมื่อ template เปลี่ยน",
                "หน้านี้ยังแสดง แต่ส่วนที่ต้องใช้ไฟล์นี้จะไม่ขึ้น",
                "หน้านี้อ่านไฟล์ในเครื่อง ตัวแปร และค่าลับไม่ได้",
                "หน้านี้กำลังรอคุณตอบ",
            ],
            "อนุญาต host นี้",
            "ไม่อนุญาต",
        ),
    ] {
        let (shop, _) = shop_that_draws(Some(page_that_asks_the_cdn()));
        let mut app = with_the_question(&shop, language, cx);
        for said in words {
            assert!(app.says(said), "{said}: {:?}", app.texts());
        }
        assert_eq!(app.label(ALLOW), allow);
        assert_eq!(app.label(REFUSE), refuse);
        assert!(app.is_focused(REFUSE), "the safe answer has the focus");
        app.press("escape");
        assert!(app.has(ALLOW), "Escape is no answer");
        assert!(shop.fakes.pages.opened()[0].allowed.is_empty());
        assert!(kept(&shop).is_empty());
        app.close();
    }
}

#[gpui_kit::test]
fn a_no_keeps_the_page_without_the_host_until_the_user_chooses_again(cx: &mut TestAppContext) {
    for (language, blocked, again, only) in [
        (
            "en",
            "This page is not connected to cdn.example.test and parts of it may be missing",
            "Choose again",
            "This page can only connect to cdn.example.test",
        ),
        (
            "th",
            "หน้านี้ไม่ได้ต่อ cdn.example.test บางส่วนอาจไม่ขึ้น",
            "เลือกใหม่",
            "หน้านี้ต่อได้เฉพาะ cdn.example.test",
        ),
    ] {
        for by_keyboard in [false, true] {
            let (shop, _) = shop_that_draws(Some(page_that_asks_the_cdn()));
            let mut app = with_the_question(&shop, language, cx);
            app.answer(&shop, REFUSE, by_keyboard);
            app.comes("the no", |app| app.says(blocked));
            app.comes("the no is kept", |_| {
                kept(&shop) == [(CDN.to_owned(), false)]
            });
            assert!(app.has(FAKE_PAGE) && !app.has(ALLOW));
            let opened = shop.fakes.pages.opened();
            assert!(opened.iter().all(|page| page.allowed.is_empty()));

            assert_eq!(app.label(CHANGE), again);
            app.answer(&shop, CHANGE, by_keyboard);
            app.comes("the question again", |app| app.has(ALLOW));
            app.answer(&shop, ALLOW, by_keyboard);
            app.comes("the yes", |app| app.says(only));
            app.comes("the page with the host", |_| last_reaches(&shop));
            assert!(!app.says(blocked), "{:?}", app.texts());
            app.close();
        }
    }
}

#[gpui_kit::test]
fn a_yes_opens_the_page_with_the_host_until_the_user_stops_it(cx: &mut TestAppContext) {
    for (language, only, stop, blocked) in [
        (
            "en",
            "This page can only connect to cdn.example.test",
            "Stop allowing",
            "This page is not connected to cdn.example.test and parts of it may be missing",
        ),
        (
            "th",
            "หน้านี้ต่อได้เฉพาะ cdn.example.test",
            "เลิกอนุญาต",
            "หน้านี้ไม่ได้ต่อ cdn.example.test บางส่วนอาจไม่ขึ้น",
        ),
    ] {
        for by_keyboard in [false, true] {
            let (shop, _) = shop_that_draws(Some(page_that_asks_the_cdn()));
            let mut app = with_the_question(&shop, language, cx);
            app.answer(&shop, ALLOW, by_keyboard);
            app.comes("the page with the host", |_| last_reaches(&shop));
            assert!(app.says(only), "{:?}", app.texts());
            assert_eq!(kept(&shop), [(CDN.to_owned(), true)]);
            assert!(shop.fakes.pages.opened()[1].document.contains(CDN));
            assert_eq!(shop.fakes.pages.alive(), 1);

            assert_eq!(app.label(CHANGE), stop);
            app.answer(&shop, CHANGE, by_keyboard);
            app.comes("the page without it", |_| !last_reaches(&shop));
            assert!(app.says(blocked), "{:?}", app.texts());
            assert_eq!(shop.fakes.pages.opened().len(), 3);
            assert_eq!(shop.fakes.pages.alive(), 1);
            assert_eq!(kept(&shop), [(CDN.to_owned(), false)]);
            assert!(!app.has(ALLOW));
            assert!(!by_keyboard || app.is_focused(CHANGE));
            app.close();
        }
    }
}

#[gpui_kit::test]
fn a_changed_template_is_asked_about_again(cx: &mut TestAppContext) {
    let (shop, drawing) = shop_that_draws(Some(page_that_asks_the_cdn()));
    let mut app = with_the_question(&shop, "en", cx);
    app.answer(&shop, ALLOW, false);
    app.comes("the page with the host", |_| last_reaches(&shop));

    shop.fakes.clock.advance_millis(1000);
    app.click("send");
    app.comes("the same template again", |_| {
        shop.fakes.pages.opened().len() == 3
    });
    assert!(last_reaches(&shop) && !app.has(ALLOW));

    drawing.is_now(Some(page(&format!(
        "<p>New</p><script src=\"{CDN}/chart.js\"></script>"
    ))));
    shop.fakes.clock.advance_millis(1000);
    app.click("send");
    app.comes("the question", |app| app.has(ALLOW));
    assert!(!last_reaches(&shop));
    assert_eq!(kept(&shop), []);
}

#[gpui_kit::test]
fn a_second_request_asks_for_itself(cx: &mut TestAppContext) {
    let (shop, _) = shop_that_draws(Some(page_that_asks_the_cdn()));
    let mut create = request("Create", "POST");
    SCRIPT.clone_into(&mut create.scripts.after_response);
    let documents = &shop.workspace.documents;
    documents.edit_outside(in_orders("create"), document(create));
    let mut app = with_the_question(&shop, "en", cx);
    app.answer(&shop, ALLOW, false);
    app.comes("the page with the host", |_| last_reaches(&shop));
    app.opens_create_beside_it();
    shop.fakes.clock.advance_millis(1000);
    app.click("send");
    app.comes("the answer", |app| app.has(VISUALIZE));
    assert!(!app.has(ALLOW));
    app.click(VISUALIZE);
    app.comes("the question", |app| app.has(ALLOW));
    assert!(app.says("The page in the Visualize tab of Create asks for a file from this host"));
    assert!(!last_reaches(&shop));
    app.answer(&shop, REFUSE, false);
    app.comes("both answers are kept", |_| kept(&shop).len() == 2);

    app.click_row("List");
    app.comes("the first page", |app| app.has(FAKE_PAGE));
    assert!(app.says("This page can only connect to cdn.example.test"));
    assert!(!app.has(ALLOW));
    assert_eq!(shop.fakes.pages.opened().len(), 3);
}

#[gpui_kit::test]
fn nobody_is_asked_about_a_page_that_is_not_looked_at(cx: &mut TestAppContext) {
    type Step = fn(&mut Opened<'_>);
    let places: [(&str, Step, Step); 4] = [
        (
            "another request",
            |app| app.opens_create_beside_it(),
            |app| app.click_row("List"),
        ),
        (
            "another menu",
            |app| app.click(("menu", Menu::Environment as usize)),
            |app| app.click(("menu", Menu::Request as usize)),
        ),
        (
            "the chooser",
            |app| app.send(Command::InspectFolder("/work/shop".into())),
            |app| app.click("leave-folder"),
        ),
        (
            "another window of the app",
            |app| {
                let branches = (app.shell).read_with(app.cx, |shell, _| shell.branches.clone());
                app.cx.update(|window, cx| {
                    branches.update(cx, |branches, cx| branches.open(window, cx));
                });
                app.settle();
                assert!(app.has("branch-panel"));
            },
            |app| {
                assert!(app.has("branch-panel"), "it was closed for the question");
                app.click("close-branches");
            },
        ),
    ];
    for (place, leave, come_back) in places {
        let (mut shop, drawing) = shop_that_draws(Some(order_page()));
        let server = SlowServer::default();
        shop.fakes.sender = server.sender();
        server.answer(URL_OF_LIST, 200, "{}");
        let mut app = with_the_page(&shop, "en", cx);
        drawing.is_now(Some(page_that_asks_the_cdn()));
        shop.fakes.clock.advance_millis(1000);
        app.click("send");
        app.comes("the second send", |_| server.got().len() == 2);
        leave(&mut app);
        server.answer(URL_OF_LIST, 200, "{}");
        app.comes("the script ran", |_| shop.fakes.scripts.ran().len() == 2);
        app.settle();
        assert!(!app.has(ALLOW), "{place}");
        come_back(&mut app);
        app.comes(place, |app| app.has(ALLOW));
        assert!(!last_reaches(&shop), "{place}");
        app.close();
    }
}

#[gpui_kit::test]
fn nobody_is_asked_while_another_part_of_the_answer_is_shown(cx: &mut TestAppContext) {
    let (shop, _) = shop_that_draws(Some(page_that_asks_the_cdn()));
    let mut app = answered(&shop, "en", cx);
    app.settle();
    assert!(!app.has(ALLOW), "the body is shown");
    assert!(shop.fakes.pages.opened().is_empty());
    app.cx.update(|window, cx| {
        window.click(VISUALIZE, cx);
        window.render_frame(cx);
        window.click(BODY, cx);
    });
    app.comes("the page is read", |app| {
        app.has(BODY) && !app.has(FAKE_PAGE)
    });
    for _ in 0..20 {
        app.settle();
        assert!(!app.has(ALLOW), "the user went back to the body");
        std::thread::sleep(Duration::from_millis(2));
    }
    app.click(VISUALIZE);
    app.comes("the question", |app| app.has(ALLOW));
}

#[gpui_kit::test]
fn two_hosts_are_asked_about_one_at_a_time_and_not_too_fast(cx: &mut TestAppContext) {
    let fonts = "https://fonts.example.test";
    let (shop, _) = shop_that_draws(Some(page(&format!(
        "<script src=\"{CDN}/chart.js\"></script><img src=\"{fonts}/a.png\">"
    ))));
    let mut app = with_the_question(&shop, "en", cx);
    assert!(app.says("Let this page connect to cdn.example.test?"));
    app.answer(&shop, ALLOW, false);
    app.comes("the second question", |app| {
        app.says("Let this page connect to fonts.example.test?")
    });
    assert!(app.says("An image of this page"), "{:?}", app.texts());
    assert!(app.is_focused(REFUSE));
    app.click(ALLOW);
    assert!(app.has(ALLOW), "a double click answers one question");
    assert_eq!(kept(&shop).len(), 1);
    app.answer(&shop, REFUSE, false);
    app.comes("both answers", |app| {
        app.says("This page can only connect to cdn.example.test")
            && app.says(
                "This page is not connected to fonts.example.test and parts of it may be missing",
            )
    });
    app.comes("both are kept", |_| {
        kept(&shop) == [(CDN.to_owned(), true), (fonts.to_owned(), false)]
    });
    let last = shop.fakes.pages.opened().pop().unwrap();
    assert_eq!(last.allowed, [PageHost::of(CDN).unwrap()].into());
}

#[gpui_kit::test]
fn a_host_that_a_page_builds_while_it_runs_is_named_without_a_button(cx: &mut TestAppContext) {
    for (language, said) in LANGUAGES.into_iter().zip([
        "This page is not connected to late.example.test and parts of it may be missing",
        "หน้านี้ไม่ได้ต่อ late.example.test บางส่วนอาจไม่ขึ้น",
    ]) {
        let (shop, _) = shop_that_draws(Some(order_page()));
        let mut app = with_the_page(&shop, language, cx);
        let late = PageHost::of("https://late.example.test").unwrap();
        for _ in 0..2 {
            shop.fakes.pages.tell(PageEvent::Blocked(late.clone()));
        }
        app.comes("the name of the host", |app| app.says(said));
        assert!(!app.has(CHANGE) && !app.has(ALLOW) && app.has(FAKE_PAGE));
        assert_eq!(shop.fakes.pages.opened().len(), 1);
        app.close();
    }
}

#[gpui_kit::test]
fn a_refused_host_that_the_page_still_tries_is_named_once(cx: &mut TestAppContext) {
    let (shop, _) = shop_that_draws(Some(page_that_asks_the_cdn()));
    let mut app = with_the_question(&shop, "en", cx);
    let cdn = PageHost::of(CDN).unwrap();
    shop.fakes.pages.tell(PageEvent::Blocked(cdn));
    app.answer(&shop, REFUSE, false);
    app.comes("the no", |app| app.has(CHANGE));
    let bars = app.texts();
    let bars = bars.iter().filter(|text| text.contains("not connected"));
    assert_eq!(bars.count(), 1);
}

#[gpui_kit::test]
fn many_hosts_do_not_push_the_page_away(cx: &mut TestAppContext) {
    let (shop, _) = shop_that_draws(Some(order_page()));
    let mut app = with_the_page(&shop, "en", cx);
    app.is_small();
    for number in 1..=200 {
        let host = PageHost::of(&format!("https://h{number}.example.test")).unwrap();
        shop.fakes.pages.tell(PageEvent::Blocked(host));
    }
    app.comes("the names", |app| {
        let texts = app.texts();
        let mut texts = texts.iter();
        texts.any(|text| text.contains("h1.example.test, h2.example.test, h3.example.test and"))
    });
    assert!(app.bounds(PAGE).size.height > px(40.));
}

#[gpui_kit::test]
fn stopping_a_host_reaches_the_other_pages_of_the_same_script(cx: &mut TestAppContext) {
    let (shop, _) = shop_that_draws(Some(page_that_asks_the_cdn()));
    let documents = &shop.workspace.documents;
    let collection = path("collections/orders/collection.yaml");
    let loaded = documents.load(&collection).unwrap().document;
    let mut group = loaded.group().unwrap().clone();
    SCRIPT.clone_into(&mut group.scripts.after_response);
    documents.edit_outside(collection, Document::Collection(group));
    let mut list = request("List", "GET");
    list.scripts.after_response.clear();
    documents.edit_outside(in_orders("list"), document(list));
    let mut app = with_the_question(&shop, "en", cx);
    app.answer(&shop, ALLOW, false);
    app.comes("the page with the host", |_| last_reaches(&shop));
    app.opens_create_beside_it();
    shop.fakes.clock.advance_millis(1000);
    app.click("send");
    app.comes("the answer", |app| app.has(VISUALIZE));
    app.click(VISUALIZE);
    app.comes("the second page", |_| shop.fakes.pages.alive() == 2);
    assert!(last_reaches(&shop) && !app.has(ALLOW));

    app.answer(&shop, CHANGE, false);
    app.comes("the page without the host", |app| {
        app.has(FAKE_PAGE) && !last_reaches(&shop)
    });
    assert_eq!(shop.fakes.pages.alive(), 1, "the hidden page is stopped");
    app.click_row("List");
    app.comes("the first page", |app| app.has(FAKE_PAGE));
    assert!(!last_reaches(&shop));
    assert!(app.has(CHANGE) && !app.has(ALLOW));
}

#[gpui_kit::test]
fn an_answer_that_cannot_be_kept_is_told_and_holds_for_this_page(cx: &mut TestAppContext) {
    let (shop, _) = shop_that_draws(Some(page_that_asks_the_cdn()));
    let mut app = with_the_question(&shop, "en", cx);
    shop.fakes.app.refuse_answers(Some(AppStoreError::DiskFull));
    app.answer(&shop, REFUSE, false);
    app.comes("the trouble", |app| app.has("toast"));
    assert!(!app.has(ALLOW), "the question does not come back");
    assert!(app.has(CHANGE) && app.has(FAKE_PAGE));
    assert!(!last_reaches(&shop));
    assert_eq!(kept(&shop), []);
}

#[gpui_kit::test]
fn a_page_with_an_allowed_host_is_not_called_offline(cx: &mut TestAppContext) {
    let visual = page_that_asks_the_cdn();
    let Visual::Page(drawn) = &visual else {
        panic!("the visual is a page");
    };
    let host = PageHost::of(CDN).unwrap();
    let answer = PageAnswer {
        script: PageScript {
            document: in_orders("list"),
            moment: ScriptMoment::AfterAnswer,
        },
        template: drawn.template,
        host: host.clone(),
        is_allowed: true,
    };
    let (shop, _) = shop_that_draws(Some(visual));
    let store = &shop.fakes.app;
    store.answer_for_a_page(&shop.root, answer).unwrap();
    let mut app = with_the_page(&shop, "en", cx);
    assert!(shop.fakes.pages.opened()[0].allowed.contains(&host));
    assert!(!app.says("This page is not connected to the internet"));
}

#[gpui_kit::test]
fn without_a_page_the_tab_offers_an_example_for_the_script(cx: &mut TestAppContext) {
    for (language, said, insert) in [
        (
            "en",
            "No page to show yet",
            "Insert an example into the script",
        ),
        ("th", "ยังไม่มีหน้าให้แสดง", "แทรกตัวอย่างใน script"),
    ] {
        for by_keyboard in [false, true] {
            let (shop, _) = shop_that_draws(None);
            let mut app = answered(&shop, language, cx);
            app.click(VISUALIZE);
            assert!(app.says(said), "{:?}", app.texts());
            assert_eq!(app.label("insert-example"), insert);
            if by_keyboard {
                app.tab_to("insert-example");
                app.press("enter");
            } else {
                app.click("insert-example");
            }
            let script = app.after_response();
            assert!(script.starts_with(SCRIPT), "{script}");
            let added = &script[SCRIPT.len()..];
            assert!(added.contains("pm.visualizer.set(`"), "{added}");
            assert!(shop.fakes.pages.opened().is_empty());
            app.close();
        }
    }
}

#[gpui_kit::test]
fn a_wrong_template_names_its_line_and_opens_the_script_there(cx: &mut TestAppContext) {
    for (language, title, jump) in [
        (
            "en",
            "The template has a mistake on line 4",
            "Go to this line in the script",
        ),
        ("th", "template ผิดที่บรรทัด 4", "ไปที่บรรทัดนี้ใน script"),
    ] {
        for by_keyboard in [false, true] {
            let (shop, _) = shop_that_draws(Some(unclosed()));
            let mut app = answered(&shop, language, cx);
            app.click(VISUALIZE);
            assert_eq!(app.label("no-page-title"), title);
            assert!(app.has("template-lines"));
            assert!(app.says("  {{#each items}}"), "{:?}", app.texts());
            assert_eq!(app.label("template-line"), jump);
            if by_keyboard {
                app.tab_to("template-line");
                app.press("enter");
            } else {
                app.click("template-line");
            }
            app.write("X");
            let script = app.after_response();
            let changed = script.lines().nth(4).unwrap();
            assert!(changed.contains('X'), "{script}");
            assert!(shop.fakes.pages.opened().is_empty());
            app.close();
        }
    }
}

#[gpui_kit::test]
fn a_page_that_is_too_large_says_so(cx: &mut TestAppContext) {
    for (language, title) in LANGUAGES
        .into_iter()
        .zip(["The page is too large", "หน้านี้ใหญ่เกินไป"])
    {
        let (shop, _) = shop_that_draws(Some(too_large()));
        let mut app = answered(&shop, language, cx);
        app.click(VISUALIZE);
        assert_eq!(app.label("no-page-title"), title);
        assert!(!app.has("template-lines"));
        assert!(shop.fakes.pages.opened().is_empty());
        app.close();
    }
}

#[gpui_kit::test]
fn a_wrong_template_of_a_group_names_the_group(cx: &mut TestAppContext) {
    for (language, said) in LANGUAGES
        .into_iter()
        .zip(["It is in the script of Orders", "อยู่ใน script ของ Orders"])
    {
        let (shop, _) = shop_that_draws(Some(unclosed()));
        let documents = &shop.workspace.documents;
        let collection = path("collections/orders/collection.yaml");
        let mut group = documents
            .load(&collection)
            .unwrap()
            .document
            .group()
            .unwrap()
            .clone();
        SCRIPT.clone_into(&mut group.scripts.after_response);
        documents.edit_outside(collection, Document::Collection(group));
        let mut list = request("List", "GET");
        list.scripts.after_response.clear();
        documents.edit_outside(in_orders("list"), document(list));
        let mut app = answered(&shop, language, cx);
        app.click(VISUALIZE);
        assert!(app.says(said), "{:?}", app.texts());
        assert!(!app.has("template-lines") && !app.has("template-line"));
        app.close();
    }
}

#[gpui_kit::test]
fn a_page_that_was_closed_says_why_and_opens_again(cx: &mut TestAppContext) {
    for (language, title, again) in [
        ("en", "Pirap closed this page", "Open the page again"),
        ("th", "พิราบปิดหน้านี้แล้ว", "เปิดหน้านี้อีกครั้ง"),
    ] {
        for (why, by_keyboard) in [
            (WhyNoPage::CannotBeLocked, false),
            (WhyNoPage::NoPlace, true),
        ] {
            let (shop, _) = shop_that_draws(Some(order_page()));
            let mut app = with_the_page(&shop, language, cx);
            shop.fakes.pages.tell(PageEvent::Closed(why));
            app.comes("the page goes", |app| !app.has(FAKE_PAGE));
            assert_eq!(shop.fakes.pages.alive(), 0);
            assert_eq!(app.label("no-page-title"), title);
            let has_no_place = app.says("This window could not show the page");
            if language == "en" {
                assert_eq!(has_no_place, why == WhyNoPage::NoPlace);
            }
            assert_eq!(app.label("open-page-again"), again);
            if by_keyboard {
                app.tab_to("open-page-again");
                app.press("enter");
            } else {
                app.click("open-page-again");
            }
            app.comes("the page is back", |app| app.has(FAKE_PAGE));
            assert_eq!(shop.fakes.pages.opened().len(), 2);
            app.close();
        }
    }
}

#[gpui_kit::test]
fn a_page_that_cannot_be_locked_is_never_shown(cx: &mut TestAppContext) {
    let (mut shop, _) = shop_that_draws(Some(order_page()));
    shop.fakes.pages = Rc::new(FakePages::that_refuse(WhyNoPage::CannotBeLocked));
    let mut app = answered(&shop, "en", cx);
    app.click(VISUALIZE);
    app.comes("the refusal", |app| app.has("no-page-title"));
    assert_eq!(app.label("no-page-title"), "Pirap closed this page");
    assert!(!app.has(FAKE_PAGE) && !app.has(PAGE));
    shop.fakes.pages.obeys();
    app.click("open-page-again");
    app.comes("the page", |app| app.has(FAKE_PAGE));
}

#[gpui_kit::test]
fn the_page_leaves_the_window_with_its_tab_and_comes_back_as_it_was(cx: &mut TestAppContext) {
    type Step = fn(&mut Opened<'_>);
    let places: [(&str, Step, Step); 4] = [
        (
            "another tab of the answer",
            |app| app.click(BODY),
            |app| app.click(VISUALIZE),
        ),
        (
            "another request",
            |app| {
                let row = app.row("List");
                app.click_twice(("request", row));
                app.click_row("Create");
            },
            |app| app.click_row("List"),
        ),
        (
            "another menu",
            |app| app.click(("menu", Menu::Environment as usize)),
            |app| app.click(("menu", Menu::Request as usize)),
        ),
        (
            "the chooser",
            |app| app.send(Command::InspectFolder("/work/shop".into())),
            |app| app.click("leave-folder"),
        ),
    ];
    for (place, leave, come_back) in places {
        let (shop, _) = shop_that_draws(Some(order_page()));
        let mut app = with_the_page(&shop, "en", cx);
        leave(&mut app);
        assert!(!app.has(FAKE_PAGE), "{place}");
        come_back(&mut app);
        app.comes(place, |app| app.has(FAKE_PAGE));
        assert_eq!(shop.fakes.pages.opened().len(), 1, "{place}");
        app.close();
    }
}

#[gpui_kit::test]
fn sending_again_stops_the_old_page(cx: &mut TestAppContext) {
    let (mut shop, drawing) = shop_that_draws(Some(order_page()));
    let server = SlowServer::default();
    shop.fakes.sender = server.sender();
    server.answer(URL_OF_LIST, 200, "{}");
    let mut app = with_the_page(&shop, "en", cx);
    drawing.is_now(None);
    shop.fakes.clock.advance_millis(1000);
    app.click("send");
    app.comes("the second send", |_| server.got().len() == 2);
    assert!(!app.has(FAKE_PAGE));
    assert_eq!(shop.fakes.pages.alive(), 0);
    server.answer(URL_OF_LIST, 200, "{}");
    app.comes("the second answer", |app| app.has(VISUALIZE));
    app.click(VISUALIZE);
    assert!(app.says("No page to show yet"), "{:?}", app.texts());
    assert!(!app.has(FAKE_PAGE));
    assert_eq!(shop.fakes.pages.opened().len(), 1);
}

#[gpui_kit::test]
fn a_closed_tab_stops_its_page(cx: &mut TestAppContext) {
    let (shop, _) = shop_that_draws(Some(order_page()));
    let mut app = with_the_page(&shop, "en", cx);
    app.click(("close-tab", 0_usize));
    assert!(!app.has(FAKE_PAGE));
    assert_eq!(shop.fakes.pages.alive(), 0);
}

#[gpui_kit::test]
fn the_page_stays_inside_the_answer_of_a_small_window(cx: &mut TestAppContext) {
    for language in LANGUAGES {
        let (shop, _) = shop_that_draws(Some(order_page()));
        let mut app = with_the_page(&shop, language, cx);
        app.is_small();
        let (shown, around) = (app.bounds(FAKE_PAGE), app.bounds(PAGE));
        assert_eq!(shown, around);
        assert!(shown.size.height > px(40.), "{shown:?}");
        assert!(shown.top() >= app.bounds(VISUALIZE).bottom());
        assert!(shown.bottom() <= app.bounds("footer").top());
        assert!(shown.right() <= px(900.));
        app.close();
    }
}

#[gpui_kit::test]
fn what_lies_over_the_page_takes_the_mouse(cx: &mut TestAppContext) {
    let (shop, _) = shop_that_draws(Some(order_page()));
    let mut list = request("List", "GET");
    SCRIPT.clone_into(&mut list.scripts.after_response);
    list.params = vec![HeaderEntry::new("from", "{{base_url}}")];
    let documents = &shop.workspace.documents;
    documents.edit_outside(in_orders("list"), document(list));
    let pages = shop.fakes.pages.clone();
    let mut app = open_list(&shop, "en", cx);
    app.send(Command::UseEnvironment(Some(dev())));
    app.click("send");
    app.comes("the answer", |app| app.has(VISUALIZE));
    app.click(VISUALIZE);
    app.comes("the page", |app| app.has(FAKE_PAGE));
    app.click("value-0");
    app.press("cmd-left");
    app.press("alt-enter");
    app.press_where_it_covers_the_page("variable-card");
    assert_eq!(pages.pressed(), 0, "a card");
    app.press("escape");

    app.is_small();
    app.press_where_it_covers_the_page(FAKE_PAGE);
    assert_eq!(pages.pressed(), 1);

    let toasts = app.shell.read_with(app.cx, |shell, _| shell.toasts.clone());
    app.cx.update(|_, cx| {
        toasts.update(cx, |toasts, cx| {
            toasts.show(Toast::Done(Msg::RequestPageClosed), cx);
        });
    });
    app.settle();
    app.press_where_it_covers_the_page("toast");
    assert_eq!(pages.pressed(), 1, "a toast");

    app.click("method");
    let last = (0_usize..).take_while(|at| app.has(("choice", *at))).last();
    app.press_where_it_covers_the_page(("choice", last.unwrap()));
    assert_eq!(pages.pressed(), 1, "a menu");

    let branches = app
        .shell
        .read_with(app.cx, |shell, _| shell.branches.clone());
    app.cx.update(|window, cx| {
        branches.update(cx, |branches, cx| branches.open(window, cx));
    });
    app.settle();
    app.press_where_it_covers_the_page("branch-panel");
    assert_eq!(pages.pressed(), 1, "a modal");
}

fn with_the_script_in(shop: &Shop, group: DocPath) {
    let documents = &shop.workspace.documents;
    let mut written = match documents.load(&group) {
        Ok(loaded) => loaded.document.group().unwrap().clone(),
        Err(_) => Group {
            name: "Drafts".to_owned(),
            ..Group::default()
        },
    };
    SCRIPT.clone_into(&mut written.scripts.after_response);
    let written = match group.kind() {
        DocKind::Folder => Document::Folder(written),
        _ => Document::Collection(written),
    };
    documents.edit_outside(group, written);
    let mut list = request("List", "GET");
    list.scripts.after_response.clear();
    documents.edit_outside(in_orders("list"), document(list));
}

#[gpui_kit::test]
fn a_page_of_a_group_script_says_that_the_answer_counts_for_every_request(cx: &mut TestAppContext) {
    for (language, answer, script, counts) in [
        (
            "en",
            "Your answer",
            "Collection Orders",
            "Counts for every request in this collection",
        ),
        (
            "th",
            "คำตอบของคุณ",
            "Collection Orders",
            "ใช้กับทุก request ใน collection นี้",
        ),
    ] {
        let (shop, _) = shop_that_draws(Some(page_that_asks_the_cdn()));
        let mut app = with_the_question(&shop, language, cx);
        assert!(!app.says(answer) && !app.says(counts) && !app.says(script));
        app.close();

        with_the_script_in(&shop, path("collections/orders/collection.yaml"));
        let mut app = with_the_question(&shop, language, cx);
        for said in [answer, script, counts] {
            assert!(app.says(said), "{said}: {:?}", app.texts());
        }
        app.close();
    }
}

#[gpui_kit::test]
fn a_page_of_a_folder_script_names_the_folder(cx: &mut TestAppContext) {
    for (language, script, counts) in [
        (
            "en",
            "Folder Orders / Drafts",
            "Counts for every request in this folder",
        ),
        ("th", "โฟลเดอร์ Orders / Drafts", "ใช้กับทุก request ในโฟลเดอร์นี้"),
    ] {
        let (shop, _) = shop_that_draws(Some(page_that_asks_the_cdn()));
        with_the_script_in(&shop, path("collections/orders/drafts/folder.yaml"));
        let inside = path("collections/orders/drafts/inside.yaml");
        let documents = &shop.workspace.documents;
        documents.edit_outside(inside, document(request("Inside", "GET")));
        let mut app = open_list(&shop, language, cx);
        app.click_row("Drafts");
        app.click_row("Inside");
        app.click("send");
        app.comes("the answer", |app| app.has(VISUALIZE));
        app.click(VISUALIZE);
        app.comes("the question", |app| app.has(ALLOW));
        for said in [script, counts] {
            assert!(app.says(said), "{said}: {:?}", app.texts());
        }
        app.close();
    }
}

#[gpui_kit::test]
fn a_long_name_of_a_request_leaves_room_for_the_facts_of_the_page(cx: &mut TestAppContext) {
    let (shop, _) = shop_that_draws(Some(page_that_asks_the_cdn()));
    let name = format!("List\u{202e}{} end", " very".repeat(80));
    let mut list = request(&name, "GET");
    SCRIPT.clone_into(&mut list.scripts.after_response);
    let documents = &shop.workspace.documents;
    documents.edit_outside(in_orders("list"), document(list));
    shop.fakes.save(&Settings::default());
    let app = open_as_saved(&shop.fakes, cx);
    app.cx.executor().allow_parking();
    let mut app = enter(&shop, app);
    app.click_row("Orders");
    app.click_row(&name);
    app.click("send");
    app.comes("the answer", |app| app.has(VISUALIZE));
    app.click(VISUALIZE);
    app.comes("the question", |app| app.has(ALLOW));
    let texts = app.texts();
    let about = texts.iter().find(|text| text.contains("Visualize tab of"));
    let about = about.unwrap();
    assert!(about.starts_with("The page in the Visualize tab of List\\u{202e} very"));
    assert!(about.contains("…") && about.contains("very end asks for a file"));
    assert!(about.chars().count() < 130, "{about}");
    assert!(app.says("Let this page connect to cdn.example.test?"));
}

#[gpui_kit::test]
fn a_page_asks_about_three_hosts_and_then_waits_for_the_user(cx: &mut TestAppContext) {
    let hosts: String = (1..=5)
        .map(|number| format!("<img src=\"https://h{number}.example.test/a.png\">"))
        .collect();
    let (shop, _) = shop_that_draws(Some(page(&hosts)));
    let mut app = with_the_question(&shop, "en", cx);
    let asks = |app: &mut Opened<'_>, number: usize| {
        let title = format!("Let this page connect to h{number}.example.test?");
        app.comes("the next host", |app| app.says(&title));
        app.answer(&shop, ALLOW, false);
    };
    for number in 1..=3 {
        asks(&mut app, number);
    }
    app.comes("the three answers", |_| kept(&shop).len() == 3);
    let rest = "This page is not connected to h4.example.test, h5.example.test and parts of it \
                may be missing";
    app.comes("the hosts that are left", |app| app.says(rest));
    assert!(!app.has(ALLOW), "three questions are enough");
    let opened = shop.fakes.pages.opened().pop().unwrap();
    assert_eq!(opened.allowed.len(), 3);

    let next = ("page-hosts", 1_usize);
    assert_eq!(app.label(next), "Choose again");
    app.answer(&shop, next, false);
    asks(&mut app, 4);
    asks(&mut app, 5);
    app.comes("every answer", |_| kept(&shop).len() == 5);
    assert!(!app.has(ALLOW) && !app.says(rest));
    assert!(kept(&shop).iter().all(|(_, is_allowed)| *is_allowed));
}
