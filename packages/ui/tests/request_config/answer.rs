use std::io::ErrorKind;
use std::os::unix::fs::OpenOptionsExt as _;
use std::path::{Path, PathBuf};
use std::process::Command as Program;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::Duration;

use gpui_kit::base::test_support::texts;
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{TestAppContext, px, size};
use pirap_application::ports::{SendError, TestResult, TestVerdict};
use pirap_application::testing::{FakeScripts, FakeSender, answer_to, outcome_of};
use pirap_ui::shared::Command;

use crate::common::Opened;
use crate::common::requests::{self, open_requests};
use crate::common::server::SlowServer;
use crate::common::shop::{Shop, dev};
use crate::{in_orders, open_list, shop, shop_with, wait};

const LIST: &str = "http://shop.test/List";
const PRETTY: usize = 0;
const RAW: usize = 1;
const PREVIEW: usize = 2;
const JSON: &str = r#"{"id":1042}"#;
const PRETTY_JSON: &str = "{\n  \"id\": 1042\n}";

struct Served {
    server: SlowServer,
    shop: Shop,
}

fn served() -> Served {
    let server = SlowServer::default();
    let mut shop = shop(requests::request("List", "GET"));
    shop.fakes.sender = server.sender();
    Served { server, shop }
}

impl Served {
    fn next(&self, content_type: &str, body: impl Into<Vec<u8>>) {
        let (content_type, body) = (content_type.to_owned(), body.into());
        self.server.reply(LIST, move |order| {
            let headers = [("content-type", content_type.as_str())];
            Ok(answer_to(order, 200, &headers, body.clone()))
        });
    }

    fn send<'a>(
        &self,
        content_type: &str,
        body: impl Into<Vec<u8>>,
        cx: &'a mut TestAppContext,
    ) -> Opened<'a> {
        self.next(content_type, body);
        let mut app = open_list(&self.shop, cx);
        app.click("send");
        wait(&mut app, "the answer", |app| app.says("200 OK"));
        app
    }

    fn saved(&self, path: &Path) -> Option<Vec<u8>> {
        self.shop.fakes.files.bytes_saved_at(path)
    }
}

fn target() -> PathBuf {
    PathBuf::from("/made-up/out/response.bin")
}

impl Opened<'_> {
    fn code(&mut self) -> String {
        self.shown_in("Body")
    }

    fn view(&mut self, view: usize) {
        self.click(("switch", view));
    }

    fn is_view(&mut self, view: usize) -> bool {
        self.find(("switch", view)).selected() == Some(true)
    }

    fn note(&mut self) -> Option<String> {
        self.has("answer-note").then(|| self.label("answer-note"))
    }

    fn language(&mut self) -> String {
        self.label("answer-language")
    }

    fn wraps(&mut self) -> bool {
        self.find("answer-wrap").checked() == Some(true)
    }

    fn tab_to_the(&mut self, id: impl Into<gpui_kit::ElementId>) {
        let id = id.into();
        for _ in 0..80 {
            if self.has(id.clone()) && self.is_focused(id.clone()) {
                return;
            }
            self.press("tab");
        }
        panic!("tab does not reach {id:?}: {:?}", self.labels());
    }

    fn save_to(&mut self, path: Option<PathBuf>) {
        assert!(self.cx.did_prompt_for_new_path(), "no place is asked for");
        self.cx.simulate_new_path_selection(|_| path);
        self.settle();
    }
}

#[gpui_kit::test]
fn json_is_shown_pretty_raw_and_has_no_preview_by_mouse(cx: &mut TestAppContext) {
    let served = served();
    let mut app = served.send("application/json", JSON, cx);
    assert!(app.is_view(PRETTY));
    assert_eq!(app.code(), PRETTY_JSON);
    assert_eq!(app.language(), "Language: JSON");
    app.view(RAW);
    assert!(app.is_view(RAW));
    assert_eq!(app.code(), JSON);
    app.view(PREVIEW);
    assert!(app.says("No preview for this body"));
    assert!(app.says("Preview shows pictures and Markdown."));
    for gone in [
        "answer-language",
        "answer-wrap",
        "answer-find",
        "answer-copy",
    ] {
        assert!(!app.has(gone), "{gone} has nothing to work on");
    }
    assert!(app.has("answer-save"));
    app.view(PRETTY);
    assert_eq!(app.code(), PRETTY_JSON);
}

#[gpui_kit::test]
fn the_views_are_reached_and_changed_by_keyboard(cx: &mut TestAppContext) {
    let served = served();
    let mut app = served.send("application/json", JSON, cx);
    app.tab_to_the(("switch", PRETTY));
    app.press("right");
    assert!(app.is_view(RAW));
    assert_eq!(app.code(), JSON);
    app.press("right");
    assert!(app.is_view(PREVIEW));
    assert!(app.says("No preview for this body"));
    app.press("left");
    app.press("left");
    assert!(app.is_view(PRETTY));
    assert_eq!(app.code(), PRETTY_JSON);
}

