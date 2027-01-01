#![expect(clippy::unwrap_used, reason = "a failed step of a test should stop it")]

mod common;

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Barrier, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use common::{
    Host, TIME_FOR_EARLIER_SCRIPTS_TO_END, TIME_ON_A_SLOW_COMPUTER, after, json_answer, level,
    once_there_is_room, order, run, run_alone, run_in_turn, timed,
};
use pirap_application::ports::{
    LineKind, ScriptFault, ScriptLimits, ScriptOrder, StopSwitch, TestVerdict,
};
use pirap_domain::request::{Body, FormRow, FormValue, Request};
use pirap_domain::{AuthData, Extra, Level};
use serde_json::json;

const TIME_TO_STOP: Duration = Duration::from_millis(100);
const NAP: Duration = Duration::from_millis(5);
const USUAL_DELAY_OF_A_NAP: Duration = Duration::from_millis(3);
const TRIES_ON_A_BUSY_COMPUTER: usize = 10;
const LONG_ENOUGH_TO_SEE_IT_HANG: Duration = Duration::from_secs(20);

fn with_limits(source: &str, change: impl FnOnce(&mut ScriptLimits)) -> ScriptOrder {
    let mut made = order(source);
    change(&mut made.limits);
    made
}

fn fault(order: &ScriptOrder) -> (Option<ScriptFault>, Option<u32>) {
    let (fault, line, _) = timed_fault(order);
    (fault, line)
}

fn timed_fault(order: &ScriptOrder) -> (Option<ScriptFault>, Option<u32>, Duration) {
    let (outcome, took) = run_in_turn(order, &Host::silent(), &StopSwitch::default());
    let error = outcome.error;
    (
        error.as_ref().map(|error| error.fault.clone()),
        error.and_then(|error| error.line),
        took,
    )
}

fn still_works() {
    let outcome = run(
        &order("pm.test('works', () => pm.expect(_.VERSION).to.be.a('string'));"),
        &Host::silent(),
    );
    assert_eq!(outcome.error, None);
    assert_eq!(outcome.tests[0].verdict, TestVerdict::Passed);
}

#[test]
fn a_script_has_no_way_to_files_the_system_or_the_network() {
    let host = Host::silent();
    let outcome = run(
        &order(
            "for (const name of ['process', 'std', 'os', 'bjs', 'fetch', 'XMLHttpRequest', 'WebSocket', 'Deno', 'Bun', \
             '__loadScript', 'load', 'print', 'scriptArgs', 'module', 'exports', '__dirname', 'native', 'facts']) {\n\
               if (name in globalThis || eval(`typeof ${name}`) !== 'undefined') console.log(name);\n\
             }\n\
             for (const name of ['std', 'os', 'fs', './secret.js', '/etc/hosts', 'file:///etc/hosts', 'https://a.test/x.js']) {\n\
               await import(name).then(() => console.log('loaded', name), () => {});\n\
             }",
        ),
        &host,
    );
    assert_eq!(outcome.error, None);
    assert_eq!(host.lines(), [""; 0]);
    for name in [
        "fs",
        "child_process",
        "os",
        "net",
        "http",
        "../../etc/hosts",
    ] {
        let source = format!("\nrequire('{name}');");
        let wanted = ScriptFault::NotSupported(format!("require('{name}')"));
        assert_eq!(fault(&order(&source)), (Some(wanted), Some(2)));
    }
}

#[test]
fn a_script_that_never_ends_is_stopped_near_the_line_it_was_on() {
    still_works();
    let limit = Duration::from_millis(500);
    for source in [
        "\nfor (;;) {}",
        "\nfor (;;) Date.now();",
        "\nfor (;;) { try { for (;;) Date.now(); } catch { } finally { } }",
        "\nconst run = () => { try { run(); } finally { run(); } }; run();",
        "\nawait null; while (true) {}",
        "\npm.test('loop', () => { while (true) {} });",
        "\n/^(a+)+$/.test('a'.repeat(60) + 'b');",
        "\nsetTimeout(() => { for (;;) Date.now(); }, 1);",
        "\n[3, 1, 2].sort(() => { for (;;) Date.now(); });",
        "\nJSON.stringify({ toJSON() { for (;;) Date.now(); } });",
        "\nnew Proxy({}, { get() { for (;;) Date.now(); } }).x;",
        "\neval('for (;;) Date.now();');",
    ] {
        let made = with_limits(source, |limits| limits.running = limit);
        let (fault, line, took) = timed_fault(&made);
        assert_eq!(fault, Some(ScriptFault::RanTooLong(limit)), "{source}");
        let is_in_one_call = source.contains(".test(");
        assert!(
            line == Some(2) || (line.is_none() && !is_in_one_call),
            "{source}: {line:?}"
        );
        assert!(took < LONG_ENOUGH_TO_SEE_IT_HANG, "{source}");
    }
    let endless_promises = "const again = () => { Promise.resolve().then(again); }; again();";
    let made = with_limits(endless_promises, |limits| limits.running = limit);
    assert_eq!(fault(&made).0, Some(ScriptFault::RanTooLong(limit)));
    still_works();
}

