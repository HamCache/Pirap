#![expect(clippy::unwrap_used, reason = "a failed step of a test should stop it")]

mod common;

use std::sync::Arc;
use std::time::{Duration, Instant};

use common::Opened;
use common::requests::{enter, in_orders, path, request, shop_with};
use common::shop::Shop;
use gpui_kit::TestAppContext;
use pirap_application::ports::{
    AppStore, DocumentStore, ScriptError, ScriptFault, StopSwitch, VaultCall, VaultRefusal,
    VaultUse,
};
use pirap_application::testing::{FakeScripts, outcome_of};
use pirap_domain::{Document, LanguageCode, SecretValue, Settings};

fn shop(before: bool, wanted: VaultUse) -> Shop {
    let mut create = request("Create order", "POST");
    let script = "await pm.vault.get(\"signing_key\")".to_owned();
    if before {
        create.scripts.before_request = script;
    } else {
        create.scripts.after_response = script;
    }
    let mut shop = shop_with([(in_orders("create"), create)]);
    shop.fakes.scripts = Arc::new(FakeScripts::new(move |order, host, stop| {
        let mut outcome = outcome_of(order);
        let call = VaultCall {
            name: "signing_key".to_owned(),
            wanted: wanted.clone(),
            line: Some(2),
        };
        outcome.error = host
            .use_the_vault(&call, stop)
            .err()
            .map(|refusal| ScriptError {
                fault: match refusal {
                    VaultRefusal::NotAllowed => ScriptFault::VaultNotAllowed,
                    VaultRefusal::Stopped => ScriptFault::Stopped,
                    VaultRefusal::Failed(why) => ScriptFault::Thrown(why),
                },
                line: Some(2),
                column: None,
            });
        outcome
    }));
    shop.workspace
        .documents
        .change_vault(&|values| {
            values.insert("signing_key".to_owned(), SecretValue::new("made-up-key"));
        })
        .unwrap();
    shop
}

fn open_the_request<'a>(shop: &Shop, language: &str, cx: &'a mut TestAppContext) -> Opened<'a> {
    let settings = Settings {
        language: LanguageCode::parse(language).unwrap(),
        ..Settings::default()
    };
    let app = common::open(&shop.fakes, settings, cx);
    app.cx.executor().allow_parking();
    let mut app = enter(shop, app);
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

fn sent(shop: &Shop) -> usize {
    shop.fakes.sender.orders().len()
}

fn allowed(shop: &Shop) -> usize {
    let store = &shop.fakes.app;
    store.collections_with_the_vault(&shop.root).unwrap().len()
}

fn approve_the_host_and_send(app: &mut Opened<'_>, shop: &Shop) {
    wait(app, "the host is asked for", |app| app.has("approve-host"));
    shop.fakes.clock.advance_millis(1000);
    app.click("approve-host");
    wait(app, "the request is sent", |_| sent(shop) == 1);
}

fn ask(app: &mut Opened<'_>, shop: &Shop) {
    app.click("send");
    wait(app, "the vault is asked for", |app| app.has("allow-vault"));
    shop.fakes.clock.advance_millis(1000);
}

#[gpui_kit::test]
fn the_question_says_who_wants_what_and_allowing_it_sends(cx: &mut TestAppContext) {
    let shop = shop(true, VaultUse::Read);
    let mut app = open_the_request(&shop, "en", cx);
    ask(&mut app, &shop);
    for words in [
        "Let the scripts of Orders use the vault?",
        "The vault keeps the secrets of this workspace, on this computer only",
        "Collection",
        "Orders",
        "Script",
        "Create order, Pre-request line 2",
        "Wants to",
        "Read",
        "signing_key",
        "Every script in Orders can read, write and delete every value in the vault. \
         Pirap does not ask again.",
        "The script stops at this line and the request is not sent. Pirap asks again next time.",
        "Only you can answer. AI cannot answer for you.",
        "Waiting for your answer",
        "The request has not been sent",
    ] {
        assert!(app.says(words), "{words}: {:?}", app.texts());
    }
    assert_eq!(app.label("allow-vault"), "Allow Orders");
    assert_eq!(app.label("refuse-vault"), "Do not allow");
    assert!(app.is_focused("refuse-vault"), "the safe button has focus");
    assert_eq!(sent(&shop), 0);

    app.click("allow-vault");
    approve_the_host_and_send(&mut app, &shop);
    assert!(!app.has("allow-vault"));
    assert_eq!(allowed(&shop), 1);
}

