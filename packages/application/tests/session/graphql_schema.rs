use std::sync::Arc;

use pirap_application::SendProblem;
use pirap_application::ports::{DocumentStore, SendError, StopSwitch};
use pirap_application::session::{LoadedSchema, SchemaProblem, WorkspaceSession};
use pirap_application::testing::{FakeConsent, FakeSender, answer_to};
use pirap_domain::graphql::{INTROSPECTION_QUERY, UnreadableSchema};
use pirap_domain::{Actor, DocPath, Document, Environment, Timestamp, Variable};
use serde_json::{Value, json};

use crate::lab::{DAY, Lab, dev, environment, name, staging};
use crate::sending::{create, ports, request, use_dev};

const API: &str = "http://api.test/graphql";

fn graphql_request(url: &str, more: Value) -> String {
    let mut request = json!({
        "method": "GET",
        "url": url,
        "headers": [{ "name": "X-Team", "value": "shop" }],
        "auth": { "type": "bearer", "token": "{{token}}" },
        "body": { "kind": "graphql", "query": "{ order { id } }", "variables": "{{nothing}}" },
        "scripts": { "before_request": "throw new Error('no')" },
    });
    let more = more.as_object().unwrap().clone();
    request.as_object_mut().unwrap().extend(more);
    request.to_string()
}

fn lab_with(url: &str, more: Value) -> Lab {
    Lab::new([
        (create(), request(&graphql_request(url, more))),
        (
            dev(),
            environment(&[("host", "dev.test"), ("token", "made-up-token-1")]),
        ),
        (
            staging(),
            environment(&[("host", "staging.test"), ("token", "made-up-token-2")]),
        ),
    ])
}

fn lab_with_a_secret_token() -> Lab {
    let secret = Environment {
        variables: vec![Variable::secret(name("token"))],
        ..Environment::default()
    };
    let lab = Lab::new([
        (create(), request(&graphql_request(API, json!({})))),
        (dev(), Document::Environment(secret)),
    ]);
    lab.put_secret(&dev(), "token", "made-up-secret-token");
    lab
}

fn lab() -> Lab {
    lab_with(API, json!({ "auth": null }))
}

fn a_schema() -> String {
    json!({ "data": { "__schema": {
        "queryType": { "name": "Query" },
        "types": [{ "kind": "OBJECT", "name": "Query", "fields": [
            { "name": "order", "args": [], "type": { "kind": "SCALAR", "name": "String" } },
        ] }],
    } } })
    .to_string()
}

fn answering(status: u16, body: impl Into<String>) -> Arc<FakeSender> {
    let body = body.into();
    Arc::new(FakeSender::new(move |order, _| {
        Ok(answer_to(order, status, &[], body.clone()))
    }))
}

fn load_as(
    session: &WorkspaceSession,
    sender: &Arc<FakeSender>,
    consent: &FakeConsent,
    stop: &StopSwitch,
) -> Result<LoadedSchema, SchemaProblem> {
    session.load_schema(&ports(sender), &create(), &Actor::User, consent, stop)
}

fn load(
    session: &WorkspaceSession,
    sender: &Arc<FakeSender>,
) -> Result<LoadedSchema, SchemaProblem> {
    load_as(session, sender, &FakeConsent::yes(), &StopSwitch::default())
}

fn kept(session: &WorkspaceSession, path: &DocPath) -> Option<LoadedSchema> {
    let sender = FakeSender::default();
    session.around_request(&sender, path).unwrap().schema
}

fn why(problem: SchemaProblem) -> (u16, UnreadableSchema) {
    match problem {
        SchemaProblem::Unreadable { status, why } => (status, why),
        problem => panic!("{problem:?}"),
    }
}