#[test]
fn a_native_loop_that_nothing_can_interrupt_does_not_hold_the_caller() {
    let limit = Duration::from_millis(200);
    let made = with_limits("new Set(new Array(200000000));", |limits| {
        limits.running = limit;
        limits.memory = 1 << 34;
    });
    let (stopped, _, took) = timed_fault(&made);
    assert_eq!(stopped, Some(ScriptFault::RanTooLong(limit)));
    assert!(took < LONG_ENOUGH_TO_SEE_IT_HANG, "{took:?}");
    for name in [
        "indexOf",
        "includes",
        "lastIndexOf",
        "join",
        "fill",
        "flat",
        "flatMap",
    ] {
        let source = format!("Array.prototype.{name}.call({{ length: 2 ** 53 - 1 }}, 1);");
        let (fault, line) = fault(&order(&source));
        assert_eq!(
            fault,
            Some(ScriptFault::Thrown(
                "RangeError: Invalid array length".to_owned()
            ))
        );
        assert_eq!(line, Some(1));
    }
}

#[test]
fn a_script_that_eats_memory_is_stopped() {
    const LIMIT: usize = 32 * 1024 * 1024;
    for source in [
        "const held = []; for (;;) held.push(new Array(1000).fill(7));",
        "const held = []; for (;;) held.push({ a: 1 });",
        "let text = 'x'; for (;;) text += text;",
        "'x'.repeat(2 ** 29);",
        "new Uint8Array(2 ** 30);",
        "new ArrayBuffer(2 ** 40);",
        "Array.from({ length: 2 ** 31 });",
        "try { const held = []; for (;;) held.push('x'.repeat(100000) + held.length); } catch { for (;;) {} }",
        "const held = new Map(); for (let at = 0; ; at += 1) held.set(at, {});",
        "const held = []; for (;;) held.push(() => held);",
        "let chain = Promise.resolve(); for (;;) chain = chain.then(() => 1);",
        "for (;;) setTimeout(() => {}, 1000);",
        "for (let at = 0; ; at += 1) pm.environment.set(`name ${at}`, 'x'.repeat(1000));",
        "for (let at = 0; ; at += 1) pm.test(`test ${at} ${'x'.repeat(10000)}`, () => {});",
        "[1, 2, 3].join('x'.repeat(2 ** 28));",
        "JSON.stringify(new Array(2 ** 24).fill('xxxxxxxxxxxxxxxx'));",
    ] {
        let made = with_limits(source, |limits| limits.memory = LIMIT);
        let (fault, _) = fault(&made);
        let is_refused =
            matches!(&fault, Some(ScriptFault::Thrown(reason)) if reason.starts_with("RangeError"));
        assert!(
            fault == Some(ScriptFault::TooMuchMemory(LIMIT)) || is_refused,
            "{source}: {fault:?}"
        );
    }
    still_works();
}

#[test]
fn a_script_with_hardly_any_memory_ends_with_an_error() {
    let source = "const _ = require('lodash'); pm.expect(_.range(100)).to.have.lengthOf(100);";
    for memory in (0..4_000_000).step_by(97_001) {
        let made = with_limits(source, |limits| limits.memory = memory);
        let (fault, _) = fault(&made);
        assert!(
            fault.is_none() || fault == Some(ScriptFault::TooMuchMemory(memory)),
            "{memory}: {fault:?}"
        );
    }
}

