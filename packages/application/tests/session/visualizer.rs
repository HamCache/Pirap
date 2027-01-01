use std::sync::{Arc, mpsc};
use std::thread;
use std::time::Duration;

use pirap_application::ports::{
    AppStoreError, DocumentStore, MOST_BYTES_OF_A_PAGE, PageHost, PageScript, ScriptHost,
    ScriptMoment, ScriptOutcome, StopSwitch, TemplateFault, VaultCall, VaultUse, Visual,
    VisualPage, VisualProblem,
};
use pirap_application::session::{PageAccess, PageAnswerError, PageResource, WorkspaceSession};
use pirap_application::testing::{
    FakeConsent, FakeScripts, FakeSender, MemoryApp, RecordingWatcher, outcome_of,
};
use pirap_application::{DrawnByScript, SendPorts};
use pirap_domain::{Actor, ContentHash, Document, SecretValue};
use serde_json::json;

use crate::lab::Lab;
use crate::sending::{collection, create, ports, request};

const KEPT: &str = "blue=horse&77";
const KEPT_IN_HTML: &str = "blue&#x3D;horse&amp;77";
const SHA256: &str = "sha256-2WDcDYuRfZ7ajhnfFr9jwhP8kq6VtrQEhJzKIEf7jSU=";
const SHA384: &str = "sha384-KNwgf8m1xEdESqdl7x2t+CaoC+32QTPvAeqiwWRcc6/mQn4A5IQYOlyKyjBDJRaf";
const SHA512: &str = "sha512-VpqOASTc/0OJqcjz3gDJd89bARA8BEsUdyLzEG5vhJhoxNs1yLmt/wTcg/8i0TW66bTFu/7YVa28Oh1ibM4mmA==";
const CHART: &str =
    r#"<canvas></canvas><script src="https://cdn.test/npm/chart.js@4.4.6?v=1"></script>"#;

type Work = dyn Fn(&dyn ScriptHost, &mut ScriptOutcome, ScriptMoment) + Send + Sync;

fn page(html: &str, data: &str) -> VisualPage {
    VisualPage {
        html: html.to_owned(),
        data: data.to_owned(),
        template: ContentHash::of(html.as_bytes()),
    }
}

fn shop() -> Lab {
    shop_with(Arc::default())
}

fn shop_with(store: Arc<MemoryApp>) -> Lab {
    let own = json!({
        "name": "Create order", "url": "https://api.test/orders",
        "scripts": {"before_request": "before", "after_response": "after"},
    });
    let group = serde_json::from_value(json!({"name": "Orders"})).unwrap();
    let documents = [
        (collection(), Document::Collection(group)),
        (create(), request(&own.to_string())),
    ];
    let lab = Lab::with_store(store, documents);
    let documents = &lab.workspace.documents;
    documents
        .change_vault(&|values| {
            values.insert("key".to_owned(), SecretValue::new(KEPT));
            values.insert("digest".to_owned(), SecretValue::new("made-up/".repeat(8)));
        })
        .unwrap();
    lab
}

fn send(
    session: &WorkspaceSession,
    work: impl Fn(&dyn ScriptHost, &mut ScriptOutcome, ScriptMoment) + Send + Sync + 'static,
) -> (Option<DrawnByScript>, Arc<RecordingWatcher>) {
    let work: Box<Work> = Box::new(work);
    let watcher: Arc<RecordingWatcher> = Arc::default();
    let scripts = FakeScripts::new(move |order, host, _| {
        let mut outcome = outcome_of(order);
        work(host, &mut outcome, order.moment);
        outcome
    });
    let ports = SendPorts {
        scripts: Arc::new(scripts),
        watcher: watcher.clone(),
        ..ports(&Arc::<FakeSender>::default())
    };
    let consent = FakeConsent::yes().on_the_vault(|_, _| true);
    let stop = StopSwitch::default();
    let sent = session.send(&ports, &create(), &Actor::User, &consent, &stop);
    (sent.unwrap().scripts.visual, watcher)
}