#[test]
fn the_introspection_query_is_posted_with_the_auth_and_headers_and_kept_with_its_time() {
    let lab = lab_with(API, json!({}));
    let session = lab.open();
    use_dev(&session);
    let sender = answering(200, a_schema());

    assert_eq!(kept(&session, &create()), None);
    assert!(sender.orders().is_empty(), "nothing is loaded by itself");
    let loaded = load(&session, &sender).unwrap();

    let orders = sender.orders();
    let order = &orders[0];
    assert_eq!(
        (orders.len(), order.method.as_str(), order.url.as_str()),
        (1, "POST", API)
    );
    assert!(
        order
            .headers
            .contains(&("X-Team".to_owned(), "shop".to_owned()))
    );
    assert!(format!("{:?}", order.credentials).contains("Text"));
    let pirap_application::ports::Payload::Bytes { bytes, .. } = &order.payload else {
        panic!("{:?}", order.payload);
    };
    let sent: Value = serde_json::from_slice(bytes).unwrap();
    assert_eq!(
        sent,
        json!({
            "query": INTROSPECTION_QUERY,
            "variables": {},
            "operationName": "IntrospectionQuery",
        })
    );
    assert_eq!(loaded.at, Timestamp::from_millis(100 * DAY));
    assert!(loaded.schema.types.contains_key("Query"));
    assert_eq!(kept(&session, &create()), Some(loaded));
}

#[test]
fn loading_a_schema_runs_no_script_and_writes_no_history() {
    let body = json!({ "kind": "graphql", "query": "{ order { id } }" });
    let lab = lab_with(API, json!({ "auth": null, "body": body }));
    let session = lab.open();

    load(&session, &answering(200, a_schema())).unwrap();

    session.flush().unwrap();
    assert!(lab.events().is_empty(), "{:?}", lab.events());
}

#[test]
fn a_schema_is_asked_for_only_with_a_graphql_body() {
    let lab = lab_with(API, json!({ "body": { "kind": "none" } }));
    let sender = Arc::new(FakeSender::default());

    let problem = load(&lab.open(), &sender).unwrap_err();

    assert_eq!(problem, SchemaProblem::NotGraphQl(create()));
    assert!(sender.orders().is_empty());
}

#[test]
fn a_secret_is_not_carried_to_a_new_host_without_consent() {
    let session = lab_with_a_secret_token().open();
    use_dev(&session);
    let sender = answering(200, a_schema());

    let problem = load_as(
        &session,
        &sender,
        &FakeConsent::no(),
        &StopSwitch::default(),
    );

    assert!(
        matches!(
            problem,
            Err(SchemaProblem::NotSent(SendProblem::NotAgreed(_)))
        ),
        "{problem:?}"
    );
    assert!(sender.orders().is_empty());
}

#[test]
fn a_stopped_load_sends_nothing() {
    let sender = answering(200, a_schema());
    let stop = StopSwitch::default();
    stop.stop();

    let problem = load_as(&lab().open(), &sender, &FakeConsent::yes(), &stop);

    assert!(
        matches!(
            problem,
            Err(SchemaProblem::NotSent(SendProblem::NotAnswered {
                error: SendError::Stopped,
                ..
            }))
        ),
        "{problem:?}"
    );
    assert!(sender.orders().is_empty());
}

#[test]
fn each_answer_without_a_schema_is_its_own_problem_and_the_older_schema_stays() {
    let lab = lab();
    let session = lab.open();
    let loaded = load(&session, &answering(200, a_schema())).unwrap();
    let refused = json!({ "errors": [{ "message": "introspection is off" }] }).to_string();
    let said = UnreadableSchema::Refused("introspection is off".to_owned());
    let huge = " ".repeat(pirap_domain::graphql::MOST_SCHEMA_BYTES + 1);

    for (status, body, expected) in [
        (400, refused, said),
        (502, "<html>".to_owned(), UnreadableSchema::NotJson),
        (200, huge, UnreadableSchema::TooLarge),
        (
            200,
            "{\"data\":{}}".to_owned(),
            UnreadableSchema::NotASchema,
        ),
    ] {
        let problem = load(&session, &answering(status, body)).unwrap_err();

        assert_eq!(why(problem), (status, expected));
    }
    assert_eq!(kept(&session, &create()), Some(loaded));
}

#[test]
fn an_answer_that_the_sender_cut_is_too_large() {
    let sender = Arc::new(FakeSender::new(|order, _| {
        let mut answer = answer_to(order, 200, &[], a_schema());
        answer.is_body_cut = true;
        Ok(answer)
    }));

    let problem = load(&lab().open(), &sender).unwrap_err();

    assert_eq!(why(problem), (200, UnreadableSchema::TooLarge));
}

