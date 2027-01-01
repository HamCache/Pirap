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
use pirap_application::ports::{PackageCall, ScriptError};
use pirap_application::testing::{FakeScripts, FakeSender, answer_to, outcome_of};
use pirap_domain::{LanguageCode, PackageChecksum, Settings};

const NPM: &str = "https://registry.npmjs.org";
const FIRST: &str = "the code of ajv-formats";
const SECOND: &str = "the code of ajv";

#[derive(Clone, Copy)]
struct Registry {
    size_of_first: Option<u64>,
    size_of_second: Option<u64>,
}

const SIZED: Registry = Registry {
    size_of_first: Some(600_000),
    size_of_second: Some(500_000),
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
    let mut create = request("Create order", "POST");
    create.scripts.before_request = format!("pm.require('{typed}')");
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
    let answers = BTreeMap::from([
        (
            format!("{NPM}/ajv-formats"),
            description(
                "ajv-formats",
                FIRST,
                registry.size_of_first,
                r#""ajv":"^1.0.0""#,
            ),
        ),
        (
            format!("{NPM}/ajv"),
            description("ajv", SECOND, registry.size_of_second, ""),
        ),
        (format!("{NPM}/ajv-formats/-/1.0.0.tgz"), FIRST.to_owned()),
        (format!("{NPM}/ajv/-/1.0.0.tgz"), SECOND.to_owned()),
    ]);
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
            "From",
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
fn stop_ends_a_download_and_nothing_is_sent(cx: &mut TestAppContext) {
    for is_by_keyboard in [false, true] {
        let bench = bench("npm:ajv-formats@1.0.0", SIZED);
        bench.let_go.store(0, Ordering::SeqCst);
        let mut app = open_the_request(&bench, "en", cx);
        ask(&mut app, &bench);
        app.click("download-packages");
        wait(&mut app, "the download", |app| app.has("package-download"));
        bench.shop.fakes.clock.advance_millis(1000);
        if is_by_keyboard {
            app.press("cmd-.");
        } else {
            app.click("send");
        }
        wait(&mut app, "the send is stopped", |app| {
            app.says("Stopped")
        });
        assert!(!app.has("package-download"));
        assert_eq!(posted(&bench), 0);
        assert_eq!(bench.arrived.load(Ordering::SeqCst), 1);
    }
}
