#![expect(clippy::unwrap_used, reason = "a failed step of a test should stop it")]

mod common;

use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use common::Opened;
use common::requests::{enter, in_orders, request, shop_with};
use common::shop::Shop;
use gpui_kit::TestAppContext;
use pirap_application::ports::{DocumentStore, PackageCall, ScriptError};
use pirap_application::testing::{FakeScripts, FakeSender, answer_to, outcome_of};
use pirap_domain::{Document, LanguageCode, LockedPackage, PackageChecksum, PackageId, Settings};

const NPM: &str = "https://registry.npmjs.org";
const FIRST: &str = "the code of ajv-formats";
const SECOND: &str = "the code of ajv";

#[derive(Clone, Copy)]
struct Registry {
    size_of_first: Option<u64>,
    size_of_second: Option<u64>,
    promised: &'static str,
    served: &'static str,
    more: usize,
}

const SIZED: Registry = Registry {
    size_of_first: Some(600_000),
    size_of_second: Some(500_000),
    promised: FIRST,
    served: FIRST,
    more: 0,
};

struct Bench {
    shop: Shop,
    arrived: Arc<AtomicUsize>,
    let_go: Arc<AtomicUsize>,
}

fn description(name: &str, content: &str, size: Option<u64>, needs: &str) -> String {
    let checksum = PackageChecksum::of(content.as_bytes()).to_string();
    let size = size.map_or_else(|| "null".to_owned(), |size| size.to_string());
    format!(
        r#"{{"dist-tags":{{"latest":"1.0.0"}},"versions":{{"1.0.0":{{"dist":{{"tarball":"{NPM}/{name}/-/1.0.0.tgz","integrity":"{checksum}","unpackedSize":{size}}},"dependencies":{{{needs}}}}}}}}}"#
    )
}

fn bench(typed: &str, registry: Registry) -> Bench {
    bench_at(typed, registry, true)
}

fn bench_at(typed: &str, registry: Registry, is_before: bool) -> Bench {
    let mut create = request("Create order", "POST");
    let script = format!("pm.require('{typed}')");
    if is_before {
        create.scripts.before_request = script;
    } else {
        create.scripts.after_response = script;
    }
    let mut shop = shop_with([(in_orders("create"), create)]);
    let typed = typed.to_owned();
    shop.fakes.scripts = Arc::new(FakeScripts::new(move |order, host, stop| {
        let mut outcome = outcome_of(order);
        let call = PackageCall {
            typed: typed.clone(),
            line: Some(1),
        };
        outcome.error = host.package(&call, stop).err().map(|refusal| ScriptError {
            fault: refusal.into(),
            line: Some(1),
            column: None,
        });
        outcome
    }));
    let arrived = Arc::new(AtomicUsize::new(0));
    let let_go = Arc::new(AtomicUsize::new(usize::MAX));
    let (counted, gate) = (arrived.clone(), let_go.clone());
    let more = (1..=registry.more).map(|number| format!("part-{number}"));
    let more: Vec<String> = more.collect();
    let needs = std::iter::once("ajv").chain(more.iter().map(String::as_str));
    let needs: Vec<String> = needs.map(|name| format!(r#""{name}":"^1.0.0""#)).collect();
    let mut answers = BTreeMap::from([
        (
            format!("{NPM}/ajv-formats"),
            description(
                "ajv-formats",
                registry.promised,
                registry.size_of_first,
                &needs.join(","),
            ),
        ),
        (
            format!("{NPM}/ajv"),
            description("ajv", SECOND, registry.size_of_second, ""),
        ),
        (
            format!("{NPM}/ajv-formats/-/1.0.0.tgz"),
            registry.served.to_owned(),
        ),
        (format!("{NPM}/ajv/-/1.0.0.tgz"), SECOND.to_owned()),
    ]);
    answers.extend(more.iter().map(|name| {
        let described = description(name, "the code of a part", Some(1000), "");
        (format!("{NPM}/{name}"), described)
    }));
    shop.fakes.sender = Arc::new(FakeSender::new(move |order, stop| {
        if order.url.ends_with(".tgz") {
            let number = counted.fetch_add(1, Ordering::SeqCst);
            while gate.load(Ordering::SeqCst) <= number && !stop.is_stopped() {
                std::thread::sleep(Duration::from_millis(2));
            }
        }
        let (status, body) = match answers.get(&order.url) {
            Some(body) => (200, body.clone()),
            None if order.method == "POST" => (200, String::new()),
            None if order.url.ends_with("/broken") => (500, String::new()),
            None => (404, String::new()),
        };
        Ok(answer_to(order, status, &[], body))
    }));
    Bench {
        shop,
        arrived,
        let_go,
    }
}

fn open_the_request<'a>(bench: &Bench, language: &str, cx: &'a mut TestAppContext) -> Opened<'a> {
    let settings = Settings {
        language: LanguageCode::parse(language).unwrap(),
        ..Settings::default()
    };
    let app = common::open(&bench.shop.fakes, settings, cx);
    app.cx.executor().allow_parking();
    let mut app = enter(&bench.shop, app);
    app.click_row("Orders");
    let row = app.row("Create order");
    app.click(("request", row));
    app
}