#[gpui_kit::test]
fn the_language_is_chosen_by_mouse_and_by_keyboard(cx: &mut TestAppContext) {
    let served = served();
    let mut app = served.send("text/plain", JSON, cx);
    assert_eq!(app.language(), "Language: Plain text");
    assert_eq!(app.code(), JSON);
    app.pick("answer-language", 0);
    assert_eq!(app.language(), "Language: JSON");
    assert_eq!(app.code(), PRETTY_JSON);

    app.tab_to_the("answer-language");
    app.press("down");
    app.press("down");
    app.press("enter");
    assert_eq!(app.language(), "Language: XML");
    assert_eq!(app.code(), JSON, "only JSON is formatted");
}

#[gpui_kit::test]
fn json_that_is_not_json_is_shown_as_it_came_and_says_so(cx: &mut TestAppContext) {
    let served = served();
    let broken = "{\"id\": 1042,";
    let mut app = served.send("application/json", broken, cx);
    assert_eq!(app.code(), broken);
    assert_eq!(
        app.note().as_deref(),
        Some("Not valid JSON. Shown as it came.")
    );
    app.view(RAW);
    assert_eq!(app.note(), None);
    app.view(PRETTY);
    assert_eq!(
        app.note().as_deref(),
        Some("Not valid JSON. Shown as it came.")
    );
}

#[gpui_kit::test]
fn wrap_is_switched_by_mouse_and_by_keyboard(cx: &mut TestAppContext) {
    let served = served();
    let mut app = served.send("application/json", JSON, cx);
    let before = app.wraps();
    app.click("answer-wrap");
    assert_eq!(app.wraps(), !before);
    app.view(RAW);
    assert_eq!(app.wraps(), !before, "raw keeps what was chosen");
    app.tab_to_the("answer-wrap");
    app.press("enter");
    assert_eq!(app.wraps(), before);
}

