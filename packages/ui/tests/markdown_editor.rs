mod common;

use std::time::Instant;

use gpui_kit::test::{TestQueryExt as _, TestWindowExt as _};
use gpui_kit::{Keystroke, TestAppContext};
use pirap_application::ports::DocumentStore as _;
use pirap_domain::{DocPath, Document, Group};

use common::requests::{document, enter, in_orders, open_requests, path, request};
use common::shop::Shop;
use common::{Opened, open_as_saved};

const TEXT: &str = "say word now\nnext";
const WRITE: usize = 0;
const SIDE_BY_SIDE: usize = 1;
const RESULT: usize = 2;
const LONG: usize = 200 * 1024;
const PART: &str = "## Answers\n\nCreates an order from the **cart**. ต้องล็อกอินก่อนส่ง ไม่อย่างนั้นได้ `401`\n\n\
    | Status | Meaning |\n| --- | --- |\n| `201` | สร้างคำสั่งซื้อแล้ว |\n\n- [x] dev\n- [ ] staging\n\n";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Of {
    Request,
    Collection,
    Folder,
}

const EACH: [Of; 3] = [Of::Request, Of::Collection, Of::Folder];

struct Tool {
    with_a_selection: &'static str,
    without_one: &'static str,
    key: Option<&'static str>,
}

const fn tool(with_a_selection: &'static str, without_one: &'static str) -> Tool {
    Tool {
        with_a_selection,
        without_one,
        key: None,
    }
}

const fn tool_with_a_key(
    key: &'static str,
    with_a_selection: &'static str,
    without_one: &'static str,
) -> Tool {
    Tool {
        with_a_selection,
        without_one,
        key: Some(key),
    }
}

const TABLE: &str = "say word now\n\n| Name | Meaning |\n| --- | --- |\n|  |  |\n\nnext";

const TOOLS: [Tool; 11] = [
    tool("# say word now\nnext", "# say word now\nnext"),
    tool_with_a_key(
        "cmd-b",
        "say **word** now\nnext",
        "say **text**word now\nnext",
    ),
    tool_with_a_key("cmd-i", "say *word* now\nnext", "say *text*word now\nnext"),
    tool_with_a_key("cmd-e", "say `word` now\nnext", "say `code`word now\nnext"),
    tool("- say word now\nnext", "- say word now\nnext"),
    tool("1. say word now\nnext", "1. say word now\nnext"),
    tool("- [ ] say word now\nnext", "- [ ] say word now\nnext"),
    tool("> say word now\nnext", "> say word now\nnext"),
    tool_with_a_key(
        "cmd-k",
        "say [word](https://) now\nnext",
        "say [text](https://)word now\nnext",
    ),
    tool(TABLE, TABLE),
    tool(
        "```\nsay word now\n```\nnext",
        "say word now\n\n```\n\n```\n\nnext",
    ),
];

impl Of {
    fn file(self) -> DocPath {
        match self {
            Self::Request => in_orders("list"),
            Self::Collection => path("collections/orders/collection.yaml"),
            Self::Folder => path("collections/orders/refunds/folder.yaml"),
        }
    }

    fn saved_docs(self, shop: &Shop) -> String {
        let loaded = shop.workspace.documents.load(&self.file());
        match loaded.expect("the document is there").document {
            Document::Request(request) => request.docs,
            Document::Collection(group) | Document::Folder(group) => group.docs,
            other => panic!("it has no docs: {other:?}"),
        }
    }

    fn open_docs(self, app: &mut Opened<'_>) {
        let (row, tab) = match self {
            Self::Request => ("List", "request-section-6"),
            Self::Collection => ("Orders", "group-section-0"),
            Self::Folder => ("Refunds", ""),
        };
        app.click_row(row);
        let tab = match self {
            Self::Folder => app.docs_tab_of_a_folder(),
            Self::Request | Self::Collection => tab.to_owned(),
        };
        app.click(tab);
    }
}

fn shop_with_docs(docs: &str) -> Shop {
    let group = |name: &str| Group {
        name: name.to_owned(),
        docs: docs.to_owned(),
        ..Group::default()
    };
    let mut list = request("List", "GET");
    docs.clone_into(&mut list.docs);
    Shop::with([
        (Of::Collection.file(), Document::Collection(group("Orders"))),
        (Of::Folder.file(), Document::Folder(group("Refunds"))),
        (Of::Request.file(), document(list)),
    ])
}

fn open_the_editor<'a>(shop: &Shop, of: Of, cx: &'a mut TestAppContext) -> Opened<'a> {
    let app = open_requests(shop, cx);
    edit(app, of)
}

