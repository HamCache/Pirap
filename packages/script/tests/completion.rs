#![expect(clippy::unwrap_used, reason = "a failed step of a test should stop it")]

use std::collections::BTreeSet;

use pirap_application::completion::{About, Choices, graphql_choices, name_choices, pm_choices};
use pirap_application::ports::ScriptMoment;
use pirap_domain::VarName;
use pirap_domain::graphql::Schema;
use pirap_script::supported;

const LANGUAGES: [&str; 2] = [
    include_str!("../../text/languages/en.json"),
    include_str!("../../text/languages/th.json"),
];

fn keys_of_the_commands() -> BTreeSet<String> {
    supported()
        .iter()
        .map(|entry| entry.words.to_owned())
        .collect()
}

fn keys_of_the_words(language: &str) -> BTreeSet<String> {
    let file: serde_json::Value = serde_json::from_str(language).unwrap();
    let words = file["messages"]["pm"].as_object();
    words.map_or_else(BTreeSet::new, |words| words.keys().cloned().collect())
}

#[test]
fn every_command_of_pm_has_words_in_both_languages() {
    for language in LANGUAGES {
        let missing: Vec<String> = keys_of_the_commands()
            .difference(&keys_of_the_words(language))
            .cloned()
            .collect();
        assert!(missing.is_empty(), "no words for {missing:?}");
    }
}

#[test]
fn every_words_of_a_command_belong_to_a_command() {
    for language in LANGUAGES {
        let words = keys_of_the_words(language);
        assert!(!words.is_empty(), "the section pm is not there");
        let unused: Vec<String> = words.difference(&keys_of_the_commands()).cloned().collect();
        assert!(unused.is_empty(), "no command for {unused:?}");
    }
}

fn marked(text: &str) -> (String, usize) {
    let at = text.find('|').unwrap();
    (text.replacen('|', "", 1), at)
}

fn labels(choices: &Choices) -> Vec<&str> {
    choices.items.iter().map(|one| one.label.as_str()).collect()
}

fn in_a_script(text: &str, moment: ScriptMoment) -> Choices {
    let (source, at) = marked(text);
    pm_choices(&source, at, moment)
}

fn after(text: &str) -> Choices {
    in_a_script(text, ScriptMoment::AfterAnswer)
}

#[test]
fn a_member_of_pm_is_offered_under_its_full_name() {
    let found = after("const a = pm.res|");
    assert_eq!(
        labels(&found)[..4],
        [
            "pm.response",
            "pm.response.code",
            "pm.response.status",
            "pm.response.headers"
        ]
    );
    assert!(labels(&found).contains(&"pm.response.json()"));
    assert_eq!(found.replaces, 13..16);
    assert_eq!(found.items[0].insert, "response");
    assert_eq!(found.items[0].kind, "Response");
}

#[test]
fn a_function_is_written_with_its_brackets() {
    let found = after("pm.environment.|");
    let inserted = |label: &str| {
        let one = found.items.iter().find(|one| one.label == label).unwrap();
        (one.insert.clone(), one.kind.clone())
    };
    assert_eq!(
        inserted("pm.environment.get()"),
        ("get(".to_owned(), "any".to_owned())
    );
    assert_eq!(
        inserted("pm.environment.clear()"),
        ("clear()".to_owned(), "void".to_owned())
    );
}

#[test]
fn the_chain_goes_on_after_a_call() {
    let found = after("pm.expect(pm.response.code).to.be.ab|");
    assert_eq!(labels(&found), ["pm.expect().to.be.above()"]);
    let found = after("pm.expect(list)\n  .to.not.be.emp|");
    assert_eq!(labels(&found), ["pm.expect().to.be.empty"]);
    let found = after("pm.response.to.not.have.stat|");
    assert_eq!(labels(&found)[0], "pm.response.to.have.status()");
}

#[test]
fn the_response_is_not_offered_before_the_request_is_sent() {
    let found = in_a_script("pm.re|", ScriptMoment::BeforeRequest);
    assert!(labels(&found).contains(&"pm.request"));
    assert!(
        !labels(&found)
            .iter()
            .any(|label| label.starts_with("pm.response"))
    );
}

