#![expect(clippy::unwrap_used, reason = "a failed step of a test should stop it")]

mod common;

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use common::{Host, TIME_ON_A_SLOW_COMPUTER, order, run};
use pirap_application::ports::{
    ScriptFault, ScriptOutcome, ScriptRunner, StopSwitch, VaultAction, VaultCall, VaultRefusal,
    VaultUse,
};
use pirap_domain::SecretValue;
use pirap_script::QuickJs;

type Kept = Arc<Mutex<BTreeMap<String, String>>>;

fn vault_with(values: &[(&str, &str)]) -> (Host, Kept) {
    let values = values.iter();
    let values = values.map(|(name, value)| ((*name).to_owned(), (*value).to_owned()));
    let kept: Kept = Arc::new(Mutex::new(values.collect()));
    let of_the_host = kept.clone();
    let mut host = Host::silent();
    host.vault = Box::new(move |call, _| {
        let mut values = of_the_host.lock().unwrap();
        Ok(match &call.wanted {
            VaultUse::Read => values.get(&call.name).map(SecretValue::new),
            VaultUse::Write(value) => {
                values.insert(call.name.clone(), value.expose().to_owned());
                None
            }
            VaultUse::Delete => {
                values.remove(&call.name);
                None
            }
        })
    });
    (host, kept)
}

fn refusing(refusal: VaultRefusal) -> Host {
    let mut host = Host::silent();
    host.vault = Box::new(move |_, _| Err(refusal.clone()));
    host
}

fn fault(outcome: ScriptOutcome) -> Option<(ScriptFault, Option<u32>)> {
    outcome.error.map(|error| (error.fault, error.line))
}

#[test]
fn the_examples_of_the_documentation_give_the_same_results() {
    let (host, kept) = vault_with(&[("secretKey", "old")]);
    let read = r#"console.log(await pm.vault.get("secretKey"));"#;
    assert_eq!(run(&order(read), &host).error, None);
    let write = r#"await pm.vault.set("secretKey", "newValue");"#;
    assert_eq!(run(&order(write), &host).error, None);
    assert_eq!(run(&order(read), &host).error, None);
    assert_eq!(host.lines(), ["old", "newValue"]);
    let delete = r#"await pm.vault.unset("secretKey");"#;
    assert_eq!(run(&order(delete), &host).error, None);
    assert!(kept.lock().unwrap().is_empty());
}

#[test]
fn every_method_gives_a_promise_and_a_missing_key_is_undefined() {
    let (host, _) = vault_with(&[]);
    let source = "const all = [pm.vault.get('a'), pm.vault.set('a', 'b'), pm.vault.unset('a')];\n\
                  console.log(all.every((one) => one instanceof Promise), (await Promise.all(all)).every((one) => one === undefined));\n\
                  pm.vault.get('a').then((value) => console.log(typeof value));";
    assert_eq!(run(&order(source), &host).error, None);
    assert_eq!(host.lines(), ["true true", "undefined"]);
}