#[gpui_kit::test]
fn the_question_is_asked_in_thai(cx: &mut TestAppContext) {
    let shop = shop(true, VaultUse::Delete);
    let mut app = open_the_request(&shop, "th", cx);
    ask(&mut app, &shop);
    for words in [
        "ให้ script ของ Orders ใช้ vault ไหม?",
        "vault คือที่เก็บค่าลับของ workspace นี้ อยู่ในเครื่องนี้เท่านั้น",
        "Create order, Pre-request บรรทัด 2",
        "ต้องการ",
        "ลบค่า",
        "script หยุดที่บรรทัดนี้ และ request ไม่ถูกส่ง ครั้งหน้าพิราบถามใหม่",
        "มีแต่คุณที่ตอบได้ AI ตอบแทนไม่ได้",
        "รอคุณตอบ",
        "request ยังไม่ถูกส่ง",
    ] {
        assert!(app.says(words), "{words}: {:?}", app.texts());
    }
    assert_eq!(app.label("allow-vault"), "อนุญาต Orders");
    assert_eq!(app.label("refuse-vault"), "ไม่อนุญาต");
}

#[gpui_kit::test]
fn the_keyboard_allows_and_refuses(cx: &mut TestAppContext) {
    let shop = shop(true, VaultUse::Read);
    let mut app = open_the_request(&shop, "en", cx);
    ask(&mut app, &shop);
    app.press("enter");
    wait(&mut app, "the script ends", |app| !app.says("Sending"));
    assert!(!app.has("allow-vault"));
    assert_eq!((sent(&shop), allowed(&shop)), (0, 0));

    shop.fakes.clock.advance_millis(1000);
    ask(&mut app, &shop);
    app.press("shift-tab");
    assert!(app.is_focused("allow-vault"));
    app.press("enter");
    approve_the_host_and_send(&mut app, &shop);
    assert_eq!(allowed(&shop), 1);
}

#[gpui_kit::test]
fn the_vault_cannot_be_allowed_before_the_question_can_be_read(cx: &mut TestAppContext) {
    let shop = shop(true, VaultUse::Read);
    let mut app = open_the_request(&shop, "en", cx);
    app.click("send");
    wait(&mut app, "the vault is asked for", |app| {
        app.has("allow-vault")
    });
    app.click("allow-vault");
    assert!(app.has("allow-vault"));
    assert_eq!(allowed(&shop), 0);
    shop.fakes.clock.advance_millis(300);
    app.click("allow-vault");
    assert!(!app.has("allow-vault"));
    approve_the_host_and_send(&mut app, &shop);
    assert_eq!(allowed(&shop), 1);
}

#[gpui_kit::test]
fn a_question_goes_away_with_the_script_that_asked(cx: &mut TestAppContext) {
    let mut shop = shop(true, VaultUse::Read);
    let of_the_script = StopSwitch::default();
    let given_to_the_script = of_the_script.clone();
    shop.fakes.scripts = Arc::new(FakeScripts::new(move |order, host, stop| {
        let call = VaultCall {
            name: "signing_key".to_owned(),
            wanted: VaultUse::Read,
            line: Some(2),
        };
        assert!(host.use_the_vault(&call, &given_to_the_script).is_err());
        while !stop.is_stopped() {
            std::thread::sleep(Duration::from_millis(2));
        }
        outcome_of(order)
    }));
    let mut app = open_the_request(&shop, "en", cx);
    ask(&mut app, &shop);
    of_the_script.stop();
    wait(&mut app, "the question is gone", |app| {
        !app.has("allow-vault")
    });
    assert_eq!(app.label("send"), "Stop", "the send still runs");
    app.press("cmd-.");
    assert_eq!((sent(&shop), allowed(&shop)), (0, 0));
}