fn wait(app: &mut Opened<'_>, what: &str, is_so: impl Fn(&mut Opened<'_>) -> bool) {
    let started = Instant::now();
    loop {
        app.settle();
        if is_so(app) {
            return;
        }
        let is_late = started.elapsed() > Duration::from_secs(20);
        assert!(!is_late, "{what}: {:?}", app.texts());
        std::thread::sleep(Duration::from_millis(2));
    }
}

fn ask(app: &mut Opened<'_>, bench: &Bench) {
    app.click("send");
    wait(app, "the download is asked for", |app| {
        app.has("download-packages")
    });
    bench.shop.fakes.clock.advance_millis(1000);
}

fn posted(bench: &Bench) -> usize {
    let orders = bench.shop.fakes.sender.orders();
    orders.iter().filter(|order| order.method == "POST").count()
}

fn wait_for_the_send(app: &mut Opened<'_>, bench: &Bench) {
    wait(app, "the request is sent", |_| posted(bench) == 1);
    wait(app, "the answer is shown", |app| app.says("200 OK"));
}

fn assert_says(app: &mut Opened<'_>, all: &[&str]) {
    for words in all {
        assert!(app.says(words), "{words}: {:?}", app.texts());
    }
}

#[gpui_kit::test]
fn nothing_is_downloaded_before_the_question_can_be_read(cx: &mut TestAppContext) {
    let bench = bench("npm:ajv-formats@1.0.0", SIZED);
    let mut app = open_the_request(&bench, "en", cx);
    app.click("send");
    wait(&mut app, "the download is asked for", |app| {
        app.has("download-packages")
    });
    app.click("download-packages");
    assert!(app.has("download-packages"));
    bench.shop.fakes.clock.advance_millis(300);
    app.click("download-packages");
    assert!(!app.has("download-packages"));
    wait_for_the_send(&mut app, &bench);
}

#[gpui_kit::test]
fn the_question_names_every_package_and_download_sends_the_request(cx: &mut TestAppContext) {
    let bench = bench("npm:ajv-formats@1.0.0", SIZED);
    let mut app = open_the_request(&bench, "en", cx);
    ask(&mut app, &bench);
    assert_says(
        &mut app,
        &[
            "Download ajv-formats?",
            "This script uses a package that is not on this computer yet",
            "Script",
            "Create order, Pre-request line 1",
            "Version",
            "1.0.0",
            "Source",
            "npm,",
            "registry.npmjs.org",
            "Also needs",
            "ajv 1.0.0",
            "0.5 MB",
            "Size",
            "1.1 MB for all 2 packages",
            "Total",
            "1.1 of 50 MB",
            "The version and the checksum are saved in packages.lock.yaml, and that file is in \
             git. A package cannot read your files or use the internet by itself.",
            "The script stops at this line and the request is not sent.",
            "Only you can answer. AI cannot answer for you.",
            "Waiting for your answer",
        ],
    );
    assert_eq!(app.label("download-packages"), "Download");
    assert_eq!(app.label("refuse-packages"), "Do not download");
    assert!(
        app.is_focused("refuse-packages"),
        "the safe button has focus"
    );
    assert_eq!(bench.arrived.load(Ordering::SeqCst), 0);
    app.press("escape");
    assert!(app.has("download-packages"), "escape does nothing");

    app.click("download-packages");
    wait_for_the_send(&mut app, &bench);
    assert!(!app.has("download-packages"));
    assert_eq!(bench.arrived.load(Ordering::SeqCst), 2);
}

