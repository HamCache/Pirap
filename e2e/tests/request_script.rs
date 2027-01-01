mod support;

use pirap_application::ports::{HistoryQuery, KeptIn, TestVerdict};
use pirap_application::testing::FakeConsent;
use pirap_application::{SendProblem, SentAnswer, WhyStopped};
use pirap_domain::history::{NotSentBecause, SendResult, TestCount};
use pirap_domain::{
    Actor, Carried, DocPath, Event, HistoryFilter, HistoryMenu, LoggedEvent, RedactedText,
    SecretSlot,
};

use support::shop::{ORDER_ID, SESSION, Shop, real_ports, request, send, write_the_requests};
use support::{TestFolder, environment, name, open, start, write};

fn tests_of(sent: &SentAnswer) -> Vec<(&str, bool)> {
    let tests = sent.scripts.tests.iter();
    tests
        .map(|test| {
            let has_passed = test.result.verdict == TestVerdict::Passed;
            (test.result.name.as_str(), has_passed)
        })
        .collect()
}

fn requests_in_history(
    session: &pirap_application::session::WorkspaceSession,
) -> Vec<(SendResult<RedactedText>, Option<TestCount>)> {
    let query = HistoryQuery {
        menu: HistoryMenu::Request,
        filter: HistoryFilter::default(),
        older_than: None,
        limit: 100.try_into().expect("100 is not zero"),
    };
    let page = session.history(&query, "").expect("history reads");
    let entries = page.newest_first.iter().rev();
    entries
        .filter_map(|entry| match &entry.event {
            LoggedEvent::Known(Event::RequestSent { result, tests, .. }) => {
                Some((result.clone(), *tests))
            }
            LoggedEvent::Known(_) | LoggedEvent::Unknown { .. } => None,
        })
        .collect()
}

#[test]
fn values_go_from_request_to_request_and_every_test_gives_the_expected_result() {
    let (app_folder, folder) = (TestFolder::new("app"), TestFolder::new("shop"));
    let shop = Shop::open();
    write_the_requests(folder.path(), &shop);
    let session = open(&start(app_folder.path()), folder.path());
    let dev = environment("dev");
    session
        .switch_environment(Some(&dev), &Actor::User)
        .expect("a known Environment");
    let (ports, consent) = (real_ports(), FakeConsent::yes());
    let run = |name: &str| {
        let sent = send(&session, &ports, &request(name), &consent);
        sent.unwrap_or_else(|problem| panic!("{name}: {problem}"))
    };

    let signed_up = run("sign-up");
    assert_eq!(signed_up.answer.status, 201);
    let expected = [
        ("the server is well", true),
        ("is created", true),
        ("has the name", true),
    ];
    assert_eq!(tests_of(&signed_up), expected);

    let logged_in = run("log-in");
    let expected = [("the server is well", true), ("has a token", true)];
    assert_eq!(tests_of(&logged_in), expected);
    let said = &logged_in.scripts.console[0];
    assert_eq!(said.text.as_str(), "logged in with ***");
    assert_eq!((said.line, said.place.title.as_str()), (Some(6), "Log in"));
    let kept: Vec<&KeptIn> = logged_in
        .scripts
        .written
        .iter()
        .map(|one| &one.kept_in)
        .collect();
    let secret_file = |document: DocPath| KeptIn::SecretFile(document);
    let collection: DocPath = "collections/shop/collection.yaml".parse().expect("a path");
    let expected = [
        &secret_file(dev.clone()),
        &secret_file(collection.clone()),
        &secret_file(DocPath::globals()),
    ];
    assert_eq!(kept, expected);

    let created = run("create-order");
    assert_eq!(created.answer.status, 201);
    let expected = [
        ("the server is well", true),
        ("is created", true),
        ("has the shape", true),
        ("is for the user", true),
    ];
    assert_eq!(tests_of(&created), expected);

    let got = run("get-order");
    let expected = [
        ("the server is well", true),
        ("is the same order", true),
        ("is paid", false),
    ];
    assert_eq!(tests_of(&got), expected);
    let TestVerdict::Failed { reason, line } = &got.scripts.tests[2].result.verdict else {
        panic!("the last test fails");
    };
    assert!(
        reason.contains("pending") && reason.contains("paid"),
        "{reason}"
    );
    assert_eq!(*line, Some(4));

    let received = shop.received();
    let paths = shop.paths();
    let order = format!("GET /orders/{ORDER_ID}");
    assert_eq!(
        paths,
        ["POST /users", "POST /login", "POST /orders", &order]
    );
    assert_eq!(received[0].body["name"], "ann");
    let mail = received[0].body["email"].as_str().unwrap_or_default();
    assert_eq!(mail, "ann-1800000000@example.test");
    assert_eq!(received[1].body["name"], "ann");
    assert_eq!(received[2].body["user_id"], 7);
    for one in &received[2..] {
        assert_eq!(one.header("authorization"), format!("Bearer {SESSION}"));
    }

    let count = |passed, all| Some(TestCount { passed, all });
    let counts: Vec<_> = requests_in_history(&session)
        .into_iter()
        .map(|(_, tests)| tests)
        .collect();
    assert_eq!(counts, [count(3, 3), count(2, 2), count(4, 4), count(2, 3)]);

    let questions = consent.asked().concat();
    let [question] = &questions[..] else {
        panic!("the user is asked once, about the token: {questions:?}");
    };
    let session_token = Carried::Secret {
        document: dev,
        slot: SecretSlot::variable(&name("session")),
    };
    assert_eq!(question.what, session_token);
    assert_eq!(question.to.port, shop.address.port());
}