fn after_answer() -> PageScript {
    PageScript {
        document: create(),
        moment: ScriptMoment::AfterAnswer,
    }
}

fn host(url: &str) -> PageHost {
    PageHost::of(url).unwrap()
}

fn answer(session: &WorkspaceSession, page: &VisualPage, url: &str, is_allowed: bool) {
    session
        .answer_for_a_page(&Actor::User, &after_answer(), page, &host(url), is_allowed)
        .unwrap();
}

fn access(session: &WorkspaceSession, page: &VisualPage) -> PageAccess {
    session.page_access(&after_answer(), page).unwrap()
}

#[test]
fn a_send_carries_the_last_page_with_the_script_that_drew_it() {
    let session = shop().open();
    let (drawn, _) = send(&session, |_, outcome, moment| {
        let text = format!("{moment:?}");
        outcome.visual = Some(Visual::Page(page(&text, "{}")));
    });
    let drawn = drawn.unwrap();
    assert_eq!(drawn.script(), after_answer());
    assert_eq!(drawn.visual, Visual::Page(page("AfterAnswer", "{}")));
    let (drawn, _) = send(&session, |_, outcome, moment| {
        outcome.visual = Some(match moment {
            ScriptMoment::BeforeRequest => Visual::Page(page("a", "{}")),
            ScriptMoment::AfterAnswer => Visual::Cleared,
        });
    });
    assert_eq!(drawn, None);
}

#[test]
fn a_page_drawn_before_the_request_stays_when_no_later_script_draws() {
    let session = shop().open();
    let (drawn, _) = send(&session, |_, outcome, moment| {
        if moment == ScriptMoment::BeforeRequest {
            outcome.visual = Some(Visual::Problem(VisualProblem {
                fault: TemplateFault::TooLarge {
                    most_bytes: MOST_BYTES_OF_A_PAGE,
                },
                line: Some(4),
            }));
        }
    });
    let drawn = drawn.unwrap();
    assert_eq!(drawn.script().moment, ScriptMoment::BeforeRequest);
    let Visual::Problem(problem) = drawn.visual else {
        panic!("{drawn:?}");
    };
    assert_eq!(problem.line, Some(4));
}