#[test]
fn what_is_not_a_text_is_kept_as_one_and_nothing_is_kept_for_no_value() {
    let (host, kept) = vault_with(&[]);
    let source = "await pm.vault.set('number', 7);\n\
                  await pm.vault.set('object', { a: [1] });\n\
                  for (const wrong of [() => pm.vault.set('x'), () => pm.vault.set('x', null), () => pm.vault.set('', 'x'), () => pm.vault.get(7)]) {\n\
                    await wrong().catch((error) => console.log(error.name));\n\
                  }";
    assert_eq!(run(&order(source), &host).error, None);
    assert_eq!(host.lines(), ["TypeError"; 4]);
    let expected = [("number", "7"), ("object", r#"{"a":[1]}"#)];
    let expected = expected.map(|(name, value)| (name.to_owned(), value.to_owned()));
    assert_eq!(*kept.lock().unwrap(), BTreeMap::from(expected));
}

#[test]
fn the_host_is_told_the_key_the_action_and_the_line() {
    let told: Arc<Mutex<Vec<VaultCall>>> = Arc::default();
    let seen = told.clone();
    let mut host = Host::silent();
    host.vault = Box::new(move |call, _| {
        seen.lock().unwrap().push(call.clone());
        Ok(None)
    });
    let source =
        "\nawait pm.vault.get('a');\n\nawait pm.vault.set('b', 'c');\nawait pm.vault.unset('d');";
    assert_eq!(run(&order(source), &host).error, None);
    let told = told.lock().unwrap();
    let told = told
        .iter()
        .map(|call| (call.name.as_str(), call.wanted.action(), call.line));
    assert_eq!(
        told.collect::<Vec<_>>(),
        [
            ("a", VaultAction::Read, Some(2)),
            ("b", VaultAction::Write, Some(4)),
            ("d", VaultAction::Delete, Some(5)),
        ]
    );
}

#[test]
fn no_stops_the_script_at_that_line_even_when_it_is_caught_or_not_awaited() {
    for call in [
        "await pm.vault.get('key');",
        "pm.vault.get('key');",
        "try { await pm.vault.get('key'); } catch { }",
        "pm.vault.set('key', 'x').catch(() => {});",
    ] {
        let source = format!(
            "console.log('before');\n{call}\nconsole.log('after');\npm.environment.set('a', 'b');"
        );
        let host = refusing(VaultRefusal::NotAllowed);
        let outcome = run(&order(&source), &host);
        assert_eq!(outcome.changes, [], "{call}");
        assert_eq!(
            fault(outcome),
            Some((ScriptFault::VaultNotAllowed, Some(2))),
            "{call}"
        );
        assert_eq!(host.lines(), ["before"], "{call}");
    }
}

#[test]
fn a_failure_of_the_vault_is_an_error_that_a_script_can_catch() {
    let host = refusing(VaultRefusal::Failed("the vault is broken".to_owned()));
    let caught = "await pm.vault.get('key').catch((error) => console.log(error.message));";
    assert_eq!(run(&order(caught), &host).error, None);
    assert_eq!(host.lines(), ["the vault is broken"]);
    let thrown = run(&order("\nawait pm.vault.get('key');"), &host);
    let reason = ScriptFault::Thrown("Error: the vault is broken".to_owned());
    assert_eq!(fault(thrown), Some((reason, Some(2))));
}

#[test]
fn the_time_of_the_question_does_not_count() {
    let mut host = Host::silent();
    host.vault = Box::new(|_, _| {
        thread::sleep(Duration::from_millis(900));
        Ok(Some(SecretValue::new("x")))
    });
    let mut order = order("console.log(await pm.vault.get('key'));");
    order.limits.running = Duration::from_millis(500);
    order.limits.waiting = Duration::from_millis(500);
    assert_eq!(run(&order, &host).error, None);
    assert_eq!(host.lines(), ["x"]);
}

#[test]
fn stop_ends_an_open_question() {
    let stop = StopSwitch::default();
    let pressed = stop.clone();
    let mut host = Host::silent();
    host.vault = Box::new(move |_, asked| {
        pressed.stop();
        let began = Instant::now();
        while !asked.is_stopped() && began.elapsed() < TIME_ON_A_SLOW_COMPUTER {
            thread::yield_now();
        }
        assert!(asked.is_stopped());
        Ok(Some(SecretValue::new("x")))
    });
    let order = order("await pm.vault.get('key');\nconsole.log('after');");
    let outcome = QuickJs.run(&order, &host, &stop);
    assert_eq!(
        outcome.error.map(|error| error.fault),
        Some(ScriptFault::Stopped)
    );
    assert!(host.lines().is_empty());
}

#[test]
fn an_answer_that_comes_as_stop_is_pressed_does_not_reach_the_script() {
    let stop = StopSwitch::default();
    let pressed = stop.clone();
    let mut host = Host::silent();
    host.vault = Box::new(move |_, _| {
        pressed.stop();
        Ok(Some(SecretValue::new("x")))
    });
    let order = order("await pm.vault.get('key');\nconsole.log('after');");
    let outcome = QuickJs.run(&order, &host, &stop);
    assert_eq!(fault(outcome), Some((ScriptFault::Stopped, Some(1))));
    assert!(host.lines().is_empty());
}
