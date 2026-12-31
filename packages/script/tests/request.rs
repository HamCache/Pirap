#![expect(clippy::unwrap_used, reason = "a failed step of a test should stop it")]

mod common;

use common::{Host, after, answer, json_answer, order, run};
use pirap_domain::request::Request;
use pirap_domain::{Extra, HeaderEntry};
use serde_json::json;

fn row(name: &str, value: &str, enabled: bool) -> HeaderEntry {
    HeaderEntry {
        name: name.to_owned(),
        value: value.to_owned(),
        enabled,
        description: format!("about {name}"),
        extra: Extra::from([("kept".to_owned(), json!(name))]),
    }
}

fn typed() -> Request {
    Request {
        method: "GET".to_owned(),
        url: "http://{{host}}/a b/{{id}}?q=ก&x={{y}}&&flag".to_owned(),
        params: vec![row("on", "1", true), row("off", "2", false)],
        headers: vec![row("X-One", "1", true), row("X-Two", "2", false)],
        ..Request::default()
    }
}

#[test]
fn a_script_that_changes_nothing_gives_the_same_request_back() {
    for source in [
        ";",
        "pm.request.url.toString(); pm.request.headers.get('X-One'); JSON.stringify(pm.request);",
        "pm.request.headers.add({ key: 'a', value: 'b' }); pm.request.headers.remove('a');",
    ] {
        let mut made = order(source);
        made.request = typed();
        let outcome = run(&made, &Host::silent());
        assert_eq!(outcome.error, None);
        assert_eq!(outcome.request, made.request, "{source}");
    }
}

#[test]
fn a_changed_row_keeps_what_the_script_cannot_see() {
    let mut made = order(
        "pm.request.headers.upsert({ key: 'X-One', value: 'changed' });\n\
         pm.request.headers.add({ key: 'X-New', value: 'n' });\n\
         pm.request.url.query.one('off').disabled = false;",
    );
    made.request = typed();
    let outcome = run(&made, &Host::silent());
    assert_eq!(outcome.error, None);
    let mut wanted = typed();
    wanted.headers[0].value = "changed".to_owned();
    wanted.headers.push(HeaderEntry {
        name: "X-New".to_owned(),
        value: "n".to_owned(),
        enabled: true,
        description: String::new(),
        extra: Extra::new(),
    });
    wanted.params[1].enabled = true;
    assert_eq!(outcome.request, wanted);
}

#[test]
fn a_change_after_the_answer_is_not_a_change_of_the_request() {
    let mut made = after(
        "pm.request.headers.clear(); pm.request.method = 'POST';",
        json_answer("{}"),
    );
    made.request = typed();
    let outcome = run(&made, &Host::silent());
    assert_eq!(outcome.error, None);
    assert_eq!(outcome.request, typed());
}

#[test]
fn a_change_before_an_error_is_kept_with_the_error() {
    let mut made =
        order("pm.environment.set('a', '1'); pm.test('x', () => {}); throw new Error('late');");
    made.request = typed();
    let outcome = run(&made, &Host::silent());
    assert_eq!(outcome.error.unwrap().to_string(), "Error: late");
    assert_eq!(outcome.changes.len(), 1);
    assert_eq!(outcome.tests.len(), 1);
}

#[test]
fn an_answer_is_read_in_its_own_encoding() {
    let mut thai = answer(
        200,
        "OK",
        &[("Content-Type", "text/plain; charset=TIS-620")],
        "",
    );
    thai.body = vec![0xca, 0xc7, 0xd1, 0xca];
    let host = Host::silent();
    assert_eq!(
        run(&after("console.log(pm.response.text());", thai), &host).error,
        None
    );
    assert_eq!(host.lines(), ["สวัส"]);
}

#[test]
fn the_classes_of_the_web_work_as_in_a_browser() {
    let host = Host::silent();
    let source = "const url = new URL('../b?x=1&x=2#h', 'https://u:p@a.test:8443/c/d/e');\n\
         console.log(url.href, url.origin, url.port, url.pathname, url.search, url.hash);\n\
         url.searchParams.append('y', 'ก ข'); url.pathname = '/z'; url.port = '443';\n\
         console.log(String(url), url.searchParams.getAll('x').join());\n\
         console.log(URL.canParse('nope'), (() => { try { new URL('nope'); } catch (error) { return error.name; } })());\n\
         const query = new URLSearchParams({ a: '1 2', b: '&' }); query.set('a', '3'); query.delete('b');\n\
         console.log(String(query), [...new URLSearchParams('?k=v&k=w')].join('|'), query.get('none'));\n\
         const bytes = new TextEncoder().encode('ก€'); console.log([...bytes].join());\n\
         console.log(new TextDecoder().decode(bytes), new TextDecoder('windows-874').decode(new Uint8Array([0xa1])));\n\
         console.log(atob(btoa('hi')), crypto.randomUUID().length, new Set(crypto.getRandomValues(new Uint8Array(64))).size > 8);";
    let outcome = run(&order(source), &host);
    assert_eq!(outcome.error, None);
    assert_eq!(
        host.lines(),
        [
            "https://u:p@a.test:8443/c/b?x=1&x=2#h https://a.test:8443 8443 /c/b ?x=1&x=2 #h",
            "https://u:p@a.test/z?x=1&x=2&y=%E0%B8%81+%E0%B8%82#h 1,2",
            "false TypeError",
            "a=3 k,v|k,w null",
            "224,184,129,226,130,172",
            "ก€ ก",
            "hi 36 true",
        ]
    );
}

#[test]
fn a_printed_line_an_error_and_a_failed_test_know_their_line() {
    let host = Host::silent();
    let outcome = run(
        &order(
            "console.log('first');\n\npm.test('x', () => {\n  pm.expect(1).to.equal(2);\n});\n  null.a;",
        ),
        &host,
    );
    assert_eq!(host.printed.lock().unwrap()[0].line, Some(1));
    let shown = format!("{:?}", outcome.tests[0].verdict);
    assert!(shown.contains("line: Some(4)"), "{shown}");
    let error = outcome.error.unwrap();
    assert_eq!(error.line, Some(6));
    assert!(
        error.column.is_some_and(|column| (3..=8).contains(&column)),
        "{error:?}"
    );
}