#[gpui_kit::test]
fn find_opens_by_mouse_and_by_keyboard_and_counts(cx: &mut TestAppContext) {
    let served = served();
    let mut app = served.send("application/json", r#"{"sku":"seed","also":"seed"}"#, cx);
    app.click("answer-find");
    assert!(app.is_focused("answer-body-query"));
    app.write("seed");
    assert!(app.says("1 of 2"), "{:?}", app.texts());
    app.press("enter");
    assert!(app.says("2 of 2"));
    app.press("escape");
    assert!(!app.has("answer-body-find"));

    app.tab_to_the("answer-find");
    app.press("enter");
    assert!(app.is_focused("answer-body-query"));
    app.replace("nothing here");
    assert!(app.says("No results"));
}

#[gpui_kit::test]
fn copy_takes_the_text_that_is_shown(cx: &mut TestAppContext) {
    let served = served();
    let mut app = served.send("application/json", JSON, cx);
    app.click("answer-copy");
    assert_eq!(app.clipboard().as_deref(), Some(PRETTY_JSON));
    assert_eq!(app.note().as_deref(), Some("Copied"));
    app.view(RAW);
    assert_eq!(
        app.note(),
        None,
        "the note belongs to the view it was said in"
    );
    app.tab_to_the("answer-copy");
    app.press("enter");
    assert_eq!(app.clipboard().as_deref(), Some(JSON));
    assert_eq!(app.note().as_deref(), Some("Copied"));
}

#[gpui_kit::test]
fn save_writes_the_bytes_that_came_while_pretty_is_shown(cx: &mut TestAppContext) {
    let served = served();
    let came = b"\xef\xbb\xbf{\"id\":1042,\r\n\"name\":\"\xe0\xb8\x81\"}\r\n".to_vec();
    let mut app = served.send("application/json", came.clone(), cx);
    assert!(app.is_view(PRETTY));
    assert_ne!(app.code().as_bytes(), came.as_slice());
    app.click("answer-save");
    app.save_to(Some(target()));
    wait(&mut app, "the file is written", |app| app.note().is_some());
    assert_eq!(served.saved(&target()), Some(came));
    let note = app.note().expect("it is said");
    assert!(note.contains("/made-up/out/response.bin"), "{note}");
}

#[gpui_kit::test]
fn a_cancelled_choice_of_place_writes_nothing(cx: &mut TestAppContext) {
    let served = served();
    let mut app = served.send("application/json", JSON, cx);
    app.tab_to_the("answer-save");
    app.press("enter");
    app.save_to(None);
    assert_eq!(served.shop.fakes.files.last_readers(), None);
    assert_eq!(app.note(), None);
}

#[gpui_kit::test]
fn a_write_that_fails_says_so(cx: &mut TestAppContext) {
    let served = served();
    let mut app = served.send("application/json", JSON, cx);
    let full = pirap_application::ports::ExternalFileError::DiskFull;
    served.shop.fakes.files.fail_next(full);
    app.click("answer-save");
    app.save_to(Some(target()));
    wait(&mut app, "the failure", |app| app.note().is_some());
    let note = app.note().expect("it is said");
    assert!(note.contains("/made-up/out"), "{note}");
    assert!(!note.starts_with("Saved"), "{note}");
    assert_eq!(served.saved(&target()), None);
}

#[gpui_kit::test]
fn an_empty_body_says_so_and_has_no_controls(cx: &mut TestAppContext) {
    let served = served();
    let mut app = served.send("application/json", "", cx);
    assert!(app.says("The response has no body."));
    assert!(app.says("The server sent no content."));
    for gone in [
        "answer-language",
        "answer-wrap",
        "answer-copy",
        "answer-save",
    ] {
        assert!(!app.has(gone), "{gone}");
    }
    assert!(!app.has(("switch", PRETTY)));
}

#[gpui_kit::test]
fn a_binary_body_offers_only_to_save_it(cx: &mut TestAppContext) {
    let served = served();
    let came = vec![b'%', 0, 255, 2];
    let mut app = served.send("application/pdf", came.clone(), cx);
    assert!(app.says("This body is not text"));
    assert!(app.says("application/pdf, 4 B. Save it to a file to open it."));
    for gone in [
        "answer-language",
        "answer-wrap",
        "answer-copy",
        "answer-find",
    ] {
        assert!(!app.has(gone), "{gone}");
    }
    assert!(!app.has(("switch", PRETTY)));
    app.click("answer-save-body");
    app.save_to(Some(target()));
    wait(&mut app, "the file is written", |app| app.note().is_some());
    assert_eq!(served.saved(&target()), Some(came.clone()));

    let second = PathBuf::from("/made-up/out/second.pdf");
    app.tab_to_the("answer-save-body");
    app.press("enter");
    app.save_to(Some(second.clone()));
    wait(&mut app, "the second file", |_| {
        served.saved(&second).is_some()
    });
    assert_eq!(served.saved(&second), Some(came));
}

#[gpui_kit::test]
fn a_picture_is_previewed_and_saved_as_it_came(cx: &mut TestAppContext) {
    let served = served();
    let came = b"\x89PNG\r\n\x1a\n\x00made-up".to_vec();
    let mut app = served.send("image/png", came.clone(), cx);
    assert!(app.is_view(PREVIEW));
    assert!(!app.has("answer-language"));
    app.view(RAW);
    assert!(app.says("This body is not text"));
    app.view(PREVIEW);
    assert!(!app.says("This body is not text"));
    app.click("answer-save");
    app.save_to(Some(target()));
    wait(&mut app, "the file is written", |app| app.note().is_some());
    assert_eq!(served.saved(&target()), Some(came));
}

#[gpui_kit::test]
fn a_picture_made_of_text_can_be_read_too(cx: &mut TestAppContext) {
    let served = served();
    let svg = "<svg xmlns=\"http://www.w3.org/2000/svg\"/>";
    let mut app = served.send("image/svg+xml", svg, cx);
    assert!(app.is_view(PREVIEW));
    assert!(!app.has("answer-language"));
    app.view(RAW);
    assert_eq!(app.code(), svg);
    assert_eq!(app.language(), "Language: XML");
    app.click("answer-copy");
    assert_eq!(app.clipboard().as_deref(), Some(svg));
}

struct Pipe {
    folder: tempfile::TempDir,
    is_opened: Arc<AtomicBool>,
}

impl Pipe {
    fn watched() -> Self {
        const WITHOUT_WAITING: i32 = 4;
        let folder = tempfile::tempdir().expect("a temporary folder");
        let path = folder.path().join("made-up.png");
        let made = Program::new("mkfifo").arg(&path).status();
        assert!(made.expect("mkfifo runs").success());
        let is_opened = Arc::new(AtomicBool::new(false));
        let opened = is_opened.clone();
        thread::spawn(move || {
            while path.exists() {
                let mut writer = std::fs::OpenOptions::new();
                let writer = writer.write(true).custom_flags(WITHOUT_WAITING);
                if writer.open(&path).is_ok() {
                    opened.store(true, Ordering::SeqCst);
                }
                thread::sleep(Duration::from_millis(1));
            }
        });
        Self { folder, is_opened }
    }

    fn path(&self) -> String {
        let path = self.folder.path().join("made-up.png");
        path.display().to_string()
    }

    fn is_opened(&self) -> bool {
        thread::sleep(Duration::from_millis(50));
        self.is_opened.load(Ordering::SeqCst)
    }
}

const IS_SVG: &str = r#"xmlns="http://www.w3.org/2000/svg" width="40" height="30""#;

fn after_the_preview(app: &mut Opened<'_>) {
    wait(app, "the preview", |app| !app.has("answer-drawing"));
}

#[gpui_kit::test]
fn a_file_that_a_picture_names_is_never_opened(cx: &mut TestAppContext) {
    let pipe = Pipe::watched();
    let served = served();
    let path = pipe.path();
    let svg = format!(r#"<svg {IS_SVG}><image href="{path}" width="40" height="30"/></svg>"#);
    let mut app = served.send("image/svg+xml", svg, cx);
    after_the_preview(&mut app);
    assert!(!pipe.is_opened(), "the file was opened");
    assert!(app.has("answer-picture"), "the rest is still drawn");
}

#[gpui_kit::test]
fn a_file_that_a_picture_inside_a_picture_names_is_never_opened(cx: &mut TestAppContext) {
    let pipe = Pipe::watched();
    let served = served();
    let path = pipe.path();
    let inner = format!(
        "%3Csvg xmlns='http://www.w3.org/2000/svg' width='40' height='30'%3E%3Cimage href='{path}' width='40' height='30'/%3E%3C/svg%3E"
    );
    let svg = format!(
        r#"<svg {IS_SVG}><image href="data:image/svg+xml,{inner}" width="40" height="30"/></svg>"#
    );
    let mut app = served.send("image/svg+xml", svg, cx);
    after_the_preview(&mut app);
    assert!(!pipe.is_opened(), "the file was opened");
    assert!(app.has("answer-picture"), "the rest is still drawn");
}

#[gpui_kit::test]
fn a_picture_that_cannot_be_drawn_says_so_and_is_still_read(cx: &mut TestAppContext) {
    let served = served();
    let svg = format!("<svg {IS_SVG}>{}</svg>", "<g>".repeat(3));
    let mut app = served.send("image/svg+xml", svg.clone(), cx);
    after_the_preview(&mut app);
    assert!(
        app.says("This picture cannot be drawn"),
        "{:?}",
        app.texts()
    );
    assert!(!app.has("answer-picture"));
    app.view(RAW);
    assert_eq!(app.code(), svg);
}

#[gpui_kit::test]
fn a_picture_that_claims_to_be_enormous_is_not_decoded(cx: &mut TestAppContext) {
    let served = served();
    let mut app = served.send("image/png", png_header_of(60_000), cx);
    assert!(
        app.says("This picture cannot be drawn"),
        "{:?}",
        app.texts()
    );
    assert!(!app.has("answer-picture"));
    assert!(app.has("answer-save"));
}

fn png_header_of(side: u32) -> Vec<u8> {
    let checked = |kind: &[u8; 4], data: &[u8]| {
        let covered = [kind.as_slice(), data].concat();
        let mut sum = u32::MAX;
        for byte in &covered {
            sum ^= u32::from(*byte);
            for _ in 0..8 {
                sum = (sum >> 1) ^ (0xedb8_8320 * (sum & 1));
            }
        }
        let length = (data.len() as u32).to_be_bytes();
        [length.as_slice(), &covered, &(!sum).to_be_bytes()].concat()
    };
    let side = side.to_be_bytes();
    let header = [side.as_slice(), &side, &[8, 6, 0, 0, 0]].concat();
    [
        b"\x89PNG\r\n\x1a\n".as_slice(),
        &checked(b"IHDR", &header),
        &checked(b"IDAT", b""),
    ]
    .concat()
}

#[gpui_kit::test]
fn markdown_is_read_as_source_and_previewed(cx: &mut TestAppContext) {
    let served = served();
    let source = "# Title\n\nSome words.";
    let mut app = served.send("text/markdown", source, cx);
    assert_eq!(app.code(), source);
    app.view(PREVIEW);
    assert!(app.says("Title"), "{:?}", app.texts());
    assert!(!app.says("# Title"));
    assert!(!app.has("answer-copy"));
}

#[gpui_kit::test]
fn a_new_answer_replaces_the_old_one_in_every_view(cx: &mut TestAppContext) {
    let served = served();
    let mut app = served.send("application/json", JSON, cx);
    app.view(RAW);
    app.click("answer-copy");
    served.shop.fakes.clock.advance_millis(1000);
    served.next("application/json", r#"{"id":7}"#);
    app.click("send");
    wait(&mut app, "the new answer", |app| {
        app.has(("switch", PRETTY)) && app.code().contains('7')
    });
    assert_eq!(app.note(), None);
    app.view(RAW);
    assert_eq!(app.code(), r#"{"id":7}"#);
    app.view(PRETTY);
    assert_eq!(app.code(), "{\n  \"id\": 7\n}");
}

#[gpui_kit::test]
fn the_words_of_the_body_are_thai_when_the_app_is(cx: &mut TestAppContext) {
    let served = served();
    let mut app = served.send("text/plain", JSON, cx);
    app.pick("language", 1);
    assert_eq!(app.label(("switch", PRETTY)), "จัดรูปแบบ");
    assert_eq!(app.label(("switch", RAW)), "ข้อความดิบ");
    assert_eq!(app.label(("switch", PREVIEW)), "ดูตัวอย่าง");
    assert_eq!(app.language(), "ภาษา: ข้อความธรรมดา");
    assert_eq!(app.label("answer-copy"), "คัดลอก body");
    assert_eq!(app.label("answer-save"), "บันทึกเป็นไฟล์");
    assert_eq!(app.label("answer-find"), "ค้นหาใน body");
    app.click("answer-copy");
    assert_eq!(app.note().as_deref(), Some("คัดลอกแล้ว"));
    app.view(PREVIEW);
    assert!(app.says("ไม่มีตัวอย่างสำหรับ body นี้"));
}

fn long_list(bytes: usize) -> String {
    let row = "{\"sku\":\"SEED-1KG\",\"qty\":2},";
    let rows = row.repeat(bytes / row.len() + 1);
    format!("[{}]", rows.trim_end_matches(','))
}

const FORMATTED_APART: usize = 300 * 1024;
const LARGE: usize = 1536 * 1024;

impl Opened<'_> {
    fn copied(&mut self) -> String {
        self.click("answer-copy");
        self.clipboard().unwrap_or_default()
    }

    fn is_formatted(&mut self) -> bool {
        self.has("answer-copy") && self.copied().starts_with("[\n  {")
    }

    fn texts_before_the_formatting(&mut self) -> Vec<String> {
        self.click("answer-language");
        self.cx.update(|window, cx| {
            window.click(("choice", 0_usize), cx);
            window.render_frame(cx);
            gpui_kit::base::test_support::texts(window)
                .iter()
                .map(|text| text.text().to_owned())
                .collect()
        })
    }
}

#[gpui_kit::test]
fn a_long_body_says_it_is_being_formatted_until_it_is(cx: &mut TestAppContext) {
    let served = served();
    let came = long_list(FORMATTED_APART);
    let mut app = served.send("text/plain", came.clone(), cx);
    assert_eq!(app.code(), came);
    let before = app.texts_before_the_formatting();
    let is_waiting = |text: &String| text.starts_with("Formatting ");
    assert!(before.iter().any(is_waiting), "{before:?}");
    wait(&mut app, "the formatted text", |app| app.is_formatted());
    assert!(!app.texts().iter().any(is_waiting));
}

#[gpui_kit::test]
fn a_large_body_is_not_wrapped_and_says_so(cx: &mut TestAppContext) {
    let served = served();
    let came = long_list(LARGE);
    let mut app = served.send("application/json", came.clone(), cx);
    let large = "Large body. Lines are not wrapped.";
    assert_eq!(app.note().as_deref(), Some(large));
    wait(&mut app, "the formatted text", |app| app.is_formatted());
    assert_eq!(app.find("answer-wrap").disabled(), Some(true));
    app.click("answer-wrap");
    assert!(!app.wraps());
    app.view(RAW);
    assert!(app.copied() == came, "raw is what came");
}

#[gpui_kit::test]
fn a_body_over_the_limit_is_only_saved(cx: &mut TestAppContext) {
    let served = served();
    let came = long_list(21 * 1024 * 1024).into_bytes();
    let mut app = served.send("application/json", came.clone(), cx);
    assert!(app.says("This body is too large to show"));
    let about = app.texts();
    let reads_it = |text: &String| text.ends_with("Save it to a file to read it.");
    assert!(about.iter().any(reads_it), "{about:?}");
    for gone in [
        "answer-language",
        "answer-wrap",
        "answer-copy",
        "answer-find",
    ] {
        assert!(!app.has(gone), "{gone}");
    }
    assert!(!app.has(("switch", PRETTY)));
    app.click("answer-save-body");
    app.save_to(Some(target()));
    wait(&mut app, "the file is written", |app| app.note().is_some());
    let saved = served.saved(&target()).expect("the file is there");
    assert!(saved == came, "{} of {} bytes", saved.len(), came.len());
}

fn open_two<'a>(served: &Served, cx: &'a mut TestAppContext) -> Opened<'a> {
    let mut app = open_requests(&served.shop, cx);
    app.click_row("Orders");
    for name in ["List", "Create"] {
        let row = app.row(name);
        app.click_twice(("request", row));
    }
    app.click(("tab", 0_usize));
    app
}

fn served_two() -> Served {
    let server = SlowServer::default();
    let mut shop = requests::shop();
    shop.fakes.sender = server.sender();
    Served { server, shop }
}

#[gpui_kit::test]
fn a_long_body_left_while_formatting_is_formatted_on_its_own_tab(cx: &mut TestAppContext) {
    let served = served_two();
    served.next("text/plain", long_list(FORMATTED_APART));
    let mut app = open_two(&served, cx);
    app.click("send");
    wait(&mut app, "the answer", |app| app.says("200 OK"));
    app.click("answer-language");
    app.cx.update(|window, cx| {
        window.click(("choice", 0_usize), cx);
        window.render_frame(cx);
        window.click(("tab", 1_usize), cx);
    });
    app.settle();
    assert!(!app.says("200 OK"), "the other tab has no answer");
    assert!(!app.has("answer-language"));
    app.click(("tab", 0_usize));
    wait(&mut app, "the answer is back", |app| app.says("200 OK"));
    assert_eq!(app.language(), "Language: JSON");
    wait(&mut app, "the formatted text", |app| app.is_formatted());
}

#[gpui_kit::test]
fn an_answer_stays_with_its_branch(cx: &mut TestAppContext) {
    let served = served_two();
    served.next("application/json", long_list(LARGE));
    let mut app = open_two(&served, cx);
    app.click("send");
    wait(&mut app, "the answer", |app| app.says("200 OK"));
    served.shop.switch_git_to("feature");
    wait(&mut app, "the other branch", |app| !app.says("200 OK"));
    served.shop.switch_git_to("main");
    wait(&mut app, "the first branch", |app| app.says("200 OK"));
    wait(&mut app, "the formatted text", |app| app.is_formatted());
}

#[gpui_kit::test]
fn each_tab_shows_its_own_answer(cx: &mut TestAppContext) {
    const CREATE: &str = "http://shop.test/Create";
    let served = served_two();
    served.next("text/plain", long_list(FORMATTED_APART));
    served.server.answer(CREATE, 201, "{\"id\":7}");
    let mut app = open_two(&served, cx);
    app.click("send");
    wait(&mut app, "the first answer", |app| app.says("200 OK"));
    app.click(("tab", 1_usize));
    served.shop.fakes.clock.advance_millis(1000);
    app.click("send");
    wait(&mut app, "the second answer", |app| app.says("201 Created"));
    assert_eq!(app.copied(), "{\n  \"id\": 7\n}");
    app.click(("tab", 0_usize));
    assert!(app.says("200 OK"));
    assert!(app.copied() == long_list(FORMATTED_APART));
    app.click(("tab", 1_usize));
    assert_eq!(app.copied(), "{\n  \"id\": 7\n}");
}

#[gpui_kit::test]
fn the_draft_state_of_markdown_shows_its_preview(cx: &mut TestAppContext) {
    let served = served();
    let mut app = open_list(&served.shop, cx);
    app.show("req-answer-markdown");
    assert!(app.is_view(PREVIEW));
    assert!(app.says("Order 1042"), "{:?}", app.texts());
}

#[gpui_kit::test]
fn a_save_that_fails_after_another_request_is_shown_names_the_file(cx: &mut TestAppContext) {
    let server = SlowServer::default();
    let mut shop = shop_with(["List", "Create"].map(|name| {
        let place = in_orders(&name.to_lowercase());
        (place, requests::request(name, "GET"))
    }));
    shop.fakes.sender = server.sender();
    let served = Served { server, shop };
    let mut app = served.send("application/json", JSON, cx);
    app.click("answer-save");
    app.click_row("Create");
    let full = pirap_application::ports::ExternalFileError::DiskFull;
    served.shop.fakes.files.fail_next(full);
    app.save_to(Some(target()));
    wait(&mut app, "the failure", |app| {
        let texts = app.texts();
        texts.iter().any(|text| text.contains("response.bin"))
    });
}

#[gpui_kit::test]
fn thai_text_is_read_by_the_charset_the_answer_names(cx: &mut TestAppContext) {
    let served = served();
    let mut app = served.send("text/plain", "", cx);
    let came: &[u8] = &[0xca, 0xc7, 0xd1, 0xca, 0xb4, 0xd5];
    let kinds = [
        "text/plain; charset=tis-620",
        "text/plain; Charset=\"windows-874\"",
        "application/octet-stream; charset='TIS-620'",
    ];
    let mut last = Vec::new();
    for (kind, ending) in kinds.into_iter().zip(*b"123") {
        last = [came, &[ending]].concat();
        served.shop.fakes.clock.advance_millis(1000);
        served.next(kind, last.clone());
        app.click("send");
        let said = format!("สวัสดี{}", char::from(ending));
        wait(&mut app, kind, |app| {
            app.has("answer-copy") && app.code() == said
        });
        assert_eq!(app.note(), None, "{kind}");
        app.click("answer-copy");
        assert_eq!(app.clipboard(), Some(said), "{kind}");
    }
    app.click("answer-save");
    app.save_to(Some(target()));
    wait(&mut app, "the file", |app| app.note().is_some());
    assert_eq!(served.saved(&target()), Some(last));
}

#[gpui_kit::test]
fn a_byte_order_mark_says_the_order_whatever_the_charset_says(cx: &mut TestAppContext) {
    let served = served();
    let app = served.send("text/plain; charset=utf-16", [0xfe, 0xff, 0x00, 0x41], cx);
    let mut app = app;
    assert_eq!(app.code(), "A");
    assert_eq!(app.note(), None);
}

#[gpui_kit::test]
fn bytes_that_the_charset_cannot_read_are_said_in_the_note(cx: &mut TestAppContext) {
    let served = served();
    let mut app = served.send("text/plain; charset=utf-8", [b'a', 0xff], cx);
    assert_eq!(app.code(), "a\u{fffd}");
    let note = app.note().expect("it is said");
    assert!(note.contains("UTF-8"), "{note}");
}

#[gpui_kit::test]
fn each_line_of_ndjson_is_formatted_and_not_called_wrong(cx: &mut TestAppContext) {
    let served = served();
    let came = "{\"id\":1}\n{\"id\":2}\n";
    let mut app = served.send("application/x-ndjson", came, cx);
    assert_eq!(app.code(), "{\n  \"id\": 1\n}\n{\n  \"id\": 2\n}");
    assert_eq!(app.note(), None);
}

#[gpui_kit::test]
fn waiting_names_the_host_of_the_send_while_the_url_is_typed(cx: &mut TestAppContext) {
    let served = served();
    let mut app = open_list(&served.shop, cx);
    app.click("send");
    wait(&mut app, "the send", |app| {
        app.says("Waiting for shop.test:80")
    });
    app.click("url");
    app.replace("http://other.test/List");
    assert_eq!(app.page().request.url, "http://other.test/List");
    let texts = app.texts();
    assert!(app.says("Waiting for shop.test:80"), "{texts:?}");
    served.next("application/json", JSON);
}

#[gpui_kit::test]
fn a_refused_connection_names_the_variable_the_url_starts_with(cx: &mut TestAppContext) {
    let server = SlowServer::default();
    let mut request = requests::request("List", "GET");
    request.url = "{{base_url}}/List".to_owned();
    let mut shop = shop(request);
    shop.fakes.sender = server.sender();
    server.reply("http://localhost:3000/List", |_| {
        Err(SendError::NotConnected {
            address: "localhost:3000".to_owned(),
            kind: ErrorKind::ConnectionRefused,
        })
    });
    let mut app = open_list(&shop, cx);
    app.send(Command::UseEnvironment(Some(dev())));
    app.click("send");
    wait(&mut app, "the failure", |app| {
        app.says("Can't connect to localhost:3000")
    });
    let texts = app.texts();
    assert!(
        app.says(
            "Connection refused. Check that the server is running and that base_url in dev is correct."
        ),
        "{texts:?}"
    );
}

#[gpui_kit::test]
fn a_failed_test_jumps_to_its_line_in_the_script(cx: &mut TestAppContext) {
    let mut request = requests::request("List", "GET");
    request.scripts.after_response = "let a = 1;\ncheck(a);".to_owned();
    let mut shop = shop(request);
    shop.fakes.scripts = Arc::new(FakeScripts::new(|order, _, _| {
        let mut outcome = outcome_of(order);
        outcome.tests = vec![TestResult {
            name: "total adds up".to_owned(),
            verdict: TestVerdict::Failed {
                reason: "expected 2 to equal 1".to_owned(),
                line: Some(2),
            },
        }];
        outcome
    }));
    shop.fakes.sender = Arc::new(FakeSender::new(|order, _| {
        Ok(answer_to(order, 200, &[], b"{}".to_vec()))
    }));
    let mut app = open_list(&shop, cx);
    app.click("send");
    wait(&mut app, "the answer", |app| app.says("200 OK"));
    app.click_label("Tests 0/1");
    app.click_label("Go to line 2");
    app.write("x");
    assert_eq!(
        app.request().scripts.after_response,
        "let a = 1;\nxcheck(a);"
    );
}

fn passed(name: impl Into<String>) -> TestResult {
    TestResult {
        name: name.into(),
        verdict: TestVerdict::Passed,
    }
}

fn failed(name: String) -> TestResult {
    let reason = "expected 2 to equal 1".to_owned();
    let line = Some(1);
    TestResult {
        name,
        verdict: TestVerdict::Failed { reason, line },
    }
}

fn with_results(results: Vec<TestResult>, cx: &mut TestAppContext) -> Opened<'_> {
    let mut request = requests::request("List", "GET");
    request.scripts.after_response = "check();".to_owned();
    let mut shop = shop(request);
    shop.fakes.scripts = Arc::new(FakeScripts::new(move |order, _, _| {
        let mut outcome = outcome_of(order);
        outcome.tests.clone_from(&results);
        outcome
    }));
    shop.fakes.sender = Arc::new(FakeSender::new(|order, _| {
        Ok(answer_to(order, 200, &[], b"{}".to_vec()))
    }));
    let mut app = open_list(&shop, cx);
    app.click("send");
    wait(&mut app, "the answer", |app| app.says("200 OK"));
    app
}