fn edit(mut app: Opened<'_>, of: Of) -> Opened<'_> {
    if app.label(("row-arrow", 0_usize)).starts_with("Expand") {
        app.click_arrow("Orders");
    }
    of.open_docs(&mut app);
    app.click("docs-edit");
    assert!(app.has("docs-editor-tools"), "{of:?}");
    app
}

impl Opened<'_> {
    fn docs_tab_of_a_folder(&mut self) -> String {
        let mut tabs = (0..9_usize).map(|tab| format!("group-section-{tab}"));
        let docs =
            tabs.find(|tab| self.has(tab.clone()) && self.label(tab.clone()).starts_with("Docs"));
        docs.unwrap_or_else(|| panic!("no Docs in {:?}", self.labels()))
    }

    fn docs(&mut self) -> String {
        self.page().request.docs
    }

    fn select_the_word(&mut self, is_selected: bool) {
        self.press("cmd-up");
        for _ in 0..4 {
            self.press("right");
        }
        if is_selected {
            for _ in 0..4 {
                self.press("shift-right");
            }
        }
    }

    fn goes_back_in_one_step(&mut self, wanted: &str, what: &str) {
        assert_eq!(self.docs(), wanted, "{what}");
        self.press("cmd-z");
        assert_eq!(self.docs(), TEXT, "{what}: one step takes it all back");
    }

    fn shown(&mut self) -> Vec<String> {
        let texts = self.texts().into_iter();
        texts.map(|text| text.replace('\u{200b}', "")).collect()
    }

    fn shows(&mut self, words: &str) -> bool {
        self.shown().iter().any(|text| text == words)
    }

    fn view(&mut self, view: usize) {
        self.click(("switch", view));
        assert_eq!(self.find(("switch", view)).selected(), Some(true));
    }

    fn reach_the_toolbar(&mut self) {
        self.press("escape");
        for _ in 0..20 {
            let tools = (0..TOOLS.len()).map(|tool| ("markdown-tool", tool));
            if tools.into_iter().any(|tool| self.is_focused(tool)) {
                return;
            }
            self.press("shift-tab");
        }
        panic!(
            "the keyboard does not reach the toolbar: {:?}",
            self.labels()
        );
    }

    fn save(&mut self) {
        self.press("cmd-s");
        self.wait_until("the docs are saved", |app| {
            app.settle();
            app.page().item.draft.is_none()
        });
    }
}

#[gpui_kit::test]
fn every_button_writes_its_markdown_and_one_undo_takes_it_back(cx: &mut TestAppContext) {
    for of in EACH {
        let shop = shop_with_docs(TEXT);
        let mut app = open_the_editor(&shop, of, cx);
        for (place, tool) in TOOLS.iter().enumerate() {
            for (is_selected, wanted) in [(true, tool.with_a_selection), (false, tool.without_one)]
            {
                app.select_the_word(is_selected);
                app.click(("markdown-tool", place));
                app.goes_back_in_one_step(wanted, &format!("{of:?} {place} {is_selected}"));
            }
        }
        app.close();
    }
}

#[gpui_kit::test]
fn every_shortcut_writes_its_markdown_and_one_undo_takes_it_back(cx: &mut TestAppContext) {
    for of in EACH {
        let shop = shop_with_docs(TEXT);
        let mut app = open_the_editor(&shop, of, cx);
        for tool in &TOOLS {
            let Some(key) = tool.key else { continue };
            for (is_selected, wanted) in [(true, tool.with_a_selection), (false, tool.without_one)]
            {
                app.select_the_word(is_selected);
                app.press(key);
                app.goes_back_in_one_step(wanted, &format!("{of:?} {key} {is_selected}"));
            }
        }
        app.close();
    }
}

#[gpui_kit::test]
fn the_keyboard_reaches_every_button_of_the_toolbar(cx: &mut TestAppContext) {
    for of in EACH {
        let shop = shop_with_docs(TEXT);
        let mut app = open_the_editor(&shop, of, cx);
        for (place, tool) in TOOLS.iter().enumerate() {
            app.select_the_word(true);
            app.reach_the_toolbar();
            app.press("home");
            for _ in 0..place {
                app.press("right");
            }
            assert!(app.is_focused(("markdown-tool", place)), "{of:?} {place}");
            app.press("space");
            app.goes_back_in_one_step(tool.with_a_selection, &format!("{of:?} {place}"));
        }
        app.close();
    }
}