#[gpui_kit::test]
fn a_long_name_of_the_script_leaves_room_for_the_package(cx: &mut TestAppContext) {
    let bench = bench("npm:ajv-formats@1.0.0", SIZED);
    let name = format!("Create\u{202e}{} end", " very".repeat(80));
    let documents = &bench.shop.workspace.documents;
    let mut create = request(&name, "POST");
    create.scripts.before_request = "pm.require('npm:ajv-formats@1.0.0')".to_owned();
    let changed = Document::Request(Box::new(create));
    documents.edit_outside(in_orders("create"), changed);
    let app = common::open(&bench.shop.fakes, Settings::default(), cx);
    app.cx.executor().allow_parking();
    let mut app = enter(&bench.shop, app);
    app.click_row("Orders");
    app.click_row(&name);
    ask(&mut app, &bench);
    let texts = app.texts();
    let said = texts
        .iter()
        .find(|text| text.starts_with("Create\\u{202e} very"));
    let said = said.unwrap_or_else(|| panic!("{texts:?}"));
    assert!(said.ends_with("very end, Pre-request line 1"), "{said}");
    assert!(said.chars().count() < 90, "{said}");
}

#[gpui_kit::test]
fn the_question_is_in_thai_and_the_keyboard_can_say_yes(cx: &mut TestAppContext) {
    let unsized_second = Registry {
        size_of_second: None,
        ..SIZED
    };
    let bench = bench("npm:ajv-formats@1.0.0", unsized_second);
    let mut app = open_the_request(&bench, "th", cx);
    ask(&mut app, &bench);
    assert_says(
        &mut app,
        &[
            "ดาวน์โหลด ajv-formats ไหม?",
            "script นี้ใช้ package ที่ยังไม่มีในเครื่อง",
            "รุ่น",
            "มาจาก",
            "ต้องใช้ด้วย",
            "ไม่บอกขนาด",
            "อย่างน้อย 0.6 MB ทั้ง 2 package",
            "0.6 จาก 50 MB",
            "script หยุดที่บรรทัดนี้ และ request ไม่ถูกส่ง",
        ],
    );
    assert_eq!(app.label("download-packages"), "ดาวน์โหลด");
    assert_eq!(app.label("refuse-packages"), "ไม่ดาวน์โหลด");
    app.press("shift-tab");
    assert!(app.is_focused("download-packages"));
    app.press("enter");
    wait_for_the_send(&mut app, &bench);
    assert_eq!(bench.arrived.load(Ordering::SeqCst), 2);
}

fn tab_reaches(app: &mut Opened<'_>, id: &'static str) -> bool {
    (0..10).any(|_| {
        app.press("tab");
        app.has(id) && app.is_focused(id)
    })
}

fn need_is_in_sight(app: &mut Opened<'_>, number: usize) -> bool {
    let list = app.find("package-needs").bounds();
    let need = app.find(("package-need", number)).bounds();
    need.top() >= list.top() && need.bottom() <= list.bottom()
}

#[gpui_kit::test]
fn a_long_list_of_what_a_package_needs_is_scrolled_by_keyboard(cx: &mut TestAppContext) {
    for (language, label) in [("en", "Also needs"), ("th", "ต้องใช้ด้วย")] {
        let bench = bench("npm:ajv-formats@1.0.0", Registry { more: 9, ..SIZED });
        let mut app = open_the_request(&bench, language, cx);
        ask(&mut app, &bench);
        assert!(app.is_focused("refuse-packages"));
        assert!(tab_reaches(&mut app, "package-needs"), "{:?}", app.labels());
        assert_eq!(app.label("package-needs"), label);
        let last = 9;
        assert!(need_is_in_sight(&mut app, 0));
        assert!(!need_is_in_sight(&mut app, last));
        app.press("down");
        assert!(!need_is_in_sight(&mut app, 0), "down goes on by a row");
        app.press("end");
        assert!(need_is_in_sight(&mut app, last));
        app.press("home");
        assert!(need_is_in_sight(&mut app, 0));
        assert!(tab_reaches(&mut app, "download-packages"), "and leaves it");
    }
}

