#![expect(clippy::unwrap_used, reason = "a failed step of a test should stop it")]

mod common;

use std::collections::BTreeMap;
use std::fs;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use common::{Host, Jar, TIME_ON_A_SLOW_COMPUTER, after, answer, files, level, order, run};
use pirap_application::ports::{
    Answer, CookieJar, LineKind, NextRequest, ScriptLevel, ScriptLine, ScriptOrder, ScriptOutcome,
    ScriptValue, TestVerdict, ValueChange,
};
use pirap_domain::request::{Body, FormRow, FormValue, GraphQl, RawLanguage, Request};
use pirap_domain::{Extra, HeaderEntry, Level};
use serde_json::{Map, Value, json};

const HOST: &str = "api.test";
const NEXT_SCRIPT: &str = "// next script\n";
type Values = &'static [(&'static str, &'static str)];

const LEVELS: [(Level, &str, Values); 3] = [
    (
        Level::Environment,
        "environment",
        &[
            ("host", HOST),
            ("token", "abc-1"),
            ("nested", "{{token}}-x"),
            ("shared", "environment"),
        ],
    ),
    (
        Level::Collection,
        "collection",
        &[("shared", "collection"), ("only_collection", "c")],
    ),
    (
        Level::Global,
        "global",
        &[("shared", "global"), ("only_global", "g")],
    ),
];

fn read(name: &str) -> Value {
    let path = files("pm_api").join(name);
    serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap()
}

fn text(value: &Value) -> String {
    value.as_str().unwrap_or_default().to_owned()
}

fn entry(row: &Value) -> HeaderEntry {
    HeaderEntry {
        name: text(&row["key"]),
        value: text(&row["value"]),
        enabled: row["disabled"] != true,
        description: String::new(),
        extra: Extra::new(),
    }
}

fn rows(list: &Value) -> impl Iterator<Item = &Value> {
    list.as_array().into_iter().flatten()
}

fn body(given: &Value) -> Body {
    match given["mode"].as_str() {
        None => Body::default(),
        Some("raw") => Body::Raw {
            language: serde_json::from_value(given["options"]["raw"]["language"].clone())
                .unwrap_or(RawLanguage::Text),
            text: text(&given["raw"]),
            extra: Extra::new(),
        },
        Some("urlencoded") => Body::Urlencoded {
            rows: rows(&given["urlencoded"]).map(entry).collect(),
            extra: Extra::new(),
        },
        Some("formdata") => Body::FormData {
            rows: rows(&given["formdata"])
                .map(|row| FormRow {
                    name: text(&row["key"]),
                    value: FormValue::Value(text(&row["value"])),
                    content_type: String::new(),
                    enabled: true,
                    description: String::new(),
                    extra: Extra::new(),
                })
                .collect(),
            extra: Extra::new(),
        },
        Some("graphql") => Body::GraphQl(GraphQl {
            query: text(&given["graphql"]["query"]),
            variables: text(&given["graphql"]["variables"]),
            operation: text(&given["graphql"]["operationName"]),
            extra: Extra::new(),
        }),
        Some(mode) => panic!("no body of mode {mode}"),
    }
}

fn percent(text: &str) -> String {
    text.bytes()
        .map(|byte| match byte {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'_' | b'.' => {
                char::from(byte).to_string()
            }
            _ => format!("%{byte:02X}"),
        })
        .collect()
}

fn form(rows: &[HeaderEntry], write: impl Fn(&str) -> String) -> String {
    let pairs: Vec<String> = rows
        .iter()
        .filter(|row| row.enabled)
        .map(|row| format!("{}={}", write(&row.name), write(&row.value)))
        .collect();
    pairs.join("&")
}

