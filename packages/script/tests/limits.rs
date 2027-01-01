#![expect(clippy::unwrap_used, reason = "a failed step of a test should stop it")]

mod common;

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use common::{Host, Secrets, answer, order, run};
use pirap_application::ports::{
    Hop, LineKind, ScriptFault, ScriptLimits, ScriptOrder, ScriptOutcome, Sent, TestVerdict,
};

const MIB: usize = 1024 * 1024;

fn with_limits(source: &str, change: impl FnOnce(&mut ScriptLimits)) -> ScriptOrder {
    let mut made = order(source);
    change(&mut made.limits);
    made
}

fn fault(outcome: ScriptOutcome) -> Option<ScriptFault> {
    outcome.error.map(|error| error.fault)
}

fn that_answers_with(bytes: usize) -> (Host, Arc<AtomicUsize>) {
    let asked = Arc::new(AtomicUsize::new(0));
    let count = Arc::clone(&asked);
    let body = "x".repeat(bytes);
    let host = Host::new(move |_, _| {
        count.fetch_add(1, Ordering::AcqRel);
        Ok(answer(200, "OK", &[], &body))
    });
    (host, asked)
}

#[test]
fn the_reasons_of_failed_tests_count_as_memory() {
    let limit = 24 * MIB;
    let source = "const reason = 'e'.repeat(60000);\n\
                  for (let at = 0; at < 2000; at += 1) pm.test('t', () => { throw new Error(reason); });";
    let made = with_limits(source, |limits| limits.memory = limit);
    let outcome = run(&made, &Host::silent());
    let kept = outcome.tests.len();
    assert_eq!(fault(outcome), Some(ScriptFault::TooMuchMemory(limit)));
    assert!(kept * 60_000 <= limit, "{kept} reasons");
}

#[test]
fn a_script_can_have_only_so_many_tests() {
    let source =
        "for (let at = 0; at < 30000; at += 1) pm.test('t', () => {});\nconsole.log('goes on');";
    let host = Host::silent();
    let outcome = run(&order(source), &host);
    assert_eq!(outcome.tests.len(), 10_000);
    assert_eq!(host.lines(), [""; 0]);
    assert_eq!(
        fault(outcome),
        Some(ScriptFault::Thrown(
            "Error: a script can have at most 10000 tests".to_owned()
        ))
    );
}

#[test]
fn answers_that_a_busy_script_does_not_take_stop_the_sending() {
    let (host, asked) = that_answers_with(4 * MIB);
    let source = "for (let at = 0; at < 200; at += 1) pm.sendRequest('http://api.test/', () => {});\n\
                  for (;;) {}";
    let made = with_limits(source, |limits| {
        limits.running = Duration::from_secs(1);
        limits.memory = 32 * MIB;
        limits.answer = 4 * MIB;
    });
    assert_eq!(
        fault(run(&made, &host)),
        Some(ScriptFault::RanTooLong(made.limits.running))
    );
    let asked = asked.load(Ordering::Acquire);
    assert!((1..=8).contains(&asked), "{asked} answers of 4 MiB in 32");
}

#[test]
fn an_answer_to_a_script_keeps_only_so_many_bytes() {
    let (host, _) = that_answers_with(3 * MIB);
    let source = "const response = await pm.sendRequest('http://api.test/');\n\
                  console.log(response.size().body);\n\
                  try { response.text(); } catch (error) { console.log(error.name, error.message); }";
    let made = with_limits(source, |limits| limits.answer = MIB);
    assert_eq!(fault(run(&made, &host)), None);
    assert_eq!(
        host.lines(),
        [
            "3145728",
            "RangeError the answer is longer than the 1048576 bytes that were kept"
        ]
    );
}

#[test]
fn only_the_answers_that_a_script_can_still_reach_count() {
    let send = "await pm.sendRequest('http://api.test/')";
    for (source, wanted) in [
        (format!("for (let at = 0; at < 40; at += 1) {send};"), None),
        (
            format!(
                "for (let at = 0; at < 40; at += 1) {{ const loop = {{ answer: {send} }}; loop.loop = loop; }}"
            ),
            None,
        ),
        (
            format!("const kept = []; for (let at = 0; at < 40; at += 1) kept.push({send});"),
            Some(ScriptFault::TooMuchMemory(32 * MIB)),
        ),
    ] {
        let (host, _) = that_answers_with(2 * MIB);
        let made = with_limits(&source, |limits| limits.memory = 32 * MIB);
        assert_eq!(fault(run(&made, &host)), wanted, "{source}");
    }
}

#[test]
fn the_headers_and_redirects_of_kept_answers_count() {
    let mut made = answer(200, "OK", &[("X-A", "1")], "");
    made.hops = vec![Hop {
        status: 302,
        sent: Sent {
            url: "u".repeat(MIB),
            ..made.sent.clone()
        },
    }];
    let host = Host::new(move |_, _| Ok(made.clone()));
    let source = "const kept = [];\n\
                  for (let at = 0; at < 100; at += 1) { const { code } = await pm.sendRequest('http://api.test/'); kept.push(code); }";
    let made = with_limits(source, |limits| limits.memory = 32 * MIB);
    assert_eq!(fault(run(&made, &host)), None);

    let kept = source.replace("const { code } =", "const code =");
    let made = with_limits(&kept, |limits| limits.memory = 32 * MIB);
    assert_eq!(
        fault(run(&made, &host)),
        Some(ScriptFault::TooMuchMemory(32 * MIB))
    );
}