#[gpui_kit::test]
fn escape_answers_nothing_and_stop_is_no(cx: &mut TestAppContext) {
    let shop = shop(true, VaultUse::Read);
    let mut app = open_the_request(&shop, "en", cx);
    ask(&mut app, &shop);
    app.press("escape");
    assert!(app.has("allow-vault"));
    app.press("cmd-.");
    assert!(!app.has("allow-vault"));
    assert!(app.says("Stopped"));
    wait(&mut app, "the script ends", |_| {
        shop.fakes.scripts.ran().len() == 1
    });
    assert_eq!((sent(&shop), allowed(&shop)), (0, 0));
}

#[gpui_kit::test]
fn a_question_after_the_answer_says_the_old_value_stays(cx: &mut TestAppContext) {
    let write = VaultUse::Write(SecretValue::new("made-up-new"));
    let shop = shop(false, write);
    let mut app = open_the_request(&shop, "en", cx);
    ask(&mut app, &shop);
    for words in [
        "Create order, Post-response line 2",
        "Replace",
        "The script stops at this line and the old value stays. Pirap asks again next time.",
    ] {
        assert!(app.says(words), "{words}: {:?}", app.texts());
    }
    assert!(!app.says("Waiting for your answer"));
    assert_eq!(sent(&shop), 1);
    app.click("refuse-vault");
    wait(&mut app, "the answer is shown", |app| app.says("200 OK"));
    assert_eq!(allowed(&shop), 0);
}

#[gpui_kit::test]
fn a_refused_send_says_so_and_offers_to_send_again(cx: &mut TestAppContext) {
    let shop = shop(true, VaultUse::Read);
    let mut app = open_the_request(&shop, "en", cx);
    ask(&mut app, &shop);
    app.click("refuse-vault");
    wait(&mut app, "the refusal is shown", |app| {
        app.has("send-again")
    });
    for words in [
        "The request was not sent",
        "You did not allow the vault, so the script stopped at line 2 of Pre-request",
        "Send again and Pirap asks again",
    ] {
        assert!(app.says(words), "{words}: {:?}", app.texts());
    }
    assert!(!app.says("the script may not use the vault"));
    assert_eq!(app.label("way-out"), "Go to line 2");

    app.click("way-out");
    assert!(app.says("Pre-request"), "{:?}", app.texts());
    shop.fakes.clock.advance_millis(1000);
    app.click("send-again");
    wait(&mut app, "the vault is asked for again", |app| {
        app.has("allow-vault")
    });
}

#[gpui_kit::test]
fn a_refused_send_says_so_in_thai(cx: &mut TestAppContext) {
    let shop = shop(true, VaultUse::Read);
    let mut app = open_the_request(&shop, "th", cx);
    ask(&mut app, &shop);
    app.click("refuse-vault");
    wait(&mut app, "the refusal is shown", |app| {
        app.has("send-again")
    });
    for words in [
        "ไม่ได้ส่ง request",
        "คุณไม่อนุญาตให้ใช้ vault script จึงหยุดที่ Pre-request บรรทัด 2",
        "ส่งอีกครั้งแล้วพิราบจะถามใหม่",
    ] {
        assert!(app.says(words), "{words}: {:?}", app.texts());
    }
    assert_eq!(app.label("way-out"), "ไปที่บรรทัด 2");
}

#[gpui_kit::test]
fn a_refusal_after_the_answer_is_told_beside_the_tests(cx: &mut TestAppContext) {
    for (language, title, said) in [
        (
            "en",
            "The script stopped at line 2 of Post-response.",
            "You did not allow the vault. The old value is unchanged.",
        ),
        (
            "th",
            "script หยุดที่ Post-response บรรทัด 2",
            "คุณไม่อนุญาตให้ใช้ vault ค่าเดิมไม่เปลี่ยน",
        ),
    ] {
        let write = VaultUse::Write(SecretValue::new("made-up-new"));
        let shop = shop(false, write);
        let mut app = open_the_request(&shop, language, cx);
        ask(&mut app, &shop);
        app.click("refuse-vault");
        wait(&mut app, "the answer is shown", |app| app.says("200 OK"));
        let told = format!("{title} {said}");
        assert!(app.says(&told), "{told}: {:?}", app.texts());
        app.click("answer-parts-3");
        for words in [title, said] {
            assert!(app.says(words), "{words}: {:?}", app.texts());
        }
    }
}