fn echo(request: &Request, path: &str) -> Answer {
    let mut headers: Map<String, Value> = request
        .headers
        .iter()
        .map(|header| (header.name.to_lowercase(), json!(header.value)))
        .collect();
    let body = match &request.body {
        Body::None { .. } => String::new(),
        Body::Raw { text, .. } => text.clone(),
        Body::Urlencoded { rows, .. } => {
            headers.insert(
                "content-type".to_owned(),
                json!("application/x-www-form-urlencoded"),
            );
            form(rows, percent)
        }
        other => panic!("the echo does not know {other:?}"),
    };
    let seen = json!({ "method": request.method, "url": path, "headers": headers, "body": body });
    common::json_answer(&seen.to_string())
}

fn respond(routes: &Value, request: &Request) -> Result<Answer, String> {
    let Some(path) = request.url.strip_prefix(&format!("http://{HOST}")) else {
        return Err("the connection was refused".to_owned());
    };
    let route = &routes[path.split('?').next().unwrap()];
    if route["echo"] == true {
        return Ok(echo(request, path));
    }
    let status = route["status"].as_u64().unwrap() as u16;
    let body = text(&route["body"]);
    let length = body.len().to_string();
    let mut headers: Vec<(&str, &str)> = rows(&route["headers"])
        .map(|header| (header[0].as_str().unwrap(), header[1].as_str().unwrap()))
        .collect();
    if status != 204 {
        headers.push(("Content-Length", &length));
    }
    Ok(answer(
        status,
        route["reason"].as_str().unwrap(),
        &headers,
        &body,
    ))
}

fn wait_for_a_line(printed: &Mutex<Vec<ScriptLine>>) {
    let deadline = Instant::now() + TIME_ON_A_SLOW_COMPUTER;
    while printed.lock().unwrap().is_empty() && Instant::now() < deadline {
        thread::sleep(Duration::from_millis(1));
    }
}

fn header(name: &str, value: &str) -> HeaderEntry {
    entry(&json!({ "key": name, "value": value }))
}

fn case_order(name: &str, script: &str, case: &Value, routes: &Value) -> ScriptOrder {
    let is_before = name.starts_with("before-");
    let default = if is_before { "/echo" } else { "/order" };
    let path = case["path"].as_str().unwrap_or(default);
    let host = if is_before { "{{host}}" } else { HOST };
    let request = Request {
        method: case["method"].as_str().unwrap_or("GET").to_owned(),
        url: format!("http://{host}{path}?status=pending&empty="),
        headers: vec![header("X-One", "1"), header("X-Gone", "x")],
        body: body(&case["body"]),
        ..Request::default()
    };
    let mut made = if is_before {
        order(script)
    } else {
        after(script, respond(routes, &request).unwrap())
    };
    made.request = request;
    made.levels_nearest_first = LEVELS
        .iter()
        .map(|(kind, _, values)| level(*kind, values))
        .collect();
    made
}

fn with_changes(levels: &[ScriptLevel], changes: &[ValueChange]) -> Vec<ScriptLevel> {
    let mut levels = levels.to_vec();
    if levels.iter().all(|level| level.level != Level::Run) {
        levels.insert(0, level(Level::Run, &[]));
    }
    for change in changes {
        let held = levels.iter_mut().find(|held| held.level == change.level);
        let values = &mut held.unwrap().values;
        match &change.value {
            Some(value) => values.insert(change.name.clone(), value.clone()),
            None => values.remove(&change.name),
        };
    }
    levels
}

fn run_every_part(first: &ScriptOrder, host: &Host) -> ScriptOutcome {
    let mut parts = first.source.split(NEXT_SCRIPT);
    let mut order = first.clone();
    order.source = parts.next().unwrap().to_owned();
    let mut whole = run(&order, host);
    for part in parts {
        order.source = part.to_owned();
        order.request = whole.request.clone();
        order.levels_nearest_first = with_changes(&first.levels_nearest_first, &whole.changes);
        let next = run(&order, host);
        whole.changes.extend(next.changes);
        whole.tests.extend(next.tests);
        whole.next = next.next.or(whole.next);
        whole.request = next.request;
        whole.skips_request |= next.skips_request;
        whole.error = whole.error.or(next.error);
    }
    whole
}