fn results_drawn(app: &mut Opened<'_>) -> Vec<String> {
    let drawn = app.cx.update(|window, _| texts(window));
    let drawn = drawn.iter().map(|text| text.text().to_owned());
    drawn.filter(|text| text.starts_with("test ")).collect()
}

#[gpui_kit::test]
fn only_the_test_results_in_view_are_drawn(cx: &mut TestAppContext) {
    let results = (0..3_000).map(|at| passed(format!("test {at}"))).collect();
    let mut app = with_results(results, cx);
    app.click_label("Tests 3,000/3,000");
    let drawn = results_drawn(&mut app);
    assert!((3..60).contains(&drawn.len()), "{} are drawn", drawn.len());
    assert_eq!(drawn[0], "test 0");

    app.press("tab");
    app.press("end");
    let drawn = results_drawn(&mut app);
    assert!((3..60).contains(&drawn.len()), "{} are drawn", drawn.len());
    assert_eq!(drawn[drawn.len() - 1], "test 2999");
    app.press("home");
    assert_eq!(results_drawn(&mut app)[0], "test 0");
}

#[gpui_kit::test]
fn a_screen_reader_finds_two_test_results_of_one_name(cx: &mut TestAppContext) {
    let mut app = with_results(vec![passed("is ready"), passed("is ready")], cx);
    app.cx.simulate_accessibility_activation();
    app.click_label("Tests 2/2");
    let tree = app.cx.update(|window, _| window.debug_a11y_tree_json());
    let tree = tree.expect("a screen reader listens");
    assert_eq!(tree.matches("is ready, passed").count(), 2, "{tree}");
}