#[test]
fn deep_and_twisted_values_never_break_the_app() {
    for source in [
        "const down = () => down(); down();",
        "const down = async () => down(); await down();",
        "const down = async (at) => { try { return await down(at + 1); } catch { return down(at + 1); } }; await down(0);",
        "class A { constructor() { new A(); } } new A();",
        "JSON.parse('['.repeat(1e6));",
        "let nest = []; for (let at = 0; at < 1e6; at += 1) nest = [nest]; JSON.stringify(nest);",
        "let nest = {}; for (let at = 0; at < 1e5; at += 1) nest = { nest }; console.log(nest);",
        "let nest = {}; for (let at = 0; at < 1e5; at += 1) nest = { nest }; pm.expect(nest).to.eql({});",
        "let nest = {}; for (let at = 0; at < 1e5; at += 1) nest = { nest }; pm.environment.set('nest', nest);",
        "let nest = []; for (let at = 0; at < 1e5; at += 1) nest = [nest]; nest.flat(Infinity);",
        "let nest = []; for (let at = 0; at < 1e5; at += 1) nest = [nest]; String(nest);",
        "new RegExp('('.repeat(1e5));",
        "new RegExp('(?:'.repeat(1e5) + ')'.repeat(1e5)).test('');",
        "eval('('.repeat(1e6));",
        "eval('[' .repeat(1e5) + ']'.repeat(1e5));",
        "eval('x'.repeat(1e6));",
        "eval(`a${'.a'.repeat(1e5)}`);",
        "let bound = () => 1; for (let at = 0; at < 1e5; at += 1) bound = bound.bind(null); bound();",
        "let far = {}; for (let at = 0; at < 1e5; at += 1) far = new Proxy(far, {}); far.x;",
        "const loop = {}; loop.loop = loop; console.log(loop); pm.environment.set('loop', loop);",
        "const list = [3, 2, 1]; list.sort(() => { list.length = 0; return 1; }); list.map(() => { list.push(1); return 1; });",
        "const list = [1, 2, 3]; list.splice(0, { valueOf() { list.length = 0; return 3; } }); list.indexOf(1, { valueOf() { list.length = 0; return 0; } });",
        "const buffer = new ArrayBuffer(8, { maxByteLength: 16 }); const view = new Uint8Array(buffer); view.fill({ valueOf() { buffer.resize(0); return 1; } }); view.set([1]);",
        "const bytes = new Uint8Array(8); const moved = bytes.buffer.transfer(); new TextDecoder().decode(bytes); crypto.getRandomValues(bytes);",
        "Object.defineProperty(Object.prototype, 'key', { get() { throw 1; } }); pm.request.headers.add({}); pm.sendRequest({});",
        "Object.prototype.then = 5; await 1; pm.test('x', async () => {});",
        "Array.prototype[Symbol.iterator] = () => { throw new Error('no'); }; console.log([1]); [...[1]];",
        "Promise.prototype.then = () => { throw new Error('no'); }; pm.test('x', async () => {}); await 1;",
        "Error.prepareStackTrace = () => { throw 5; }; console.log(1); throw new Error('x');",
        "Error.prepareStackTrace = () => ({}); console.log(1); throw new Error('x');",
        "Error.stackTraceLimit = -1; console.log(1); throw new Error('x');",
        "JSON.stringify = null; JSON.parse = null; Map = null; String = null; Object.keys = null; pm.request.headers.add({ key: 'a' });",
        "Object.freeze(Object.prototype); Object.freeze(Array.prototype); require('lodash'); pm.expect(1).to.equal(1);",
        "delete globalThis.pm; delete globalThis.console; for (const name of Object.getOwnPropertyNames(globalThis)) delete globalThis[name];",
        "for (const name of Object.getOwnPropertyNames(globalThis)) { try { globalThis[name] = null; } catch {} }",
        "throw { get message() { throw 1; }, get name() { throw 2; } };",
        "throw new Proxy({}, { get() { throw 1; }, has() { throw 2; }, getPrototypeOf() { throw 3; } });",
        "throw null;",
        "throw undefined;",
        "throw Symbol('x');",
        "pm.test({ toString() { throw 1; } }, () => {});",
        "pm.test('x', () => { throw { stack: { toString() { throw 1; } } }; });",
        "console.log({ get a() { throw 1; } }, new Proxy({}, { ownKeys() { throw 1; } }), Symbol('x'), new Proxy(() => {}, {}));",
        "console.log(Object.create(null), [,1], new (class extends Map {})(), new Date(NaN), -0, 5n, document);",
        "pm.environment.set('\\ud800', '\\udfff'); console.log('\\ud800'); pm.test('\\ud800', () => {}); pm.request.url = '\\ud800';",
        "pm.environment.set('a\\0b', 'c\\0d'); console.log('a\\0b');",
        "await new Promise(() => {});",
        "Promise.reject(new Error('nobody listens'));",
        "Atomics.wait(new Int32Array(new SharedArrayBuffer(8)), 0, 0, 1e9);",
        "new FinalizationRegistry(() => { throw 1; }).register({}, 1); new WeakRef({}).deref();",
        "Function.prototype.call = null; Function.prototype.apply = null; Reflect.apply = null; [1].indexOf(1); pm.expect(1).to.equal(1);",
        "function* walk() { yield* walk(); } [...walk()];",
        "async function* walk() { yield* walk(); } for await (const x of walk()) {}",
        "const re = /a/y; re.lastIndex = { valueOf() { re.compile('b'); return 0; } }; re.exec('a');",
        "'x'.replace(/x/g, () => { throw new Error('in replace'); });",
        "(2n ** 1000000n).toString(); 5n / 0n;",
        "`${'a'.repeat(1e6)}`.split('').reverse().join('').normalize('NFKD').localeCompare('b');",
        "})(); (function () { console.log('outside'); ",
        "})",
        "/* never closed",
        "`never closed",
        "return; }); 5; (",
    ] {
        let made = with_limits(source, |limits| {
            limits.running = TIME_ON_A_SLOW_COMPUTER;
            limits.memory = 64 * 1024 * 1024;
        });
        let outcome = run(&made, &Host::silent());
        if let Some(error) = &outcome.error {
            assert!(
                !error.to_string().contains("broke down"),
                "{source}: {error}"
            );
            assert_ne!(
                error.fault,
                ScriptFault::RanTooLong(made.limits.running),
                "{source}"
            );
        }
    }
    still_works();
}

