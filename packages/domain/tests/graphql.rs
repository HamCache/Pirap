#![expect(clippy::unwrap_used, reason = "a failed step of a test should stop it")]

use pirap_domain::graphql::{
    MOST_SCHEMA_ENTRIES, Schema, SuggestionKind, TypeKind, TypeRef, UnreadableSchema,
};
use serde_json::{Value, json};

fn answer(types: Value) -> Vec<u8> {
    let schema = json!({ "queryType": { "name": "Query" }, "types": types });
    json!({ "data": { "__schema": schema } })
        .to_string()
        .into_bytes()
}

fn object(name: &str, fields: Value) -> Value {
    json!({ "kind": "OBJECT", "name": name, "fields": fields })
}

fn string() -> Value {
    json!({ "kind": "SCALAR", "name": "String" })
}

fn wrapped(times: usize) -> Value {
    (0..times).fold(
        string(),
        |of, _| json!({ "kind": "LIST", "name": null, "ofType": of }),
    )
}

#[test]
fn a_field_keeps_its_type_arguments_description_and_deprecation() {
    let id = json!({ "kind": "NON_NULL", "ofType": { "kind": "SCALAR", "name": "ID" } });
    let fields = json!([{
        "name": "order",
        "description": "One order",
        "args": [{ "name": "id", "type": id, "defaultValue": "1" }],
        "type": wrapped(1),
        "isDeprecated": true,
        "deprecationReason": "use orders",
    }]);
    let types = json!([object("Query", fields), object("__Type", json!([]))]);

    let schema = Schema::of_the_answer(&answer(types)).unwrap();

    assert_eq!(schema.query.as_deref(), Some("Query"));
    assert_eq!(schema.types.keys().collect::<Vec<_>>(), ["Query"]);
    let query = &schema.types["Query"];
    assert_eq!(query.kind, TypeKind::Object);
    let order = &query.fields[0];
    assert_eq!(order.description, "One order");
    assert_eq!(order.deprecated.as_deref(), Some("use orders"));
    let of_string = Box::new(TypeRef::Named("String".to_owned()));
    assert_eq!(order.type_ref, TypeRef::List(of_string));
    assert_eq!(order.arguments[0].type_ref.named(), "ID");
    assert_eq!(order.arguments[0].default.as_deref(), Some("1"));
}

#[test]
fn a_type_wrapped_too_deeply_is_refused() {
    let fields = json!([{ "name": "deep", "type": wrapped(40) }]);

    let read = Schema::of_the_answer(&answer(json!([object("Query", fields)])));

    assert_eq!(read, Err(UnreadableSchema::NotASchema));
}

#[test]
fn a_schema_with_too_many_entries_is_too_large() {
    let field = json!({ "name": "a", "type": string() });
    let fields = Value::Array(vec![field; MOST_SCHEMA_ENTRIES]);

    let read = Schema::of_the_answer(&answer(json!([object("Query", fields)])));

    assert_eq!(read, Err(UnreadableSchema::TooLarge));
}

fn shop() -> Schema {
    let named = |kind: &str, name: &str| json!({ "kind": kind, "name": name });
    let field =
        |name: &str, args: Value, of: Value| json!({ "name": name, "args": args, "type": of });
    let input = |name: &str, of: Value| json!({ "name": name, "type": of });
    let order = || named("OBJECT", "Order");
    let sort = || named("ENUM", "Sort");
    let filter = || named("INPUT_OBJECT", "Filter");
    let sorts = json!({ "kind": "LIST", "ofType": sort() });
    let query = json!([field(
        "orders",
        json!([
            input("sort", sort()),
            input("filter", filter()),
            input("open", named("SCALAR", "Boolean")),
        ]),
        order(),
    )]);
    let types = json!([
        object("Query", query),
        object("Mutation", json!([field("cancel", json!([]), order())])),
        object("Order", json!([
            field("status", json!([]), string()),
            field("next", json!([]), order()),
        ])),
        { "kind": "INTERFACE", "name": "Node", "fields": [], "possibleTypes": [{ "name": "Order" }] },
        { "kind": "ENUM", "name": "Sort", "enumValues": [{ "name": "NEWEST" }, { "name": "OLDEST" }] },
        { "kind": "INPUT_OBJECT", "name": "Filter", "inputFields": [
            input("sorts", sorts),
            input("text", string()),
        ] },
    ]);
    let schema = json!({
        "queryType": { "name": "Query" },
        "mutationType": { "name": "Mutation" },
        "types": types,
    });
    let answer = json!({ "data": { "__schema": schema } }).to_string();
    Schema::of_the_answer(answer.as_bytes()).unwrap()
}

fn at_the_mark(marked: &str) -> Vec<String> {
    let at = marked.find('|').unwrap();
    let query = marked.replacen('|', "", 1);
    let found = shop().what_can_stand(&query, at);
    found.into_iter().map(|one| one.name).collect()
}

const ORDER: [&str; 2] = ["status", "next"];
const SORT: [&str; 2] = ["NEWEST", "OLDEST"];
const ARGUMENTS: [&str; 3] = ["sort", "filter", "open"];
const NOTHING: [&str; 0] = [];