#[gpui_kit::test]
fn the_question_says_where_the_collection_is(cx: &mut TestAppContext) {
    for (language, source) in [("en", "Source"), ("th", "มาจาก")] {
        let shop = shop(true, VaultUse::Read);
        let mut app = open_the_request(&shop, language, cx);
        ask(&mut app, &shop);
        for words in [source, "pirap/collections/orders"] {
            assert!(app.says(words), "{words}: {:?}", app.texts());
        }
        app.close();
    }
}

#[gpui_kit::test]
fn a_long_name_cannot_hide_what_the_vault_and_the_host_are_asked_for(cx: &mut TestAppContext) {
    let shop = shop(true, VaultUse::Read);
    let collection = path("collections/orders/collection.yaml");
    let documents = &shop.workspace.documents;
    let loaded = documents.load(&collection).unwrap().document;
    let mut group = loaded.group().unwrap().clone();
    let long = " very".repeat(80);
    group.name = format!("Orders\u{202e}{long} end");
    documents.edit_outside(collection, Document::Collection(group.clone()));
    let mut create = request(&format!("Create\n{long} end"), "POST");
    create.scripts.before_request = "await pm.vault.get(\"signing_key\")".to_owned();
    documents.edit_outside(
        in_orders("create"),
        Document::Request(Box::new(create.clone())),
    );
    let app = common::open(&shop.fakes, Settings::default(), cx);
    app.cx.executor().allow_parking();
    let mut app = enter(&shop, app);
    app.click_row(&group.name);
    app.click_row(&create.name);
    ask(&mut app, &shop);
    let is_short = |app: &mut Opened<'_>, start: &str, name: &str| {
        let texts = app.texts();
        let said = texts.iter().find(|text| text.starts_with(start));
        let said = said.unwrap_or_else(|| panic!("{start}: {texts:?}"));
        assert!(said.contains(name) && said.contains("…"), "{said}");
        assert!(said.contains("very end"), "{said}");
        assert!(said.chars().count() < 150, "{said}");
    };
    is_short(&mut app, "Let the scripts of", "Orders\\u{202e} very");
    is_short(&mut app, "Every script in", "Orders\\u{202e} very");
    is_short(&mut app, "Create\\u{a}", "Create\\u{a} very");
    assert!(app.label("allow-vault").chars().count() < 60);
    app.click("allow-vault");
    wait(&mut app, "the host is asked for", |app| {
        app.has("approve-host")
    });
    let texts = app.texts().concat();
    assert!(texts.contains("Create\\u{a} very") && texts.contains("shop.test"));
    assert!(app.has("approve-host"));
}

#[gpui_kit::test]
fn a_wide_name_leaves_room_for_the_no(cx: &mut TestAppContext) {
    let shop = shop(true, VaultUse::Read);
    let collection = path("collections/orders/collection.yaml");
    let documents = &shop.workspace.documents;
    let loaded = documents.load(&collection).unwrap().document;
    let mut group = loaded.group().unwrap().clone();
    group.name = "W".repeat(60);
    documents.edit_outside(collection, Document::Collection(group.clone()));
    let app = common::open(&shop.fakes, Settings::default(), cx);
    app.cx.executor().allow_parking();
    let mut app = enter(&shop, app);
    app.click_row(&group.name);
    app.click_row("Create order");
    ask(&mut app, &shop);
    let window = app.cx.update(|window, _| window.viewport_size().width);
    let yes = app.find("allow-vault").bounds();
    let no = app.find("refuse-vault").bounds();
    assert!(yes.right() < no.left(), "{yes:?} {no:?}");
    let as_far_in = window - yes.left();
    assert!(no.right() <= as_far_in, "{no:?} {as_far_in:?}");
}