fn stopped_in(order: &ScriptOrder, host: &Host, is_ready: impl Fn() -> bool) -> Duration {
    let stop = StopSwitch::default();
    thread::scope(|scope| {
        let runner = scope.spawn(|| {
            let (outcome, _) = once_there_is_room(|| timed(order, host, &stop));
            (Instant::now(), outcome)
        });
        let deadline =
            Instant::now() + TIME_FOR_EARLIER_SCRIPTS_TO_END + LONG_ENOUGH_TO_SEE_IT_HANG;
        while !is_ready() && !runner.is_finished() {
            assert!(Instant::now() < deadline, "{} never began", order.source);
            thread::sleep(Duration::from_millis(1));
        }
        let pressed = Instant::now();
        stop.stop();
        let mut late = Duration::ZERO;
        while !runner.is_finished() {
            let asleep = Instant::now();
            thread::sleep(NAP);
            late += asleep.elapsed().saturating_sub(NAP + USUAL_DELAY_OF_A_NAP);
        }
        let (ended, outcome) = runner.join().unwrap();
        let error = outcome.error.map(|error| error.fault);
        assert_eq!(error, Some(ScriptFault::Stopped), "{}", order.source);
        ended.duration_since(pressed).saturating_sub(late)
    })
}

#[test]
fn the_stop_button_works_in_every_state() {
    for source in [
        "console.log('ready'); for (;;) {}",
        "console.log('ready'); for (;;) { try { null.x; } catch {} }",
        "console.log('ready'); /^(a+)+$/.test('a'.repeat(60) + 'b');",
        "console.log('ready'); await new Promise((resolve) => setTimeout(resolve, 60000));",
        "console.log('ready'); setInterval(() => {}, 1);",
        "console.log('ready'); await pm.sendRequest('http://api.test/slow');",
        "console.log('ready'); pm.sendRequest('http://api.test/slow', () => {}); for (;;) {}",
        "for (;;) console.log('ready');",
        "console.log('ready'); new Array(400000000).indexOf(1);",
        "console.log('ready'); for (;;) JSON.parse(JSON.stringify(new Array(100000).fill(1)));",
        "console.log('ready'); (2n ** 1000000n).toString();",
    ] {
        let mut made = order(source);
        made.limits.memory = 1 << 34;
        let is_quick = (0..TRIES_ON_A_BUSY_COMPUTER).any(|_| {
            let host = Host::new(|_, stop| {
                while !stop.is_stopped() {
                    thread::sleep(Duration::from_millis(1));
                }
                Err("stopped".to_owned())
            });
            let is_ready = || !host.printed.lock().unwrap().is_empty();
            run_alone(|| stopped_in(&made, &host, is_ready)) < TIME_TO_STOP
        });
        assert!(is_quick, "{source}");
    }
}