#[test]
fn a_value_that_was_replaced_or_removed_does_not_count() {
    for source in [
        "for (let at = 0; at < 200; at += 1) pm.environment.set('page', 'x'.repeat(1e6) + at);",
        "for (let at = 0; at < 200; at += 1) { pm.environment.set('page', 'x'.repeat(1e6) + at); pm.environment.unset('page'); }",
        "for (let at = 0; at < 200; at += 1) { pm.globals.set('page ' + at, 'x'.repeat(1e6) + at); pm.globals.clear(); }",
    ] {
        let made = with_limits(source, |limits| limits.memory = 32 * MIB);
        assert_eq!(fault(run(&made, &Host::silent())), None, "{source}");
    }
}

#[test]
fn requests_that_were_answered_do_not_count() {
    let (host, asked) = that_answers_with(10);
    let source = "for (let at = 0; at < 100; at += 1)\n\
                  await pm.sendRequest({ url: 'http://api.test/', method: 'POST', body: { mode: 'raw', raw: 'x'.repeat(1e6) } });";
    let made = with_limits(source, |limits| limits.memory = 32 * MIB);
    assert_eq!(fault(run(&made, &host)), None);
    assert_eq!(asked.load(Ordering::Acquire), 100);
}

#[test]
fn a_secret_across_the_cut_of_a_text_leaves_no_part_behind() {
    let secret = "made-up-secret-0123456789";
    let source = format!(
        "const long = 'x'.repeat(64 * 1024 - 10) + '{secret}' + 'y'.repeat(100);\n\
         console.log(long);\n\
         pm.test(long, () => {{ throw new Error(long); }});\n\
         throw new Error(long);"
    );
    let mut host = Host::silent();
    host.secrets = Secrets(vec![secret.to_owned()]);
    let outcome = run(&order(&source), &host);
    let TestVerdict::Failed { reason, .. } = &outcome.tests[0].verdict else {
        panic!("{:?}", outcome.tests[0]);
    };
    let error = outcome.error.as_ref().unwrap().to_string();
    for text in [&host.lines()[0], &outcome.tests[0].name, reason, &error] {
        assert!(text.contains("x***"), "{}", &text[text.len() - 40..]);
        assert!(!text.contains("made-up"));
        assert!(text.len() <= 64 * 1024 + 3);
    }
}

#[test]
fn printing_ends_after_a_number_of_lines_and_of_bytes_and_says_so() {
    let last = "the script printed more than 10000 lines or 16777216 bytes, the rest is left out";
    for (source, most) in [
        (
            "for (let at = 0; at < 30000; at += 1) console.log(at); pm.environment.set('done', 1);",
            10_001,
        ),
        (
            "for (let at = 0; at < 600; at += 1) console.log('x'.repeat(60000)); pm.environment.set('done', 1);",
            281,
        ),
    ] {
        let host = Host::silent();
        let outcome = run(&order(source), &host);
        assert_eq!(outcome.changes.len(), 1, "the script goes on");
        assert_eq!(fault(outcome), None);
        let printed = host.printed.lock().unwrap();
        assert!(printed.len() <= most, "{} lines", printed.len());
        assert_eq!(printed.last().unwrap().text, last);
        assert_eq!(printed.last().unwrap().kind, LineKind::Warn);
    }
}

#[test]
fn a_timer_that_is_always_due_does_not_hold_back_an_answer() {
    for busy in [
        "const again = () => { if (!isOver) setTimeout(again, 0); }; again();",
        "const again = () => { if (!isOver) setImmediate(again); }; again();",
        "const timer = setInterval(() => { if (isOver) clearInterval(timer); for (const end = Date.now() + 3; Date.now() < end; ); }, 1);",
    ] {
        let (host, _) = that_answers_with(10);
        let source = format!(
            "let isOver = false;\n{busy}\n\
             pm.sendRequest('http://api.test/', () => {{ isOver = true; console.log('answered'); }});"
        );
        let made = with_limits(&source, |limits| {
            limits.running = Duration::from_secs(20);
        });
        assert_eq!(fault(run(&made, &host)), None, "{busy}");
        assert_eq!(host.lines(), ["answered"]);
    }
}

#[test]
fn a_send_that_breaks_down_is_a_failed_send() {
    let host = Host::new(|_, _| panic!("the test wants this"));
    let made = with_limits(
        "pm.sendRequest('http://api.test/', (error) => console.log(error.message));",
        |limits| limits.waiting = Duration::from_secs(20),
    );
    assert_eq!(fault(run(&made, &host)), None);
    assert_eq!(host.lines(), ["the request broke down"]);
}

#[test]
fn a_script_that_closes_its_own_function_is_a_syntax_error_and_does_nothing() {
    let problem = "a bracket closes more than the script opened";
    for source in [
        "})(); (function () { console.log('outside'); ",
        "})(); (function () {",
        "}(console.log('outside'))), (async function () {",
        "}); pm.environment.set('a', 1); (async function () {",
        "}, pm.sendRequest('http://api.test/', () => {}), async function () {",
        "}, pm.execution.skipRequest(), async function () {",
        "}, 5, async function () {",
        "}); ({ toString() { return ''; } }) + (function () {",
    ] {
        let (host, asked) = that_answers_with(1);
        let outcome = run(&order(source), &host);
        assert_eq!(host.lines(), [""; 0], "{source}");
        assert_eq!(asked.load(Ordering::Acquire), 0, "{source}");
        assert!(
            outcome.changes.is_empty() && !outcome.skips_request,
            "{source}"
        );
        assert_eq!(
            fault(outcome),
            Some(ScriptFault::Syntax(problem.to_owned())),
            "{source}"
        );
    }
}