#[test]
fn a_script_logs_in_by_itself_before_the_request() {
    let (app_folder, folder) = (TestFolder::new("app"), TestFolder::new("login"));
    let shop = Shop::open();
    write_the_requests(folder.path(), &shop);
    write(
        folder.path(),
        "pirap/collections/shop/get-order.yaml",
        "\
pirap: 1
name: Get order
url: '{{base_url}}/orders/{{order_id}}'
scripts:
  before_request: |
    pm.variables.set('order_id', 104277);
    const answer = await pm.sendRequest({ url: '{{base_url}}/login', method: 'POST',
      body: { mode: 'raw', raw: JSON.stringify({ name: 'ann' }) } });
    pm.environment.set('session', answer.json().token);
",
    );
    let session = open(&start(app_folder.path()), folder.path());
    session
        .switch_environment(Some(&environment("dev")), &Actor::User)
        .expect("a known Environment");
    let consent = FakeConsent::yes();
    let sent = send(&session, &real_ports(), &request("get-order"), &consent);
    let sent = sent.unwrap_or_else(|problem| panic!("{problem}"));
    assert_eq!(sent.answer.status, 200, "{:?}", sent.scripts);
    let order = format!("GET /orders/{ORDER_ID}");
    assert_eq!(shop.paths(), ["POST /login", &order]);
    assert_eq!(shop.received()[0].body["name"], "ann");
    let asked = consent.asked().concat().into_iter();
    let by_a_script = asked.filter(|one| matches!(one.what, Carried::Script { .. }));
    assert_eq!(by_a_script.count(), 1, "the script had a token in reach");
}

#[test]
fn a_script_that_breaks_sends_nothing_and_history_names_it_and_its_line() {
    let (app_folder, folder) = (TestFolder::new("app"), TestFolder::new("broken"));
    let shop = Shop::open();
    write_the_requests(folder.path(), &shop);
    write(
        folder.path(),
        "pirap/collections/shop/get-order.yaml",
        "\
pirap: 1
name: Get order
url: '{{base_url}}/orders/1'
auth:
  type: none
scripts:
  before_request: |
    const start = 1;

    missing.call(start);
",
    );
    let session = open(&start(app_folder.path()), folder.path());
    session
        .switch_environment(Some(&environment("dev")), &Actor::User)
        .expect("a known Environment");
    let sent = send(
        &session,
        &real_ports(),
        &request("get-order"),
        &FakeConsent::yes(),
    );
    let Err(SendProblem::ScriptStopped(stopped)) = sent else {
        panic!("the script does not stop the request");
    };
    let WhyStopped::Failed(error) = &stopped.why else {
        panic!("{:?}", stopped.why);
    };
    assert_eq!(error.line, Some(3));
    assert_eq!(
        stopped.report.console.len(),
        1,
        "{:?}",
        stopped.report.console
    );
    assert!(shop.paths().is_empty());
    let (result, _) = requests_in_history(&session).remove(0);
    let SendResult::NotSent {
        because: NotSentBecause::ScriptFailed { script, line, .. },
    } = result
    else {
        panic!("{result:?}");
    };
    assert_eq!((script.as_str(), line), ("Get order", Some(3)));
}