#[test]
fn nothing_is_offered_inside_a_text_or_a_comment() {
    for text in [
        "const a = 'pm.res|",
        "// pm.res|",
        "/* pm.res| */",
        "const a = `pm.res|",
        "pm|",
        "other.res|",
        "pm.res|ponse",
        "pm.response.code|",
        "1.|",
    ] {
        assert_eq!(labels(&after(text)), Vec::<&str>::new(), "{text}");
    }
    assert!(!after("const a = `${pm.res|").items.is_empty());
    assert!(!after("const a = 'it'; pm.res|").items.is_empty());
}

fn names(text: &str) -> Option<(Vec<String>, Vec<String>)> {
    let (source, at) = marked(text);
    let known: BTreeSet<VarName> = ["baseUrl", "base_path", "token"]
        .into_iter()
        .map(|name| VarName::parse(name).unwrap())
        .collect();
    let found = name_choices(&source, at, &known)?;
    let inserts = found.items.iter().map(|one| one.insert.clone()).collect();
    let labels = found.items.into_iter().map(|one| one.label).collect();
    Some((labels, inserts))
}

#[test]
fn the_names_of_variables_are_offered_after_two_braces() {
    let (labels, inserts) = names("{ \"url\": \"{{base|").unwrap();
    assert_eq!(labels, ["baseUrl", "base_path"]);
    assert_eq!(inserts, ["baseUrl}}", "base_path}}"]);
    assert_eq!(names("pm.sendRequest('{{TO|')").unwrap().1, ["token}}"]);
    assert_eq!(names("{{to|}}").unwrap().1, ["token"]);
    assert_eq!(names("{{to|}").unwrap().1, ["token}"]);
    assert_eq!(names("{{|").unwrap().0.len(), 3);
    assert_eq!(names("{{to|ken}}").unwrap().0.len(), 0);
    assert_eq!(names("{{token}} a|"), None);
    assert_eq!(names("{ a|"), None);
    assert_eq!(names("{{\nto|"), None);
}

fn shop() -> Schema {
    let text = serde_json::json!({ "kind": "SCALAR", "name": "String" });
    let order = serde_json::json!({ "kind": "OBJECT", "name": "Order" });
    let sort = serde_json::json!({ "kind": "ENUM", "name": "Sort" });
    let answer = serde_json::json!({ "data": { "__schema": {
        "queryType": { "name": "Query" },
        "types": [
            { "kind": "OBJECT", "name": "Query", "fields": [{
                "name": "orders",
                "args": [{ "name": "sort", "type": sort }],
                "type": { "kind": "LIST", "ofType": order },
            }] },
            { "kind": "OBJECT", "name": "Order", "fields": [
                { "name": "status", "args": [], "type": text, "description": "Where it is." },
                { "name": "state", "args": [], "type": { "kind": "NON_NULL", "ofType": text } },
            ] },
            { "kind": "ENUM", "name": "Sort", "enumValues": [{ "name": "NEWEST" }] },
            { "kind": "SCALAR", "name": "String" },
        ],
    } } });
    Schema::of_the_answer(answer.to_string().as_bytes()).unwrap()
}

fn in_a_query(text: &str) -> Choices {
    let (query, at) = marked(text);
    graphql_choices(&query, at, &shop())
}

#[test]
fn fields_arguments_and_values_come_from_the_schema() {
    let found = in_a_query("{ orders { sta|");
    assert_eq!(labels(&found), ["status", "state"]);
    assert_eq!(found.replaces, 11..14);
    assert_eq!(found.items[0].kind, "String");
    assert_eq!(found.items[1].kind, "String!");
    assert_eq!(
        found.items[0].about,
        About::Written("Where it is.".to_owned())
    );
    assert_eq!(in_a_query("{ ord|").items[0].kind, "[Order]");
    assert_eq!(in_a_query("{ orders(so|").items[0].insert, "sort: ");
    assert_eq!(in_a_query("{ orders(so|: NEWEST)").items[0].insert, "sort");
    assert_eq!(labels(&in_a_query("{ orders(sort: NE|")), ["NEWEST"]);
    assert_eq!(labels(&in_a_query("{ orders {|")), Vec::<&str>::new());
    assert_eq!(labels(&in_a_query("{ orders { # sta|")), Vec::<&str>::new());
    assert_eq!(labels(&in_a_query("{ orders { state|")), Vec::<&str>::new());
}