#[test]
fn a_script_that_waits_too_long_is_stopped_and_waiting_is_not_running() {
    let limit = Duration::from_millis(80);
    let made = with_limits("setTimeout(() => {}, 60000);", |limits| {
        limits.waiting = limit;
    });
    assert_eq!(fault(&made).0, Some(ScriptFault::WaitedTooLong(limit)));

    let made = with_limits(
        "for (let round = 0; round < 20; round += 1) await new Promise((next) => setTimeout(next, 5));",
        |limits| limits.waiting = limit,
    );
    assert_eq!(fault(&made).0, Some(ScriptFault::WaitedTooLong(limit)));

    let made = with_limits(
        "await new Promise((next) => setTimeout(next, 1500));",
        |limits| {
            limits.running = Duration::from_secs(1);
        },
    );
    assert_eq!(fault(&made), (None, None));
}

#[test]
fn a_send_ends_with_the_script_that_waited_for_it() {
    let was_stopped = Arc::new(AtomicBool::new(false));
    let seen = Arc::clone(&was_stopped);
    let host = Host::new(move |_, stop| {
        while !stop.is_stopped() {
            thread::sleep(Duration::from_millis(1));
        }
        seen.store(true, Ordering::Release);
        Err("stopped".to_owned())
    });
    let made = with_limits("await pm.sendRequest('http://api.test/slow');", |limits| {
        limits.waiting = Duration::from_millis(50);
    });
    let outcome = run(&made, &host);
    assert_eq!(
        outcome.error.map(|error| error.fault),
        Some(ScriptFault::WaitedTooLong(Duration::from_millis(50)))
    );
    assert!(was_stopped.load(Ordering::Acquire));
}

#[test]
fn several_sends_run_side_by_side_and_not_all_at_once() {
    let meeting = Arc::new(Barrier::new(4));
    let host = Host::new(move |_, _| {
        meeting.wait();
        Ok(json_answer("{}"))
    });
    let source = "const all = await Promise.all([1, 2, 3, 4].map((at) => pm.sendRequest(`http://api.test/${at}`)));\n\
                  console.log(all.length);";
    assert_eq!(run(&order(source), &host).error, None);
    assert_eq!(host.lines(), ["4"]);

    let now = Arc::new(AtomicUsize::new(0));
    let most = Arc::new(AtomicUsize::new(0));
    let (going, peak) = (Arc::clone(&now), Arc::clone(&most));
    let host = Host::new(move |_, _| {
        peak.fetch_max(going.fetch_add(1, Ordering::AcqRel) + 1, Ordering::AcqRel);
        thread::sleep(Duration::from_millis(2));
        going.fetch_sub(1, Ordering::AcqRel);
        Ok(json_answer("{}"))
    });
    let source =
        "await Promise.all(Array.from({ length: 200 }, () => pm.sendRequest('http://api.test/')));";
    assert_eq!(run(&order(source), &host).error, None);
    let most = most.load(Ordering::Acquire);
    assert!((2..=16).contains(&most), "{most} at once");

    let source =
        "for (let at = 0; at < 5000; at += 1) pm.sendRequest('http://api.test/', () => {});";
    assert_eq!(
        fault(&order(source)).0,
        Some(ScriptFault::Thrown(
            "Error: too many requests wait for an answer".to_owned()
        ))
    );
}