#[gpui_kit::test]
fn the_keyboard_reaches_the_line_of_every_failed_test(cx: &mut TestAppContext) {
    const FAILED: usize = 40;
    let results = (0..FAILED).map(|at| failed(format!("test {at}"))).collect();
    let mut app = with_results(results, cx);
    app.click_label("Tests 0/40");
    app.press("tab");
    let there = (0..FAILED).map(|at| ("tab", at));
    let back = (0..FAILED - 1).rev().map(|at| ("shift-tab", at));
    for (key, at) in there.chain(back) {
        app.press(key);
        let id = ("test-line", at);
        assert!(app.has(id), "{key} does not draw {at}");
        assert!(app.is_focused(id), "{key} passes {at} by");
        assert!(app.find(id).visible(), "{key}: {at} is out of sight");
    }
}

#[gpui_kit::test]
fn the_strip_under_the_body_speaks_the_language_and_counts_the_rest(cx: &mut TestAppContext) {
    let results = (0..3).map(|at| passed(format!("test {at}"))).collect();
    let mut app = with_results(results, cx);
    let english = app.label("answer-strip");
    assert!(english.starts_with("test 0 "), "{english}");
    assert!(english.contains('2'), "{english}");
    app.cx.update(|_, cx| {
        let thai = pirap_domain::LanguageCode::parse("th").expect("the app has Thai");
        pirap_text::speak(pirap_text::Language::of(&thai), cx);
    });
    app.settle();
    let thai = app.label("answer-strip");
    assert!(thai.starts_with("test 0 ") && thai != english, "{thai}");
}