#[gpui_kit::test]
fn thai_is_written_letter_by_letter_and_each_step_goes_back(cx: &mut TestAppContext) {
    const THAI: &str = "ที่อยู่ร้าน กุ้ง";
    for of in EACH {
        let shop = shop_with_docs(TEXT);
        let mut app = open_the_editor(&shop, of, cx);
        app.press("cmd-a");
        for letter in THAI.chars() {
            app.write(&letter.to_string());
        }
        assert_eq!(app.docs(), THAI, "{of:?}");
        app.press("cmd-a");
        app.press("cmd-b");
        assert_eq!(app.docs(), format!("**{THAI}**"), "{of:?}");
        app.press("cmd-z");
        assert_eq!(app.docs(), THAI, "{of:?}");
        app.view(RESULT);
        assert!(app.shows(THAI), "{of:?}: {:?}", app.shown());
        app.view(WRITE);
        app.save();
        assert_eq!(of.saved_docs(&shop), THAI);
        app.close();
    }
}

#[gpui_kit::test]
fn the_three_views_show_the_newest_text(cx: &mut TestAppContext) {
    for of in EACH {
        let shop = shop_with_docs("# Title\n\nold");
        let mut app = open_the_editor(&shop, of, cx);
        assert!(!app.has("docs-editor-result"), "{of:?}");
        app.press("cmd-down");
        app.write("er");

        app.view(SIDE_BY_SIDE);
        assert!(app.has("docs-editor-tools") && app.has("docs-editor-result"));
        assert!(app.shows("older"), "{of:?}: {:?}", app.shown());
        app.view(RESULT);
        assert!(!app.has("docs-editor-tools"), "{of:?}");
        assert!(app.shows("older"), "{of:?}: {:?}", app.shown());

        app.press("left");
        assert!(app.has("docs-editor-tools") && app.has("docs-editor-result"));
        app.press("left");
        assert!(app.has("docs-editor-tools") && !app.has("docs-editor-result"));
        assert_eq!(app.docs(), "# Title\n\nolder", "{of:?}");
        app.close();
    }
}

fn long_docs() -> String {
    PART.repeat(LONG / PART.len() + 1)
}

#[gpui_kit::test]
fn a_document_of_200_kb_is_saved_and_opened_again_byte_for_byte(cx: &mut TestAppContext) {
    let long = long_docs();
    assert!(long.len() >= LONG);
    for of in EACH {
        let shop = shop_with_docs(&long);
        let mut app = open_the_editor(&shop, of, cx);
        app.press("cmd-down");
        app.write("ท้าย\t \u{1f54a}\n\n");
        let expected = format!("{long}ท้าย\t \u{1f54a}\n\n");
        assert!(app.docs() == expected, "{of:?}: what is typed is there");
        app.save();
        app.close();
        assert!(of.saved_docs(&shop) == expected, "{of:?}: the file has it");

        let again = enter(&shop, open_as_saved(&shop.fakes, cx));
        let mut again = edit(again, of);
        assert!(again.docs() == expected, "{of:?}: it opens as it was");
        again.press("cmd-up");
        again.write("x");
        assert!(again.docs() == format!("x{expected}"), "{of:?}");
        again.press("cmd-z");
        assert!(again.docs() == expected, "{of:?}");
        again.close();
    }
}

const FRAME: f64 = 16.7;
const WARM_UP: usize = 20;
const LETTERS: usize = if cfg!(debug_assertions) { 20 } else { 200 };

fn time_of_a_letter(app: &mut Opened<'_>, letter: usize) -> f64 {
    let key = if letter % 6 == 5 { "space" } else { "a" };
    let key = Keystroke::parse(key).expect("a key").with_simulated_ime();
    let started = Instant::now();
    app.cx.update(|window, cx| {
        window.dispatch_keystroke(key, cx);
        window.draw(cx).clear(cx);
    });
    started.elapsed().as_secs_f64() * 1000.
}

#[test]
fn typing_in_a_document_of_200_kb_keeps_up_with_the_screen() {
    let long = long_docs();
    let mut too_slow = Vec::new();
    for of in EACH {
        for (place, key) in [("start", "cmd-up"), ("end", "cmd-down")] {
            let mut cx = TestAppContext::single();
            let shop = shop_with_docs(&long);
            let mut app = open_the_editor(&shop, of, &mut cx);
            app.press(key);
            let mut times = Vec::new();
            for letter in 0..WARM_UP + LETTERS {
                let time = time_of_a_letter(&mut app, letter);
                if letter >= WARM_UP {
                    times.push(time);
                }
                if letter % 40 == 0 {
                    app.settle();
                }
            }
            app.settle();
            assert_eq!(app.docs().len(), long.len() + WARM_UP + LETTERS, "{of:?}");
            times.sort_by(f64::total_cmp);
            let p95 = times[times.len() * 95 / 100];
            println!("{of:?}, {place}: p95 {p95:.2} ms, budget {FRAME} ms");
            if p95 > FRAME {
                too_slow.push((of, place, p95));
            }
            app.close();
            cx.quit();
        }
    }
    assert!(
        cfg!(debug_assertions) || too_slow.is_empty(),
        "{too_slow:?}"
    );
}