#[test]
fn the_fields_of_the_type_at_the_cursor_can_stand_in_a_selection() {
    assert_eq!(at_the_mark("{ | }"), ["orders"]);
    assert_eq!(at_the_mark("query Q { ord|"), ["orders"]);
    assert_eq!(at_the_mark("mutation { |"), ["cancel"]);
    assert_eq!(at_the_mark("{ orders { | } }"), ORDER);
    assert_eq!(
        at_the_mark("{ mine: orders(sort: NEWEST) { next { st| } } }"),
        ORDER
    );
    assert_eq!(at_the_mark("{ orders { next { status } } | }"), ["orders"]);
    assert_eq!(
        at_the_mark("query($a: Int = 1) @live(if: true) { orders { ...Parts | } }"),
        ORDER
    );
    assert_eq!(at_the_mark("fragment Parts on Order { |"), ORDER);
    assert_eq!(at_the_mark("{ orders { ... on Order { | } } }"), ORDER);
    assert_eq!(at_the_mark("{ orders { missing { | } } }"), NOTHING);
    assert_eq!(at_the_mark("| { orders }"), NOTHING);
}

#[test]
fn the_arguments_not_yet_written_can_stand_in_parentheses() {
    assert_eq!(at_the_mark("{ orders(|"), ARGUMENTS);
    assert_eq!(
        at_the_mark("{ orders(sort: NEWEST, |) }"),
        ["filter", "open"]
    );
    assert_eq!(
        at_the_mark("{ orders(filter: { text: \"a\" }, so|"),
        ["sort", "open"]
    );
    assert_eq!(at_the_mark("{ orders(filter: { | }) }"), ["sorts", "text"]);
    assert_eq!(at_the_mark("{ orders(filter: { text: $t, |"), ["sorts"]);
}

#[test]
fn the_values_of_an_enum_and_a_boolean_can_stand_after_a_colon() {
    assert_eq!(at_the_mark("{ orders(sort: |"), SORT);
    assert_eq!(at_the_mark("{ orders(sort: NE|"), SORT);
    assert_eq!(at_the_mark("{ orders(open: |"), ["true", "false"]);
    assert_eq!(at_the_mark("{ orders(filter: { sorts: [NEWEST, |"), SORT);
    assert_eq!(at_the_mark("{ orders(sort: $s|"), NOTHING);
    assert_eq!(at_the_mark("{ orders(filter: |"), NOTHING);
}

#[test]
fn the_types_a_fragment_can_be_on_stand_after_on() {
    assert_eq!(
        at_the_mark("fragment Parts on |"),
        ["Mutation", "Node", "Order", "Query"]
    );
    assert_eq!(at_the_mark("{ orders { ... on |"), ["Order"]);
}

#[test]
fn a_suggestion_says_what_it_is_and_what_type_it_has() {
    let schema = shop();
    let kind = |query: &str| schema.what_can_stand(query, query.len())[0].kind;
    assert_eq!(kind("{ "), SuggestionKind::Field);
    assert_eq!(kind("{ orders("), SuggestionKind::Argument);
    assert_eq!(kind("{ orders(filter: { "), SuggestionKind::InputField);
    assert_eq!(kind("{ orders(sort: "), SuggestionKind::EnumValue);
    assert_eq!(kind("{ orders(open: "), SuggestionKind::Boolean);
    assert_eq!(kind("{ orders { ... on "), SuggestionKind::Type);
    let status = schema.what_can_stand("{ orders { ", 11).remove(0);
    assert_eq!(status.type_ref, Some(TypeRef::Named("String".to_owned())));
}

#[test]
fn nothing_can_stand_inside_a_string_or_a_comment() {
    assert_eq!(at_the_mark("{ orders(filter: { text: \"{ |"), NOTHING);
    assert_eq!(
        at_the_mark("{ orders(filter: { text: \"\"\"a \" |"),
        NOTHING
    );
    assert_eq!(at_the_mark("{ # |"), NOTHING);
    assert_eq!(at_the_mark("{ # ) }\n |"), ["orders"]);
    assert_eq!(
        at_the_mark("{ orders(filter: { text: \"\\\"{\" }) { | } }"),
        ORDER
    );
}

#[test]
fn a_place_past_the_end_or_inside_a_letter_is_still_answered() {
    let schema = shop();
    assert_eq!(schema.what_can_stand("{ ", 99).len(), 1);
    assert_eq!(schema.what_can_stand("{ ก", 3).len(), 1);
}

#[test]
fn a_variable_of_the_app_without_quotes_is_a_value() {
    for (marked, expected) in [
        ("{ orders(sort: {{s}}, |) }", &["filter", "open"][..]),
        ("{ orders(filter: {{f}}) { | } }", &ORDER),
        ("{ orders(filter: { text: {{t}}, |", &["sorts"]),
        ("{ orders(filter: { sorts: [{{a}}, |", &SORT),
        ("{ orders(filter: {text: {{t}}}) { | } }", &ORDER),
        ("{ orders({{n}}: |", &NOTHING),
        ("{ orders(sort: NEWEST, {{n}}: |", &NOTHING),
        ("{ orders { next {{more}} { | } } }", &NOTHING),
        ("{ orders(sort: {{s|", &NOTHING),
    ] {
        assert_eq!(at_the_mark(marked), expected, "{marked}");
    }
}