fn filled(text: &str, values: &BTreeMap<String, String>) -> String {
    values.iter().fold(text.to_owned(), |text, (name, value)| {
        text.replace(&format!("{{{{{name}}}}}"), value)
    })
}

fn sent(outcome: &ScriptOutcome) -> Value {
    if outcome.skips_request {
        return Value::Null;
    }
    let mut values: BTreeMap<String, String> = BTreeMap::new();
    for (_, _, held) in LEVELS.iter().rev() {
        values.extend(
            held.iter()
                .map(|(name, value)| ((*name).to_owned(), (*value).to_owned())),
        );
    }
    for change in &outcome.changes {
        values.insert(
            change.name.clone(),
            change
                .value
                .clone()
                .map(ScriptValue::into_text)
                .unwrap_or_default(),
        );
    }
    let request = &outcome.request;
    let mut url = filled(&request.url, &values);
    for variable in &request.path_variables {
        url = url.replace(&format!(":{}", variable.name), &variable.value);
    }
    let mut target = url
        .strip_prefix(&format!("http://{HOST}"))
        .unwrap()
        .to_owned();
    if let Some(at) = target.find('#') {
        target.truncate(at);
    }
    let more = form(&request.params, |part| {
        filled(part, &values).replace(' ', "%20")
    });
    if !more.is_empty() {
        target.push(if target.contains('?') { '&' } else { '?' });
        target.push_str(&more);
    }
    let mut headers: Vec<[String; 2]> = request
        .headers
        .iter()
        .filter(|header| header.enabled)
        .map(|header| [header.name.clone(), filled(&header.value, &values)])
        .collect();
    headers.sort();
    let body = match &request.body {
        Body::None { .. } => json!(""),
        Body::Raw { text, .. } => json!(filled(text, &values)),
        Body::Urlencoded { rows, .. } => json!(filled(&form(rows, str::to_owned), &values)),
        Body::FormData { rows, .. } => rows
            .iter()
            .map(|row| match &row.value {
                FormValue::Value(value) => json!([row.name, value]),
                FormValue::Attached(path) => json!([row.name, path]),
            })
            .collect(),
        Body::GraphQl(graphql) => json!(
            json!({
                "query": graphql.query,
                "operationName": graphql.operation,
                "variables": serde_json::from_str::<Value>(&graphql.variables).unwrap(),
            })
            .to_string()
        ),
        Body::Binary { file, .. } => json!(file),
    };
    json!({ "method": request.method, "target": target, "headers": headers, "body": body })
}

fn observed(name: &str, outcome: &ScriptOutcome, host: &Host) -> Value {
    let tests: Vec<Value> = outcome
        .tests
        .iter()
        .map(|test| match &test.verdict {
            TestVerdict::Passed => json!({ "name": test.name, "verdict": "passed" }),
            TestVerdict::Skipped => json!({ "name": test.name, "verdict": "skipped" }),
            TestVerdict::Failed { reason, .. } => {
                json!({ "name": test.name, "verdict": "failed", "reason": reason })
            }
        })
        .collect();
    let printed = host.printed.lock().unwrap();
    let console: Vec<Value> = printed
        .iter()
        .map(|line| {
            let kind = match line.kind {
                LineKind::Log => "log",
                LineKind::Info => "info",
                LineKind::Warn => "warn",
                LineKind::Error => "error",
            };
            json!({ "kind": kind, "text": line.text })
        })
        .collect();
    let mut changes: BTreeMap<&str, BTreeMap<&str, Value>> = BTreeMap::new();
    for change in &outcome.changes {
        let Some((_, level, held)) = LEVELS.iter().find(|(level, ..)| *level == change.level)
        else {
            continue;
        };
        let before = held.iter().find(|(name, _)| *name == change.name);
        if before.map(|(_, value)| *value) != change.value.as_ref().map(ScriptValue::text) {
            changes.entry(level).or_default().insert(
                &change.name,
                json!(change.value.as_ref().map(ScriptValue::text)),
            );
        }
    }
    let mut seen = json!({
        "tests": tests,
        "console": console,
        "error": outcome.error.as_ref().map(ToString::to_string),
        "changes": changes,
    });
    match &outcome.next {
        None => {}
        Some(NextRequest::End) => seen["next"] = Value::Null,
        Some(NextRequest::Named(next)) => seen["next"] = json!(next),
    }
    if name.starts_with("before-") {
        seen["is_skipped"] = json!(outcome.skips_request);
        seen["request"] = sent(outcome);
    }
    seen
}

