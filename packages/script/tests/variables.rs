#![expect(clippy::unwrap_used, reason = "a failed step of a test should stop it")]

mod common;

use std::collections::BTreeMap;

use common::{Host, order, run};
use pirap_application::ports::{ScriptLevel, ScriptValue, ValueChange};
use pirap_domain::Level;

const LEVELS: [(Level, &str); 4] = [
    (Level::Run, "variables"),
    (Level::Environment, "environment"),
    (Level::Collection, "collectionVariables"),
    (Level::Global, "globals"),
];

fn after_two_scripts(level: Level, set: &str, read: &str) -> Vec<String> {
    let host = Host::silent();
    let first = run(&order(set), &host);
    assert_eq!(first.error, None);
    let values: BTreeMap<String, ScriptValue> = first
        .changes
        .into_iter()
        .filter(|change| change.level == level)
        .filter_map(|change| Some((change.name, change.value?)))
        .collect();
    let mut second = order(read);
    second.levels_nearest_first = vec![ScriptLevel { level, values }];
    assert_eq!(run(&second, &host).error, None);
    host.lines()
}

#[test]
fn a_value_keeps_its_type_in_the_next_script_at_every_level() {
    for (level, name) in LEVELS {
        let set = format!(
            "for (const [key, value] of Object.entries({{ number: 5, no: false, nothing: null, list: [1, {{ a: 2 }}],\n\
             object: {{ a: null }}, big: 1e21, exact: 0.1 + 0.2, date: new Date(0), text: '5', empty: '' }})) pm.{name}.set(key, value);"
        );
        let read = format!(
            "for (const key of ['number', 'no', 'nothing', 'list', 'object', 'big', 'exact', 'date', 'text', 'empty'])\n\
             console.log(key, pm.{name}.get(key), typeof pm.{name}.get(key));"
        );
        assert_eq!(
            after_two_scripts(level, &set, &read),
            [
                "number 5 number",
                "no false boolean",
                "nothing null object",
                "list [1,{\"a\":2}] object",
                "object {\"a\":null} object",
                "big 1e+21 number",
                "exact 0.30000000000000004 number",
                "date 1970-01-01T00:00:00.000Z string",
                "text 5 string",
                "empty  string",
            ],
            "{name}"
        );
    }
}

#[test]
fn a_value_that_is_not_json_after_all_is_read_as_its_text() {
    let mut made =
        order("console.log(typeof pm.environment.get('odd'), pm.environment.get('odd'));");
    made.levels_nearest_first = vec![ScriptLevel {
        level: Level::Environment,
        values: BTreeMap::from([("odd".to_owned(), ScriptValue::Json("{ not json".to_owned()))]),
    }];
    let host = Host::silent();
    assert_eq!(run(&made, &host).error, None);
    assert_eq!(host.lines(), ["string { not json"]);
}

#[test]
fn a_changed_value_says_its_type_and_has_the_text_for_a_reference() {
    let source = "pm.environment.set('a', 5); pm.environment.set('b', '5'); pm.environment.set('c', { d: [1] });\n\
                  pm.environment.set('e', 5n); pm.environment.unset('f');";
    let outcome = run(&order(source), &Host::silent());
    assert_eq!(outcome.error, None);
    let values: Vec<Option<ScriptValue>> = outcome
        .changes
        .into_iter()
        .map(|change| change.value)
        .collect();
    assert_eq!(
        values,
        [
            Some(ScriptValue::Json("5".to_owned())),
            Some(ScriptValue::Text("5".to_owned())),
            Some(ScriptValue::Json("{\"d\":[1]}".to_owned())),
            Some(ScriptValue::Text("5".to_owned())),
            None,
        ]
    );
    assert_eq!(values[2].as_ref().unwrap().text(), "{\"d\":[1]}");
}

#[test]
fn a_request_knows_what_the_script_set_before_it_and_nothing_it_set_later() {
    let host = Host::silent();
    let outcome = run(
        &order(
            "pm.variables.set('user', 'ann'); pm.environment.set('token', 'one');\n\
             pm.sendRequest('http://api.test/a', () => {});\n\
             pm.environment.set('token', 2); pm.globals.set('team', 'red'); pm.variables.unset('user');\n\
             pm.sendRequest('http://api.test/b', () => {});\n\
             pm.environment.set('token', 'three');",
        ),
        &host,
    );
    assert_eq!(outcome.error, None);
    let change = |level, name: &str, value| ValueChange {
        level,
        name: name.to_owned(),
        value,
    };
    let text = |text: &str| Some(ScriptValue::from(text));
    let first = vec![
        change(Level::Run, "user", text("ann")),
        change(Level::Environment, "token", text("one")),
    ];
    let second = vec![
        change(Level::Run, "user", None),
        change(
            Level::Environment,
            "token",
            Some(ScriptValue::Json("2".to_owned())),
        ),
        change(Level::Global, "team", text("red")),
    ];
    let told = host.set_before_each_send.lock().unwrap();
    assert_eq!(told.len(), 2);
    assert!(told.contains(&first) && told.contains(&second), "{told:?}");
}