#[gpui_kit::test]
fn a_short_list_of_what_a_package_needs_is_no_stop_of_tab(cx: &mut TestAppContext) {
    let bench = bench("npm:ajv-formats@1.0.0", SIZED);
    let mut app = open_the_request(&bench, "en", cx);
    ask(&mut app, &bench);
    assert!(!tab_reaches(&mut app, "package-needs"));
}

#[gpui_kit::test]
fn the_download_shows_how_far_it_is_and_which_package_arrives(cx: &mut TestAppContext) {
    for (language, title, first, second, then) in [
        (
            "en",
            "Downloading packages",
            "0 MB of 1.1 MB, package 1 of 2",
            "0.6 MB of 1.1 MB, package 2 of 2",
            "Pirap sends the request once they are downloaded. Press Stop to cancel.",
        ),
        (
            "th",
            "กำลังดาวน์โหลด package",
            "0 MB จาก 1.1 MB, package ที่ 1 จาก 2",
            "0.6 MB จาก 1.1 MB, package ที่ 2 จาก 2",
            "ดาวน์โหลดครบแล้วพิราบจะส่ง request ต่อให้ กด หยุด เพื่อยกเลิก",
        ),
    ] {
        let bench = bench("npm:ajv-formats@1.0.0", SIZED);
        bench.let_go.store(0, Ordering::SeqCst);
        let mut app = open_the_request(&bench, language, cx);
        ask(&mut app, &bench);
        app.click("download-packages");
        wait(&mut app, "the first package", |app| app.says(first));
        assert_says(&mut app, &[title, then]);
        assert!(app.has("package-download"));

        bench.let_go.store(1, Ordering::SeqCst);
        wait(&mut app, "the second package", |app| app.says(second));

        bench.let_go.store(2, Ordering::SeqCst);
        wait_for_the_send(&mut app, &bench);
        assert!(!app.has("package-download"), "{:?}", app.texts());
    }
}

#[gpui_kit::test]
fn stop_ends_a_download_and_says_that_nothing_is_sent(cx: &mut TestAppContext) {
    for (language, title, not_sent, may_be_there) in [
        (
            "en",
            "Stopped",
            "The request was not sent",
            "may have received",
        ),
        ("th", "หยุดแล้ว", "ยังไม่ได้ส่ง request", "อาจได้รับ"),
    ] {
        for is_by_keyboard in [false, true] {
            let bench = bench("npm:ajv-formats@1.0.0", SIZED);
            bench.let_go.store(0, Ordering::SeqCst);
            let mut app = open_the_request(&bench, language, cx);
            ask(&mut app, &bench);
            app.click("download-packages");
            wait(&mut app, "the download", |app| app.has("package-download"));
            bench.shop.fakes.clock.advance_millis(1000);
            if is_by_keyboard {
                app.press("cmd-.");
            } else {
                app.click("send");
            }
            wait(&mut app, "the send is stopped", |app| app.says(title));
            assert!(!app.has("package-download"));
            assert_says(&mut app, &[not_sent]);
            let said = app.texts().join(" ");
            assert!(!said.contains(may_be_there), "{said}");
            assert!(app.has("send-again"));
            assert_eq!(posted(&bench), 0);
            assert_eq!(bench.arrived.load(Ordering::SeqCst), 1);
        }
    }
}

fn lock_the_first(bench: &Bench) {
    let id: PackageId = "npm:ajv-formats@1.0.0".parse().unwrap();
    let locked = LockedPackage {
        checksum: PackageChecksum::of(FIRST.as_bytes()),
        size: 600_000,
        dependencies: BTreeMap::new(),
    };
    let documents = &bench.shop.workspace.documents;
    documents
        .change_package_lock(&|lock| lock.add(id.clone(), locked.clone()))
        .unwrap();
}