fn take_cookies(jar: &Jar, answer: &Answer) {
    for (name, value) in &answer.headers {
        if name == "Set-Cookie" {
            jar.take("http://api.test/", std::slice::from_ref(value));
        }
    }
}

fn comparable(mut seen: Value) -> Value {
    if let Some(tests) = seen["tests"].as_array_mut() {
        for test in tests.iter_mut() {
            if let Some(reason) = test["reason"].as_str() {
                test["reason"] = json!(reason.trim_end_matches([':', ' ']));
            }
        }
        tests.sort_by_key(|test| text(&test["name"]));
    }
    seen
}

#[test]
fn every_script_gives_what_newman_recorded() {
    let record = read("record.json");
    let cases = read("cases.json");
    let routes = Arc::new(read("server.json"));
    let mut scripts: Vec<_> = fs::read_dir(files("pm_api/cases"))
        .unwrap()
        .map(|file| file.unwrap().path())
        .collect();
    scripts.sort();
    assert!(scripts.len() >= 40, "{} scripts", scripts.len());
    let mut wrong = Vec::new();
    for path in &scripts {
        let name = path.file_stem().unwrap().to_str().unwrap();
        let script = fs::read_to_string(path).unwrap();
        let order = case_order(name, &script, &cases[name], &routes);
        let answers = Arc::clone(&routes);
        let jar = Arc::new(Jar::default());
        let cookies = Arc::clone(&jar);
        let waits = cases[name]["answers_after_a_line"]
            .as_str()
            .map(str::to_owned);
        let mut host = Host::silent();
        let printed = Arc::clone(&host.printed);
        host.respond = Box::new(move |request, _| {
            if waits
                .as_deref()
                .is_some_and(|path| request.url.ends_with(path))
            {
                wait_for_a_line(&printed);
            }
            let answer = respond(&answers, request)?;
            take_cookies(&cookies, &answer);
            Ok(answer)
        });
        if let Some(answer) = &order.answer {
            take_cookies(&jar, answer);
        }
        host.jar = Some(jar);
        let outcome = run_every_part(&order, &host);
        let mut wanted = record["cases"][name].clone();
        assert!(wanted.is_object(), "{name} has no record");
        let on_purpose = wanted.as_object_mut().unwrap().remove("on_purpose");
        let newman = comparable(wanted.clone());
        if let Some(on_purpose) = &on_purpose {
            assert!(on_purpose["why"].is_string(), "{name} does not say why");
            for (part, value) in on_purpose["pirap"].as_object().unwrap() {
                wanted[part] = value.clone();
            }
        }
        let wanted = comparable(wanted);
        let seen = comparable(observed(name, &outcome, &host));
        if on_purpose.is_some() && wanted == newman {
            wrong.push(format!("{name}: nothing differs from Newman any more"));
        }
        for part in [
            "tests",
            "console",
            "error",
            "changes",
            "next",
            "is_skipped",
            "request",
        ] {
            if seen.get(part) != wanted.get(part) {
                wrong.push(format!(
                    "{name}, {part}\n  wanted {}\n  got    {}",
                    wanted.get(part).unwrap_or(&Value::Null),
                    seen.get(part).unwrap_or(&Value::Null)
                ));
            }
        }
    }
    assert!(wrong.is_empty(), "\n{}", wrong.join("\n"));
}