#[test]
fn nothing_of_a_script_reaches_the_next_one() {
    let spoil = "Object.prototype.leak = 1; Array.prototype.map = null; globalThis.leak = 1; leaked = 2;\n\
                 pm.test = () => {}; pm.leak = 1; Object.getPrototypeOf(pm.environment).get = () => 'spoiled';\n\
                 require('lodash').leak = 1; require('chai').Assertion.prototype.assert = () => {};\n\
                 pm.environment.set('left', 'x'); JSON.parse = () => 5; Math.random = () => 0.5;";
    let mut first = order(spoil);
    first.levels_nearest_first = vec![level(Level::Environment, &[("host", "a.test")])];
    run(&first, &Host::silent());

    let host = Host::silent();
    let mut second = order(
        "console.log(typeof leak, typeof leaked, ({}).leak, pm.leak, typeof [].map, require('lodash').leak);\n\
         console.log(pm.environment.get('host'), pm.environment.get('left'), JSON.parse('{\"a\":1}').a);\n\
         pm.test('fails', () => pm.expect(1).to.equal(2));",
    );
    second.levels_nearest_first = first.levels_nearest_first.clone();
    let outcome = run(&second, &host);
    assert_eq!(outcome.error, None);
    assert_eq!(
        host.lines(),
        [
            "undefined undefined undefined undefined function undefined",
            "a.test undefined 1"
        ]
    );
    assert!(matches!(
        outcome.tests[0].verdict,
        TestVerdict::Failed { .. }
    ));
}

#[test]
fn scripts_run_at_the_same_time_without_mixing() {
    thread::scope(|scope| {
        for runner in 0..6 {
            scope.spawn(move || {
                for round in 0..5 {
                    let host = Host::silent();
                    let source = format!(
                        "pm.expect(1).to.equal(1); await new Promise((next) => setTimeout(next, 2)); console.log('{runner}-{round}');"
                    );
                    assert_eq!(run(&order(&source), &host).error, None);
                    assert_eq!(host.lines(), [format!("{runner}-{round}")]);
                }
            });
        }
    });
}

#[test]
fn one_printed_text_has_a_most_length() {
    let host = Host::silent();
    let outcome = run(
        &order(
            "console.log('ก'.repeat(100000));\n\
             console.error(new Array(1000000).fill({ a: 'xxxxxxxxxx' }));\n\
             pm.test('t'.repeat(200000), () => { throw new Error('e'.repeat(200000)); });\n\
             throw new Error('z'.repeat(200000));",
        ),
        &host,
    );
    let printed = host.printed.lock().unwrap();
    assert_eq!(printed.len(), 2);
    assert_eq!(printed[1].kind, LineKind::Error);
    let TestVerdict::Failed { reason, .. } = &outcome.tests[0].verdict else {
        panic!("{:?}", outcome.tests[0]);
    };
    let error = outcome.error.unwrap().to_string();
    for text in [
        &printed[0].text,
        &printed[1].text,
        &outcome.tests[0].name,
        reason,
        &error,
    ] {
        assert!(
            (60_000..=64 * 1024 + 3).contains(&text.len()),
            "{}",
            text.len()
        );
        assert!(text.contains('…'));
    }
}