fn press_the_button(app: &mut Opened<'_>, id: &'static str) {
    for _ in 0..80 {
        if app.is_focused(id) {
            app.press("enter");
            return;
        }
        app.press("tab");
    }
    panic!("the keyboard does not reach {id}");
}

const BUTTONS: [&str; 3] = ["send-again", "way-out", "open-package-lock"];
const LINE: Option<(&str, &str)> = Some(("Go to line 1", "ไปที่บรรทัด 1"));
const LOCK: Option<(&str, &str)> = Some(("Open packages.lock.yaml", "เปิด packages.lock.yaml"));
const AGAIN: Option<(&str, &str)> = Some(("Try again", "ลองอีกครั้ง"));
const SEND: Option<(&str, &str)> = Some(("Send again", "ส่งอีกครั้ง"));

const OTHER_BYTES: Registry = Registry {
    served: "other bytes",
    ..SIZED
};

#[derive(Clone, Copy)]
enum Asks {
    Nothing,
    AndIsToldNo,
    AndIsToldYes,
}

struct Shown {
    typed: &'static str,
    registry: Registry,
    asks: Asks,
    is_locked: bool,
    buttons: [Option<(&'static str, &'static str)>; 3],
    words: [&'static [&'static str]; 2],
}

fn refused(shown: &Shown, cx: &mut TestAppContext) {
    for (index, language) in ["en", "th"].into_iter().enumerate() {
        let bench = bench(shown.typed, shown.registry);
        if shown.is_locked {
            lock_the_first(&bench);
        }
        let mut app = open_the_request(&bench, language, cx);
        let answer = match shown.asks {
            Asks::Nothing => None,
            Asks::AndIsToldNo => Some("refuse-packages"),
            Asks::AndIsToldYes => Some("download-packages"),
        };
        match answer {
            Some(answer) => {
                ask(&mut app, &bench);
                app.click(answer);
            }
            None => app.click("send"),
        }
        let last = shown.words[index].last().copied().unwrap();
        wait(&mut app, "the refusal", |app| app.says(last));
        assert_says(&mut app, shown.words[index]);
        for (id, wanted) in BUTTONS.into_iter().zip(shown.buttons) {
            let label = app.has(id).then(|| app.label(id));
            let wanted = wanted.map(|(en, th)| [en, th][index].to_owned());
            assert_eq!(label, wanted, "{id} in {language}");
        }
        assert_eq!(posted(&bench), 0);
        let said = app.texts().join(" ");
        assert!(!said.contains("the code of"), "{said}");
    }
}

#[gpui_kit::test]
fn a_download_that_was_declined_says_so(cx: &mut TestAppContext) {
    let shown = Shown {
        typed: "npm:ajv-formats@1.0.0",
        registry: SIZED,
        asks: Asks::AndIsToldNo,
        is_locked: false,
        buttons: [SEND, LINE, None],
        words: [
            &[
                "The request was not sent",
                "The script needs ajv-formats 1.0.0, but it was not downloaded",
                "No files are left on this computer. Send again and Pirap asks again.",
            ],
            &[
                "ไม่ได้ส่ง request",
                "script ต้องใช้ ajv-formats 1.0.0 แต่ยังไม่ได้ดาวน์โหลด",
                "ไม่มีไฟล์ค้างในเครื่อง ส่งอีกครั้งแล้วพิราบจะถามใหม่",
            ],
        ],
    };
    refused(&shown, cx);
}

#[gpui_kit::test]
fn a_file_that_differs_from_the_lock_shows_both_checksums(cx: &mut TestAppContext) {
    let shown = Shown {
        typed: "npm:ajv-formats@1.0.0",
        registry: OTHER_BYTES,
        asks: Asks::AndIsToldYes,
        is_locked: true,
        buttons: [AGAIN, None, LOCK],
        words: [
            &[
                "ajv-formats 1.0.0 is not the same file",
                "The checksum of the downloaded file does not match packages.lock.yaml, so \
                 Pirap deleted the file and did not send the request",
                "Recorded",
                "Received",
                "Try again. If it still differs, ask the person who added this package before \
                 you use it.",
            ],
            &[
                "ajv-formats 1.0.0 ไม่ใช่ไฟล์เดิม",
                "ที่บันทึกไว้",
                "ที่ได้มา",
                "ลองอีกครั้ง ถ้ายังไม่ตรง ให้ถามคนที่เพิ่ม package นี้ก่อนใช้ต่อ",
            ],
        ],
    };
    refused(&shown, cx);
}