#[test]
fn a_secret_that_the_server_repeats_is_not_in_the_reason() {
    let session = lab_with_a_secret_token().open();
    use_dev(&session);
    let echo = json!({ "errors": [{ "message": "bad token made-up-secret-token" }] });

    let problem = load(&session, &answering(401, echo.to_string())).unwrap_err();

    let said = format!("{problem} {problem:?}");
    assert!(!said.contains("made-up-secret-token"), "{said}");
    assert!(said.contains("bad token"), "{said}");
}

#[test]
fn a_schema_belongs_to_the_url_after_variables_and_to_the_branch() {
    let lab = lab_with("http://{{host}}/graphql", json!({ "auth": null }));
    let session = lab.open();
    use_dev(&session);
    let loaded = load(&session, &answering(200, a_schema())).unwrap();

    session
        .switch_environment(Some(&staging()), &Actor::User)
        .unwrap();
    assert_eq!(kept(&session, &create()), None);
    use_dev(&session);
    assert_eq!(kept(&session, &create()), Some(loaded));
    lab.switch_git_to("feature");
    assert_eq!(kept(&session, &create()), None);
}

#[test]
fn the_saved_cookies_go_with_the_request_as_its_settings_say() {
    let lab = lab();
    let session = lab.open();
    lab.workspace
        .documents
        .change_cookies(&|cookies| {
            let from = pirap_domain::Address::of(API).unwrap();
            let now = Timestamp::from_millis(100 * DAY);
            cookies.take("session=1", &from, now).unwrap();
        })
        .unwrap();
    let sender = answering(200, a_schema());

    load(&session, &sender).unwrap();

    let order = &sender.orders()[0];
    let jar = order.cookies.as_ref().expect("the jar is given");
    assert!(jar.header_for(API).is_some());
}

#[test]
fn a_url_with_a_dynamic_variable_finds_its_schema_again() {
    for variable in ["$timestamp", "$isoTimestamp", "$guid", "$randomInt"] {
        let url = format!("{API}?at={{{{{variable}}}}}");
        let lab = lab_with(&url, json!({ "auth": null }));
        let session = lab.open();
        let sender = answering(200, a_schema());
        let loaded = load(&session, &sender).unwrap();
        assert!(!sender.orders()[0].url.contains("{{"), "{variable}");

        lab.clock.advance_millis(61_000);

        assert_eq!(kept(&session, &create()), Some(loaded), "{variable}");
    }
}

#[test]
fn a_url_with_a_dynamic_variable_is_not_the_url_with_a_value_it_could_have() {
    let lab = lab_with(
        &format!("{API}?at={{{{$timestamp}}}}"),
        json!({ "auth": null }),
    );
    let session = lab.open();
    load(&session, &answering(200, a_schema())).unwrap();
    for at in ["0", "1", "8640000"] {
        let url = format!("{API}?at={at}");
        let fixed = request(&graphql_request(&url, json!({ "auth": null })));
        session
            .edit_document(&create(), |document| *document = fixed)
            .unwrap();
        assert_eq!(kept(&session, &create()), None, "{at}");
    }
}

#[test]
fn a_secret_is_hidden_before_the_reason_is_cut() {
    let session = lab_with_a_secret_token().open();
    use_dev(&session);
    for before in 281..=300 {
        let said = format!("{}made-up-secret-token and more", "-".repeat(before));
        let echo = json!({ "errors": [{ "message": said }] });

        let problem = load(&session, &answering(401, echo.to_string())).unwrap_err();

        let (_, UnreadableSchema::Refused(said)) = why(problem) else {
            panic!("the server said why");
        };
        assert!(!said.contains("made"), "{said}");
        assert!(said.chars().count() <= 300, "{said}");
    }
}

#[test]
fn a_secret_of_another_environment_is_not_in_the_reason() {
    let lab = lab_with_a_secret_token();
    let secret = Environment {
        variables: vec![Variable::secret(name("other"))],
        ..Environment::default()
    };
    lab.put_secret(&staging(), "other", "made-up-of-staging");
    lab.edit_outside(&staging(), Document::Environment(secret));
    let session = lab.open();
    use_dev(&session);
    let echo = json!({ "errors": [{ "message": "not made-up-of-staging" }] });

    let problem = load(&session, &answering(401, echo.to_string())).unwrap_err();

    assert_eq!(
        why(problem).1,
        UnreadableSchema::Refused("not ***".to_owned())
    );
}