#[test]
fn a_script_never_sees_the_authentication_and_cannot_name_a_file() {
    let secret = "made-up-secret-value";
    let mut made = order(
        "const seen = [];\n\
         const walk = (value) => {\n\
           if (value === null || typeof value !== 'object' || seen.includes(value)) return;\n\
           seen.push(value);\n\
           for (let at = value; at; at = Object.getPrototypeOf(at)) {\n\
             for (const name of Reflect.ownKeys(at)) {\n\
               const found = Object.getOwnPropertyDescriptor(at, name);\n\
               if ('value' in found) { if (String(found.value?.toString?.call?.(found.value) ?? '').includes('made-up-secret')) console.log('found', String(name)); walk(found.value); }\n\
             }\n\
           }\n\
         };\n\
         walk(pm.request); console.log(JSON.stringify(pm.request), pm.request);",
    );
    made.request.auth = Some(AuthData(Extra::from([
        ("type".to_owned(), json!("bearer")),
        ("token".to_owned(), json!(secret)),
    ])));
    let host = Host::silent();
    let outcome = run(&made, &host);
    assert_eq!(outcome.error, None);
    assert_eq!(outcome.request, made.request);
    let lines = host.lines();
    assert_eq!(lines.len(), 1);
    assert!(!lines[0].contains(secret), "{}", lines[0]);

    for name in ["pm.request.auth", "pm.request.certificate"] {
        for source in [
            format!("console.log({name});"),
            format!("{name} = {{ type: 'noauth' }};"),
        ] {
            made.source = source;
            assert_eq!(
                fault(&made),
                (Some(ScriptFault::NotSupported(name.to_owned())), Some(1))
            );
        }
    }

    let new_file = Some(ScriptFault::NotSupported("pm.request.body.file".to_owned()));
    for source in [
        "pm.request.body = { mode: 'file', file: { src: '/etc/hosts' } };",
        "pm.request.body = { mode: 'formdata', formdata: [{ key: 'a', type: 'file', src: '/etc/hosts' }] };",
    ] {
        assert_eq!(fault(&order(source)).0, new_file);
    }
    let source =
        "pm.sendRequest({ url: 'http://api.test', body: { mode: 'file', file: '/etc/hosts' } });";
    assert_eq!(
        fault(&order(source)).0,
        Some(ScriptFault::NotSupported(
            "pm.sendRequest with a file".to_owned()
        ))
    );
    let mut chosen = order("pm.request.headers.add({ key: 'a', value: 'b' });");
    chosen.request.body = Body::FormData {
        rows: vec![FormRow {
            name: "photo".to_owned(),
            value: FormValue::Attached("/chosen/photo.png".to_owned()),
            content_type: "image/png".to_owned(),
            enabled: true,
            description: "a photo".to_owned(),
            extra: Extra::new(),
        }],
        extra: Extra::new(),
    };
    let outcome = run(&chosen, &Host::silent());
    assert_eq!(outcome.error, None);
    assert_eq!(outcome.request.body, chosen.request.body);
}

#[test]
fn what_is_not_supported_ends_the_script_with_its_name_and_line() {
    let answers = after("", json_answer("{}"));
    for (source, name) in [
        (
            "\ntry { pm.mock; } catch { }\nconsole.log('goes on');",
            "pm.mock",
        ),
        ("\npm.test('x', () => pm.mock.set('<b></b>'));", "pm.mock"),
        (
            "\npm.execution.runRequest('id');",
            "pm.execution.runRequest",
        ),
        ("\nrequire('cheerio');", "require('cheerio')"),
        ("\ncheerio.load('');", "cheerio"),
        ("\nxml2Json('<a/>');", "xml2Json"),
        ("\ntv4.validate(1, {});", "tv4"),
        ("\nBuffer.from('x');", "Buffer"),
        ("\npm.response.stream;", "pm.response.stream"),
        ("\ncrypto.subtle;", "crypto.subtle"),
        (
            "\npm.variables.replaceIn('{{$randomFirstName}}');",
            "{{$randomFirstName}}",
        ),
        (
            "\npm.sendRequest({ url: 'http://api.test', auth: { type: 'ntlm' } });",
            "pm.sendRequest with auth ntlm",
        ),
        ("\nawait null; pm.mock;", "pm.mock"),
        ("\nsetTimeout(() => pm.mock, 1);", "pm.mock"),
    ] {
        let mut made = answers.clone();
        made.source = source.to_owned();
        let host = Host::silent();
        let error = run(&made, &host).error.unwrap();
        assert_eq!(
            error.fault,
            ScriptFault::NotSupported(name.to_owned()),
            "{source}"
        );
        assert_eq!(error.line, Some(2), "{source}");
        assert_eq!(error.to_string(), format!("{name} is not supported"));
        assert_eq!(host.lines(), [""; 0], "{source}");
    }
}

#[test]
fn sends_leave_without_authentication_of_the_request() {
    let sent: Arc<Mutex<Vec<Request>>> = Arc::default();
    let seen = Arc::clone(&sent);
    let host = Host::new(move |request, _| {
        seen.lock().unwrap().push(request.clone());
        Ok(json_answer("{}"))
    });
    let mut made = order("await pm.sendRequest(pm.request);");
    made.request.auth = Some(AuthData(Extra::from([
        ("type".to_owned(), json!("bearer")),
        ("token".to_owned(), json!("made-up")),
    ])));
    assert_eq!(run(&made, &host).error, None);
    let auth = sent.lock().unwrap()[0].auth.clone();
    assert_eq!(
        auth,
        Some(AuthData(Extra::from([("type".to_owned(), json!("none"))])))
    );
}