#[gpui_kit::test]
fn a_file_that_differs_from_the_registry_does_not_name_the_lock(cx: &mut TestAppContext) {
    let shown = Shown {
        typed: "npm:ajv-formats@1.0.0",
        registry: OTHER_BYTES,
        asks: Asks::AndIsToldYes,
        is_locked: false,
        buttons: [AGAIN, LINE, None],
        words: [
            &[
                "Expected",
                "Try again. If it still differs, do not use this package.",
            ],
            &["ที่ควรได้", "ลองอีกครั้ง ถ้ายังไม่ตรง อย่าใช้ package นี้"],
        ],
    };
    refused(&shown, cx);
}

#[gpui_kit::test]
fn a_name_without_a_version_shows_what_to_write(cx: &mut TestAppContext) {
    let shown = Shown {
        typed: "npm:ajv-formats",
        registry: SIZED,
        asks: Asks::Nothing,
        is_locked: false,
        buttons: [None, LINE, None],
        words: [
            &[
                "Add a version to ajv-formats",
                "Now",
                "npm:ajv-formats",
                "For example",
                "Nothing was downloaded, and the request was not sent",
            ],
            &[
                "ใส่รุ่นของ ajv-formats ก่อน",
                "ตอนนี้",
                "เช่น",
                "ยังไม่ได้ดาวน์โหลดอะไร และไม่ได้ส่ง request",
            ],
        ],
    };
    refused(&shown, cx);
}

#[gpui_kit::test]
fn a_team_package_of_postman_is_named(cx: &mut TestAppContext) {
    let shown = Shown {
        typed: "@team/price-rules",
        registry: SIZED,
        asks: Asks::Nothing,
        is_locked: false,
        buttons: [None, LINE, None],
        words: [
            &[
                "@team/price-rules exists only in Postman",
                "Copy that code into the script, or use a package from npm or jsr instead",
            ],
            &[
                "@team/price-rules อยู่ใน Postman เท่านั้น",
                "คัดลอกโค้ดนั้นมาไว้ใน script หรือใช้ package จาก npm หรือ jsr แทน",
            ],
        ],
    };
    refused(&shown, cx);
}

#[gpui_kit::test]
fn a_package_too_large_for_the_workspace_shows_the_space(cx: &mut TestAppContext) {
    let shown = Shown {
        typed: "npm:ajv-formats@1.0.0",
        registry: Registry {
            size_of_first: Some(53_000_000),
            ..SIZED
        },
        asks: Asks::Nothing,
        is_locked: false,
        buttons: [None, LINE, LOCK],
        words: [
            &[
                "ajv-formats 1.0.0 is too large",
                "All packages of a workspace together can be up to 50 MB",
                "0 MB is in use, and this package with what it needs is 54 MB",
                "54 of 50 MB",
                "Use a smaller package, or stop using one you do not need. Nothing was \
                 downloaded, and the request was not sent.",
            ],
            &[
                "ajv-formats 1.0.0 ใหญ่เกินไป",
                "54 จาก 50 MB",
                "ใช้ package ที่เล็กกว่า หรือเลิกใช้ตัวที่ไม่จำเป็น ยังไม่ได้ดาวน์โหลดอะไร และไม่ได้ส่ง request",
            ],
        ],
    };
    refused(&shown, cx);
}

#[gpui_kit::test]
fn a_package_the_registry_does_not_have_is_named(cx: &mut TestAppContext) {
    let shown = Shown {
        typed: "npm:nothing@1.0.0",
        registry: SIZED,
        asks: Asks::Nothing,
        is_locked: false,
        buttons: [None, LINE, None],
        words: [
            &[
                "nothing was not found",
                "The registry has no package with this name. Check the spelling in the script.",
            ],
            &[
                "ไม่พบ nothing",
                "registry ไม่มี package ชื่อนี้ ตรวจตัวสะกดใน script",
            ],
        ],
    };
    refused(&shown, cx);
}

