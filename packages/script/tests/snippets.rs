#![expect(clippy::unwrap_used, reason = "a failed step of a test should stop it")]

mod common;

use common::{Host, after, answer, json_answer, order, run};
use pirap_application::ports::{ScriptOutcome, TestVerdict};
use pirap_domain::Snippet;

const ORDER: &str = "{\"id\": 1042}";

fn after_an_order(snippet: Snippet) -> (ScriptOutcome, Host) {
    let host = Host::new(|_, _| Ok(answer(204, "No Content", &[], "")));
    let outcome = run(&after(snippet.code(), json_answer(ORDER)), &host);
    (outcome, host)
}

fn verdicts(outcome: &ScriptOutcome) -> Vec<(&str, bool)> {
    let tests = outcome.tests.iter();
    tests
        .map(|test| (test.name.as_str(), test.verdict == TestVerdict::Passed))
        .collect()
}

#[test]
fn every_snippet_runs_after_an_answer_and_its_tests_pass() {
    for snippet in Snippet::ALL {
        let (outcome, _) = after_an_order(snippet);
        assert_eq!(outcome.error, None, "{snippet:?}");
        let failed: Vec<_> = verdicts(&outcome)
            .into_iter()
            .filter(|(_, passed)| !passed)
            .collect();
        assert_eq!(failed, [], "{snippet:?}");
    }
}

#[test]
fn the_snippets_that_check_fail_on_another_answer() {
    let mut other = answer(500, "Internal Server Error", &[], "{}");
    other.timings.total = std::time::Duration::from_millis(900);
    for snippet in [
        Snippet::Status,
        Snippet::ResponseTime,
        Snippet::JsonValue,
        Snippet::Header,
    ] {
        let outcome = run(&after(snippet.code(), other.clone()), &Host::silent());
        assert_eq!(verdicts(&outcome).len(), 1, "{snippet:?}");
        assert!(!verdicts(&outcome)[0].1, "{snippet:?}");
    }
}

#[test]
fn the_snippet_of_the_environment_saves_the_value() {
    let (outcome, _) = after_an_order(Snippet::SaveToEnvironment);
    let saved: Vec<_> = (outcome.changes.iter())
        .map(|change| (change.name.as_str(), change.value.is_some()))
        .collect();
    assert_eq!(saved, [("id", true)]);
}

#[test]
fn the_snippet_that_sends_prints_the_status_it_got() {
    let (_, host) = after_an_order(Snippet::SendRequest);
    assert_eq!(host.lines(), ["204"]);
}

#[test]
fn the_snippet_that_sends_runs_before_the_request_too() {
    let host = Host::new(|_, _| Ok(answer(204, "No Content", &[], "")));
    let outcome = run(&order(Snippet::SendRequest.code()), &host);
    assert_eq!(outcome.error, None);
    assert_eq!(host.lines(), ["204"]);
}

#[test]
fn the_snippet_that_sends_prints_why_nothing_was_answered() {
    let code = Snippet::SendRequest.code();
    for order in [after(code, json_answer(ORDER)), order(code)] {
        let host = Host::silent();
        let outcome = run(&order, &host);
        assert_eq!(outcome.error, None);
        assert_eq!(host.lines(), ["nothing answers here"]);
    }
}
