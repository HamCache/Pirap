#![expect(clippy::unwrap_used, reason = "a failed step of a test should stop it")]

mod common;

use common::{Host, order, run};

const SCHEMAS: &[&str] = &[
    "{}",
    "{ type: 'object', required: ['a'], properties: { a: { type: 'integer', minimum: 2 } } }",
    "{ $schema: 'http://json-schema.org/draft-07/schema#', type: ['object', 'null'], additionalProperties: false }",
    "{ properties: { list: { type: 'array', items: { $ref: '#/definitions/one' }, uniqueItems: true } }, definitions: { one: { enum: [1, 2] } } }",
    "{ properties: { list: { items: [{ type: 'string' }, true], additionalItems: false, contains: { const: 3 } } } }",
    "{ patternProperties: { '^a': { type: 'string' } }, propertyNames: { maxLength: 2 }, minProperties: 5 }",
    "{ if: { required: ['a'] }, then: { required: ['b'] }, else: false }",
    "{ oneOf: [{ required: ['a'] }, { required: ['list'] }], not: { type: 'object' } }",
    "{ properties: { mail: { format: 'email', pattern: '^x' }, a: { multipleOf: 2 } } }",
    "{ dependencies: { a: ['z'], list: { required: ['y'] } } }",
    "{ $id: 'http://a.test/one', type: 'array' }",
    "{ properties: { a: { enum: [{ b: 1 }, 1] } } }",
    "{ unknown: 5, nullable: true }",
    "{ type: 'objekt' }",
    "{ type: [] }",
    "{ type: ['string', 'string'] }",
    "{ required: 'a' }",
    "{ required: ['a', 'a'] }",
    "{ minProperties: -1 }",
    "{ minProperties: 1.5 }",
    "{ minimum: '5' }",
    "{ minimum: NaN }",
    "{ multipleOf: 0 }",
    "{ enum: [] }",
    "{ enum: [1, 1] }",
    "{ allOf: [] }",
    "{ allOf: {} }",
    "{ items: 5 }",
    "{ items: [] }",
    "{ properties: { a: 5 } }",
    "{ properties: { a: { properties: { b: { type: 'nope' } } } } }",
    "{ properties: [] }",
    "{ pattern: '(' }",
    "{ patternProperties: { '(': {} } }",
    "{ format: 'no-such-format' }",
    "{ format: 5 }",
    "{ title: 5 }",
    "{ uniqueItems: 'yes' }",
    "{ if: 5 }",
    "{ definitions: { a: { type: 'nope' } } }",
    "{ $ref: '#/definitions/missing' }",
    "{ $ref: 'http://a.test/other' }",
    "{ $schema: 'http://json-schema.org/draft-04/schema#' }",
    "{ $schema: 5 }",
    "Object.assign(Object.create({ type: 'nope' }), {})",
];

#[test]
fn a_schema_gets_the_verdict_and_the_words_of_ajv() {
    let host = Host::silent();
    let source = format!(
        "const Ajv = require('ajv');\n\
         const value = {{ a: 1, list: [1, 1, 5], mail: 'nobody' }};\n\
         for (const read of [{}]) {{\n\
           const outcome = (check) => {{ try {{ return check(); }} catch (error) {{ return `${{error.name}}: ${{error.message}}`; }} }};\n\
           const wanted = outcome(() => {{\n\
             const ajv = new Ajv({{ allErrors: true, logger: false }});\n\
             if (ajv.validate(read(), value)) return 'fits';\n\
             return 'AssertionError: expected data to satisfy schema but found following errors: \\n' + ajv.errorsText();\n\
           }});\n\
           const seen = outcome(() => {{ pm.expect(value).to.have.jsonSchema(read()); return 'fits'; }});\n\
           console.log(wanted === seen ? wanted : `DIFFERS ${{read}}: ${{wanted}} | ${{seen}}`);\n\
         }}",
        SCHEMAS
            .iter()
            .map(|schema| format!("() => ({schema})"))
            .collect::<Vec<_>>()
            .join(", ")
    );
    assert_eq!(run(&order(&source), &host).error, None);
    let lines = host.lines();
    assert_eq!(lines.len(), SCHEMAS.len());
    let wrong: Vec<&String> = lines
        .iter()
        .filter(|line| line.starts_with("DIFFERS"))
        .collect();
    assert!(wrong.is_empty(), "{wrong:#?}");
    let count = |start: &str| lines.iter().filter(|line| line.starts_with(start)).count();
    assert!(count("fits") >= 3, "{lines:#?}");
    assert!(count("AssertionError") >= 5, "{lines:#?}");
    assert!(count("Error: schema is invalid") >= 15, "{lines:#?}");
}
