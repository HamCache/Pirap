use pirap_domain::graphql::{MOST_SCHEMA_ENTRIES, Schema, TypeKind, TypeRef, UnreadableSchema};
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