#[test]
fn a_secret_learned_while_the_script_ran_is_hidden_in_every_way_it_is_written() {
    let session = shop().open();
    let (drawn, _) = send(&session, |host, outcome, _| {
        let call = VaultCall {
            name: "key".to_owned(),
            wanted: VaultUse::Read,
            line: None,
        };
        let read = host.use_the_vault(&call, &StopSwitch::default());
        assert_eq!(read.unwrap().unwrap().expose(), KEPT);
        let html = format!("<p>{KEPT}</p><p>{KEPT_IN_HTML}</p>");
        let data = json!({"a": KEPT, "b": 1}).to_string();
        outcome.visual = Some(Visual::Page(page(&html, &data)));
    });
    let Some(Visual::Page(page)) = drawn.map(|drawn| drawn.visual) else {
        panic!("no page");
    };
    assert_eq!(page.html, "<p>***</p><p>***</p>");
    assert_eq!(page.data, r#"{"a":"***","b":1}"#);
}

#[test]
fn a_stored_secret_that_the_request_does_not_use_is_hidden_as_html_too() {
    let lab = shop();
    lab.put_secret(&collection(), "other", "blue=sky&88");
    let session = lab.open();
    let (drawn, _) = send(&session, |_, outcome, _| {
        let html = "<p>blue=sky&88</p><p>blue&#x3D;sky&amp;88</p>";
        outcome.visual = Some(Visual::Page(page(html, "{}")));
    });
    let Some(Visual::Page(page)) = drawn.map(|drawn| drawn.visual) else {
        panic!("no page");
    };
    assert_eq!(page.html, "<p>***</p><p>***</p>");
}

fn drawn_from(html: &str) -> String {
    let session = shop().open();
    let html = html.to_owned();
    let (drawn, _) = send(&session, move |host, outcome, _| {
        let html = host.secrets().hide(html.clone());
        outcome.visual = Some(Visual::Page(page(&html, "{}")));
    });
    let Some(Visual::Page(page)) = drawn.map(|drawn| drawn.visual) else {
        panic!("no page");
    };
    page.html
}

#[test]
fn a_well_formed_integrity_value_stays_so_its_script_can_load() {
    for value in [
        format!("\"{SHA256}\""),
        format!("'{SHA384}'"),
        format!("\"{SHA512}\""),
        format!("\"{SHA256} {SHA384}\""),
    ] {
        let html = format!("<script src=\"https://cdn.test/a.js\" integrity={value}></script>");
        assert_eq!(drawn_from(&html), html);
    }
}

#[test]
fn a_secret_cannot_hide_behind_the_word_integrity() {
    for html in [
        format!("<b integrity=\"{}\">", &SHA384[..SHA384.len() - 1]),
        format!("<b integrity=\"{SHA384}a\">"),
        format!(
            "<b integrity=\"{SHA384} {}\">",
            SHA384.replace("sha384", "sha1")
        ),
        format!("<b data-integrity=\"{SHA384}\">"),
        format!("<b integrity={SHA384}>"),
        format!("<p>{SHA384}</p>"),
    ] {
        assert!(drawn_from(&html).contains("***"), "{html}");
    }
    let session = shop().open();
    let (drawn, _) = send(&session, move |host, outcome, _| {
        let call = VaultCall {
            name: "digest".to_owned(),
            wanted: VaultUse::Read,
            line: None,
        };
        let read = host.use_the_vault(&call, &StopSwitch::default());
        let kept = read.unwrap().unwrap().expose().to_owned();
        let html = format!("<b integrity=\"sha384-{kept}\">");
        outcome.visual = Some(Visual::Page(page(&html, "{}")));
    });
    let Some(Visual::Page(page)) = drawn.map(|drawn| drawn.visual) else {
        panic!("no page");
    };
    assert_eq!(page.html, "<b integrity=\"sha384-***\">");
}

#[test]
fn a_page_is_in_no_history_no_log_and_no_debug_text() {
    let lab = shop();
    let session = lab.open();
    let (drawn, watcher) = send(&session, |_, outcome, _| {
        outcome.visual = Some(Visual::Page(page(
            "<p>PAGE-MARK</p>",
            r#"{"a":"DATA-MARK"}"#,
        )));
    });
    let drawn = drawn.unwrap();
    assert!(matches!(&drawn.visual, Visual::Page(page) if page.html.contains("PAGE-MARK")));
    let written = [
        lab.history_text(),
        format!("{:?}", session.network()),
        format!("{:?}", session.console()),
        format!("{:?}", watcher.events()),
        format!("{drawn:?}"),
    ];
    for text in written {
        assert!(!text.contains("PAGE-MARK"), "{text}");
        assert!(!text.contains("DATA-MARK"), "{text}");
    }
}

#[test]
fn a_page_reaches_no_host_before_the_first_yes() {
    let session = shop().open();
    let page = page(CHART, "{}");
    let access = access(&session, &page);
    assert_eq!(
        access.policy(),
        "default-src 'none'; form-action 'none'; base-uri 'none'; \
         script-src 'unsafe-inline'; style-src 'unsafe-inline'; img-src data:; font-src data:"
    );
    let asked = &access.waiting[0];
    assert_eq!(access.waiting.len(), 1);
    assert_eq!(asked.host.name(), "cdn.test");
    assert_eq!(asked.path, "/npm/chart.js@4.4.6");
    assert_eq!(asked.resource, PageResource::Script);
}

#[test]
fn a_yes_opens_one_host_and_a_no_opens_none() {
    let session = shop().open();
    let html = format!("{CHART}<img src='http://127.0.0.1:8080/a.png'><img src=//pics.test/b>");
    let page = page(&html, "{}");
    let names = |access: &PageAccess| -> Vec<String> {
        let waiting = access.waiting.iter();
        waiting.map(|one| one.host.name().to_owned()).collect()
    };
    let before = access(&session, &page);
    assert_eq!(names(&before), ["cdn.test", "127.0.0.1:8080", "pics.test"]);
    answer(&session, &page, "https://pics.test", false);
    answer(&session, &page, "http://127.0.0.1:8080", true);
    let now = access(&session, &page);
    assert_eq!(names(&now), ["cdn.test"]);
    assert_eq!(now.denied, [host("https://pics.test")].into());
    let policy = now.policy();
    assert!(
        policy.contains("; img-src data: http://127.0.0.1:8080;"),
        "{policy}"
    );
    assert!(
        policy.contains("; connect-src http://127.0.0.1:8080;"),
        "{policy}"
    );
    assert!(
        policy.contains("default-src 'none'; form-action 'none'"),
        "{policy}"
    );
    assert!(!policy.contains("cdn.test") && !policy.contains("pics.test"));
}

#[test]
fn only_the_user_answers_for_a_page() {
    let session = shop().open();
    let page = page(CHART, "{}");
    let refused = session.answer_for_a_page(
        &Actor::Mcp {
            client: "helper".parse().unwrap(),
        },
        &after_answer(),
        &page,
        &host("https://cdn.test"),
        true,
    );
    assert_eq!(refused, Err(PageAnswerError::NotTheUser));
    assert_eq!(session.page_answers(), Ok([].into()));
}

#[test]
fn an_answer_lasts_until_the_template_changes_or_it_is_taken_back() {
    let lab = shop();
    let page = page(CHART, "{}");
    answer(&lab.open(), &page, "https://cdn.test", true);
    let session = lab.open();
    let allowed = [host("https://cdn.test")];
    assert_eq!(access(&session, &page).allowed, allowed.clone().into());
    let other_script = PageScript {
        moment: ScriptMoment::BeforeRequest,
        ..after_answer()
    };
    let elsewhere = session.page_access(&other_script, &page).unwrap();
    assert_eq!(elsewhere.allowed, [].into());

    let listed = session.page_answers().unwrap();
    assert_eq!(listed.len(), 1);
    session
        .take_back_a_page_answer(&after_answer(), &allowed[0])
        .unwrap();
    assert_eq!(access(&session, &page).waiting.len(), 1);

    answer(&session, &page, "https://cdn.test", true);
    let changed = VisualPage {
        template: ContentHash::of(b"changed"),
        ..page.clone()
    };
    assert_eq!(access(&session, &changed).allowed, [].into());
    assert_eq!(access(&session, &page).allowed, [].into());
}

#[test]
fn an_answer_that_cannot_be_kept_opens_nothing() {
    let store: Arc<MemoryApp> = Arc::default();
    let session = shop_with(store.clone()).open();
    let page = page(CHART, "{}");
    store.refuse_answers(Some(AppStoreError::DiskFull));
    let kept = session.answer_for_a_page(
        &Actor::User,
        &after_answer(),
        &page,
        &host("https://cdn.test"),
        true,
    );
    assert!(matches!(kept, Err(PageAnswerError::Session(_))), "{kept:?}");
    assert_eq!(access(&session, &page).allowed, [].into());
}

#[test]
fn a_host_never_adds_words_to_the_policy() {
    for url in [
        "https://a.test;script-src",
        "https://*",
        "https://a.test'x",
        "https://a.test,b.test",
        "https://a.test b.test",
        "data:text/html,x",
        "file:///etc/hosts",
        "",
    ] {
        assert!(PageHost::of(url).is_err(), "{url}");
    }
    let typed = "https://user:word@CDN.test:443/a?b#c";
    assert_eq!(host(typed).origin(), "https://cdn.test");
    let read = serde_json::from_str::<PageHost>(r#""https://a.test; x""#);
    assert!(read.is_err());
}

#[test]
fn the_document_puts_the_policy_first_and_the_data_cannot_leave_its_script() {
    let page = page(
        "<p>hello</p>",
        r#"{"a":"</script><script>alert(1)</script>"}"#,
    );
    let access = PageAccess::default();
    let document = access.document(&page);
    let start = "<!doctype html><meta charset=\"utf-8\"><meta http-equiv=\"Content-Security-Policy\" content=\"default-src 'none';";
    assert!(document.starts_with(start), "{document}");
    assert!(document.ends_with("</script><p>hello</p>"), "{document}");
    assert_eq!(document.matches("</script>").count(), 1);
    assert!(
        document.contains(r#"JSON.parse("{\"a\":\"\u003c/script>"#),
        "{document}"
    );
}

#[test]
fn hosts_are_found_where_a_page_loads_and_not_in_a_link_or_a_text() {
    let session = shop().open();
    let html = r#"<link rel="stylesheet" href="https://style.test/a.css">
        <a href="https://link.test/">https://text.test</a>
        <style>@import "https://import.test/b.css"; p { background: url(https://back.test/c.png) }</style>
        <img srcset="a.png 1x, https://set.test/d.png 2x">
        <video poster="https://poster.test/e.png"></video>
        <script>if (1 <2) fetch('https://data.test/f.json')</script>
        <iframe src="https://frame.test/"></iframe>"#;
    let asked = access(&session, &page(html, "{}")).waiting;
    let found: Vec<(&str, PageResource)> = asked
        .iter()
        .map(|one| (one.host.name(), one.resource))
        .collect();
    assert_eq!(
        found,
        [
            ("style.test", PageResource::Style),
            ("import.test", PageResource::Style),
            ("back.test", PageResource::Style),
            ("set.test", PageResource::Image),
            ("poster.test", PageResource::Image),
            ("data.test", PageResource::Data),
        ]
    );
}

#[test]
fn a_page_full_of_slashes_does_not_hold_up_the_question_about_its_hosts() {
    const LONG_ENOUGH: Duration = Duration::from_secs(20);
    let late = r#"<script src="https://late.test/a.js"></script>"#;
    let picture = "iVBOR//8A".repeat(5_000_000 / 9);
    let picture = format!(r#"<img src="data:image/png;base64,{picture}">{late}"#);
    let short = r#"<a x="//"#.repeat(MOST_BYTES_OF_A_PAGE / 8);
    for (html, expected) in [
        ("/".repeat(MOST_BYTES_OF_A_PAGE), &[][..]),
        (picture, &["late.test"]),
        (short, &[]),
    ] {
        let session = shop().open();
        let (tell, told) = mpsc::channel();
        thread::spawn(move || tell.send(access(&session, &page(&html, "{}")).waiting));
        let asked = told.recv_timeout(LONG_ENOUGH);
        let asked = asked.expect("the page is read in time");
        let hosts: Vec<&str> = asked.iter().map(|one| one.host.name()).collect();
        assert_eq!(hosts, expected);
    }
}

#[test]
fn an_address_in_another_one_or_of_more_than_two_kilobytes_is_not_asked_about() {
    let session = shop().open();
    let long = "a".repeat(2 * 1024);
    let html = format!(
        r#"<img src="https://one.test/?next=https://inside.test/"><img src="https://long.test/{long}">"#
    );
    let asked = access(&session, &page(&html, "{}")).waiting;
    let hosts: Vec<&str> = asked.iter().map(|one| one.host.name()).collect();
    assert_eq!(hosts, ["one.test"]);
}