#[gpui_kit::test]
fn each_tab_keeps_the_view_language_and_wrap_of_its_answer(cx: &mut TestAppContext) {
    const CREATE: &str = "http://shop.test/Create";
    let served = served_two();
    served.next("application/json", JSON);
    served.server.answer(CREATE, 201, "{\"id\":7}");
    let mut app = open_two(&served, cx);
    app.click("send");
    wait(&mut app, "the first answer", |app| app.says("200 OK"));
    app.view(RAW);
    app.click("answer-wrap");
    app.click("answer-language");
    app.click(("choice", 0_usize));
    let (language, wraps) = (app.language(), app.wraps());
    app.click(("tab", 1_usize));
    served.shop.fakes.clock.advance_millis(1000);
    app.click("send");
    wait(&mut app, "the second answer", |app| app.says("201 Created"));
    assert!(app.is_view(PRETTY));
    app.click(("tab", 0_usize));
    assert!(app.is_view(RAW));
    assert_eq!(app.language(), language);
    assert_eq!(app.wraps(), wraps);
}

#[gpui_kit::test]
fn the_smallest_window_shows_several_lines_of_an_answer(cx: &mut TestAppContext) {
    let served = served();
    served.next("application/json", JSON);
    let mut app = open_list(&served.shop, cx);
    app.cx.simulate_resize(size(px(900.), px(624.)));
    app.click("send");
    wait(&mut app, "the answer", |app| app.says("200 OK"));
    let shown = f32::from(app.labelled("Body").bounds().size.height);
    assert!(shown >= 100., "{shown}");
}