#[gpui_kit::test]
fn a_registry_that_does_not_answer_can_be_asked_again(cx: &mut TestAppContext) {
    let shown = Shown {
        typed: "npm:broken@1.0.0",
        registry: SIZED,
        asks: Asks::Nothing,
        is_locked: false,
        buttons: [AGAIN, LINE, None],
        words: [
            &[
                "No answer from the registry",
                "Pirap could not get broken, so the request was not sent",
                "The registry answered 500",
            ],
            &[
                "registry ไม่ตอบ",
                "พิราบดาวน์โหลด broken ไม่ได้ และไม่ได้ส่ง request",
                "registry ตอบ 500",
            ],
        ],
    };
    refused(&shown, cx);
}

#[gpui_kit::test]
fn a_package_that_cannot_be_used_says_why(cx: &mut TestAppContext) {
    let shown = Shown {
        typed: "npm:ajv-formats@1.0.0",
        registry: Registry {
            promised: "",
            served: "",
            ..SIZED
        },
        asks: Asks::AndIsToldYes,
        is_locked: false,
        buttons: [None, LINE, None],
        words: [
            &[
                "ajv-formats 1.0.0 cannot be used",
                "Its archive cannot be read",
                "Use another version or another package. The request was not sent.",
            ],
            &[
                "ใช้ ajv-formats 1.0.0 ไม่ได้",
                "อ่านไฟล์ของ package ไม่ได้",
                "ใช้รุ่นอื่นหรือ package อื่น ไม่ได้ส่ง request",
            ],
        ],
    };
    refused(&shown, cx);
}

#[gpui_kit::test]
fn the_buttons_of_a_refusal_work_by_mouse_and_by_keyboard(cx: &mut TestAppContext) {
    for is_by_keyboard in [false, true] {
        let bench = bench("npm:ajv-formats@1.0.0", OTHER_BYTES);
        lock_the_first(&bench);
        let mut app = open_the_request(&bench, "en", cx);
        let act = |app: &mut Opened<'_>, id: &'static str| {
            if is_by_keyboard {
                press_the_button(app, id);
            } else {
                app.click(id);
            }
        };
        ask(&mut app, &bench);
        act(&mut app, "download-packages");
        wait(&mut app, "the refusal", |app| app.has("open-package-lock"));
        act(&mut app, "open-package-lock");
        let opened = app.cx.opened_path().unwrap();
        assert_eq!(
            opened,
            bench.shop.root.as_path().join("pirap/packages.lock.yaml")
        );
        bench.shop.fakes.clock.advance_millis(1000);
        act(&mut app, "send-again");
        wait(&mut app, "the question again", |app| {
            app.has("refuse-packages")
        });
        bench.shop.fakes.clock.advance_millis(1000);
        act(&mut app, "refuse-packages");
        wait(&mut app, "the refusal", |app| app.has("way-out"));
        act(&mut app, "way-out");
        assert!(app.says("Pre-request"), "{:?}", app.texts());
    }
}

#[gpui_kit::test]
fn a_refusal_after_the_answer_is_told_beside_the_tests(cx: &mut TestAppContext) {
    for (language, said) in [
        ("en", "ajv-formats 1.0.0 was not downloaded"),
        ("th", "ไม่ได้ดาวน์โหลด ajv-formats 1.0.0"),
    ] {
        let bench = bench_at("npm:ajv-formats@1.0.0", SIZED, false);
        let mut app = open_the_request(&bench, language, cx);
        app.click("send");
        wait(&mut app, "the registry is asked about first", |app| {
            app.has("approve-host")
        });
        let asked_for = |bench: &Bench| {
            let orders = bench.shop.fakes.sender.orders();
            orders
                .iter()
                .filter(|order| order.url.starts_with(NPM))
                .count()
        };
        assert_eq!(asked_for(&bench), 0, "nothing goes out before the yes");
        bench.shop.fakes.clock.advance_millis(1000);
        app.click("approve-host");
        wait(&mut app, "the download is asked for", |app| {
            app.has("download-packages")
        });
        app.click("refuse-packages");
        wait(&mut app, "the answer", |app| app.says("200 OK"));
        app.click("answer-parts-3");
        assert_says(&mut app, &[said]);
    }
}
