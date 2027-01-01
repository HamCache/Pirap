#![cfg(feature = "testing")]

use std::collections::BTreeSet;

use pirap_application::save_guard::{
    Answer, Answers, Finding, Passed, Refusal, Remedy, SaveGuard, VariableHome, variable_home,
};
use pirap_application::{FieldPlace, SecretFinder};
use pirap_domain::{
    ContentHash, DocKind, DocPath, Document, SecretMap, SecretSlot, SecretValue, VarName,
    VariableValue,
};

fn read(kind: DocKind, text: &str) -> Document {
    Document::read_file(kind, &mut serde_json::Deserializer::from_str(text))
        .expect("the text is a document")
}

fn written(document: &Document) -> String {
    let mut bytes = Vec::new();
    document
        .write_file(&mut serde_json::Serializer::new(&mut bytes))
        .expect("a document is written");
    String::from_utf8(bytes).expect("JSON is text")
}

const TOKEN: &str = "sk_live_demo00000";

fn finder() -> SecretFinder {
    SecretFinder::default()
}

fn name(text: &str) -> VarName {
    VarName::parse(text).expect("a valid name")
}

fn slot(text: &str) -> SecretSlot {
    SecretSlot::variable(&name(text))
}

struct Home {
    is_this_document: bool,
    names: Vec<&'static str>,
    secrets: SecretMap,
}

impl Home {
    fn here() -> Self {
        Self {
            is_this_document: true,
            names: Vec::new(),
            secrets: SecretMap::new(),
        }
    }

    fn pass(&self, document: &Document, answer: Answer) -> Result<Passed, Refusal> {
        let finder = finder();
        let guard = SaveGuard::new(&finder);
        let answers = Answers::the_same_for(&guard.inspect(document), answer);
        self.pass_with(document, &answers)
    }

    fn pass_with(&self, document: &Document, answers: &Answers) -> Result<Passed, Refusal> {
        SaveGuard::new(&finder()).pass(
            document.clone(),
            answers,
            &VariableHome {
                is_this_document: self.is_this_document,
                names_in_use: self.names.iter().map(|text| name(text)).collect(),
                secrets: &self.secrets,
            },
        )
    }
}

fn environment() -> Document {
    read(
        DocKind::Environment,
        r#"{"variables":[
            {"name":"base_url","value":"localhost:3000"},
            {"name":"stripe_key","value":"abc"},
            {"name":"plain","value":"Bearer demo-123"},
            {"name":"api_token","value":"{{other}}"},
            {"name":"old_token","secret":true}
        ]}"#,
    )
}

#[test]
fn only_values_that_look_secret_are_found() {
    let finder = finder();
    let found = SaveGuard::new(&finder).inspect(&environment());
    let places: Vec<_> = found.iter().map(|finding| &finding.place).collect();
    let expected = ["stripe_key", "plain"].map(|text| FieldPlace::Variable(text.to_owned()));
    assert_eq!(places, expected.iter().collect::<Vec<_>>());
    assert!(found.iter().all(|f| f.remedy == Remedy::LabelAsSecret));
    assert!(!format!("{found:?}").contains("demo-123"));
}

#[test]
fn every_text_of_every_kind_is_read() {
    let finder = finder();
    for (kind, text) in [
        (
            DocKind::Workspace,
            r#"{"name":"demo-1","header_sets":[{"name":"demo-2","headers":[{"name":"demo-3","value":"demo-4","description":"demo-5","new":"demo-6"}],"new":["demo-7"]}],"order":["demo-8"],"new":{"deep":[{"er":"demo-9"}]}}"#,
        ),
        (
            DocKind::Globals,
            r#"{"variables":[{"name":"demo-1","value":"demo-2","description":"demo-3","origin":"demo-4","new":"demo-5"}],"new":"demo-6"}"#,
        ),
        (
            DocKind::Collection,
            r#"{"name":"demo-1","auth":{"type":"demo-2","more":[{"key":"a","value":"demo-3"}]},"scripts":{"before_request":"demo-4","after_response":"demo-5","new":"demo-6"},"variables":[{"name":"a","value":"demo-7"}],"order":["demo-8"],"new":"demo-9"}"#,
        ),
        (
            DocKind::Folder,
            r#"{"scripts":{"after_response":"demo-1"}}"#,
        ),
        (
            DocKind::Environment,
            r#"{"name":"demo-1","variables":[],"sources":[{"kind":"demo-2","path":"demo-3","new":"demo-4"}],"new":"demo-5"}"#,
        ),
    ] {
        let text = text.replace("demo-", TOKEN);
        let found = SaveGuard::new(&finder).inspect(&read(kind, &text));
        assert_eq!(found.len(), text.matches(TOKEN).count(), "{kind:?}");
    }
}

#[test]
fn nothing_passes_before_each_finding_has_an_answer() {
    let document = environment();
    let refused = Home::here().pass_with(&document, &Answers::default());
    let Err(Refusal::Unanswered(findings)) = refused else {
        panic!("the guard asks first");
    };
    assert_eq!(findings.len(), 2);
    let one = Answers::default().with(&findings[0], Answer::SaveAsItIs);
    let Err(Refusal::Unanswered(left)) = Home::here().pass_with(&document, &one) else {
        panic!("the second finding has no answer");
    };
    assert_eq!(left, findings[1..]);
}

#[test]
fn an_answer_is_for_the_text_that_was_asked_about() {
    let before = environment();
    let finder = finder();
    let findings = SaveGuard::new(&finder).inspect(&before);
    let answers = Answers::the_same_for(&findings, Answer::SaveAsItIs);
    let mut after = before;
    after.variables_mut().unwrap()[1].value = VariableValue::Plain("changed".to_owned());
    let Err(Refusal::Unanswered(asked)) = Home::here().pass_with(&after, &answers) else {
        panic!("a changed value is asked about again");
    };
    assert_eq!(asked.len(), 1);
}

#[test]
fn a_labelled_variable_leaves_its_value_out_of_the_document() {
    let passed = Home::here()
        .pass(&environment(), Answer::KeepSecret)
        .unwrap();
    let text = written(passed.document.get());
    assert!(
        !text.contains("abc") && !text.contains("demo-123"),
        "{text}"
    );
    assert!(text.contains(r#"{"name":"stripe_key","secret":true}"#));
    assert_eq!(passed.secrets[&slot("stripe_key")].expose(), "abc");
    assert_eq!(passed.secrets[&slot("plain")].expose(), "Bearer demo-123");
    assert_eq!(passed.labelled, [name("stripe_key"), name("plain")]);
}

#[test]
fn saving_as_it_is_and_not_a_secret_leave_the_document_alone() {
    let document = environment();
    for answer in [Answer::SaveAsItIs, Answer::NotASecret] {
        let passed = Home::here().pass(&document, answer).unwrap();
        assert_eq!(*passed.document.get(), document);
        assert!(passed.secrets.is_empty());
        let expected = match answer {
            Answer::NotASecret => {
                BTreeSet::from([ContentHash::of(b"abc"), ContentHash::of(b"demo-123")])
            }
            Answer::SaveAsItIs | Answer::KeepSecret => BTreeSet::new(),
        };
        assert_eq!(passed.not_secret, expected);
    }
}

fn collection(authorization: &str) -> Document {
    read(
        DocKind::Collection,
        &format!(
            r#"{{"auth":{{"more":[{{"key":"Authorization","value":"{authorization}"}}]}},"variables":[]}}"#
        ),
    )
}

#[test]
fn only_the_secret_part_moves_and_the_text_sends_the_same() {
    let passed = Home::here()
        .pass(&collection("Bearer demo-1"), Answer::KeepSecret)
        .unwrap();
    let text = written(passed.document.get());
    assert!(
        text.contains(r#""value":"Bearer {{authorization}}""#),
        "{text}"
    );
    assert!(text.contains(r#""variables":[{"name":"authorization","secret":true}]"#));
    assert_eq!(passed.secrets[&slot("authorization")].expose(), "demo-1");
    assert_eq!(passed.moved_to, [name("authorization")]);
    assert!(passed.for_the_home.is_empty());
}

#[test]
fn a_name_that_is_taken_gets_a_number() {
    let moved_to = |home: &Home| {
        let passed = home.pass(&collection("demo-1"), Answer::KeepSecret);
        passed.unwrap().moved_to[0].to_string()
    };
    let mut home = Home::here();
    home.names = vec!["authorization", "authorization_2"];
    assert_eq!(moved_to(&home), "authorization_3");

    let stored = |value: &str| SecretMap::from([(slot("authorization"), SecretValue::new(value))]);
    home.names.clear();
    home.secrets = stored("another value");
    assert_eq!(moved_to(&home), "authorization_2");
    home.secrets = stored("demo-1");
    assert_eq!(moved_to(&home), "authorization");
    home.names = vec!["authorization"];
    assert_eq!(moved_to(&home), "authorization_2");
}

#[test]
fn a_header_set_moves_its_secret_to_the_globals() {
    let document = read(
        DocKind::Workspace,
        r#"{"header_sets":[{"name":"a","headers":[{"name":"X-Api-Key","value":"one"},{"name":"X-Api-Key","value":"two"},{"name":"x api key","value":"one"}]}]}"#,
    );
    let home = Home {
        is_this_document: false,
        ..Home::here()
    };
    let passed = home.pass(&document, Answer::KeepSecret).unwrap();
    let text = written(passed.document.get());
    assert_eq!(text.matches("{{x_api_key}}").count(), 2, "{text}");
    assert_eq!(text.matches("{{x_api_key_2}}").count(), 1, "{text}");
    assert!(passed.secrets.is_empty());
    let values: Vec<_> = passed
        .for_the_home
        .iter()
        .map(|(name, value)| (name.as_str(), value.expose()))
        .collect();
    assert_eq!(values, [("x_api_key", "one"), ("x_api_key_2", "two")]);
    assert_eq!(variable_home(&DocPath::workspace()), DocPath::globals());
}

#[test]
fn a_script_names_its_line_and_never_moves() {
    let text = r#"{"scripts":{"before_request":"let a = 1;\nlet b = 2;\nsend('demo-1');"}}"#;
    let document = read(DocKind::Folder, &text.replace("demo-", TOKEN));
    let Err(Refusal::CannotMove(findings)) = Home::here().pass(&document, Answer::KeepSecret)
    else {
        panic!("a script is edited by hand");
    };
    assert_eq!(
        (findings[0].line, findings[0].remedy),
        (3, Remedy::EditByHand)
    );
    let kept = Home::here().pass(&document, Answer::SaveAsItIs).unwrap();
    assert_eq!(*kept.document.get(), document);
}

#[test]
fn without_asking_only_new_values_are_labelled() {
    let saved = environment();
    let mut document = saved.clone();
    let added = pirap_domain::Variable::plain(name("new_token"), "fresh");
    document.variables_mut().unwrap().push(added);
    let finder = finder();
    let guard = SaveGuard::new(&finder);
    let answers = guard.answer_without_asking(&document, Some(&saved));
    let passed = Home::here().pass_with(&document, &answers).unwrap();
    assert_eq!(passed.labelled, [name("new_token")]);
    let answers = guard.answer_without_asking(&document, None);
    let passed = Home::here().pass_with(&document, &answers).unwrap();
    assert_eq!(passed.labelled.len(), 3);
}

#[test]
fn two_variables_with_one_name_are_not_labelled() {
    let document = read(
        DocKind::Globals,
        r#"{"variables":[{"name":"api_key","value":"a","enabled":false},{"name":"api_key","value":"b"}]}"#,
    );
    let refused = Home::here().pass(&document, Answer::KeepSecret);
    assert_eq!(
        refused,
        Err(Refusal::TwoVariablesShareAName(name("api_key")))
    );
}

#[test]
fn the_home_of_a_moved_secret_follows_the_plan() {
    for (path, home) in [
        (
            "collections/shop/a.yaml",
            "collections/shop/collection.yaml",
        ),
        (
            "collections/shop/in/deep/a.yaml",
            "collections/shop/collection.yaml",
        ),
        ("flows/pay/a.yaml", "flows/pay/flow.yaml"),
        ("flows/pay/flow.yaml", "flows/pay/flow.yaml"),
        ("environments/dev.yaml", "environments/dev.yaml"),
        ("nfts/a.yaml", "globals.yaml"),
        ("workspace.yaml", "globals.yaml"),
    ] {
        let found = variable_home(&path.parse().unwrap());
        assert_eq!(found.as_str(), home, "{path}");
    }
}

#[test]
fn a_finding_gives_its_place_and_not_its_text() {
    let finder = finder();
    let findings: Vec<Finding> = SaveGuard::new(&finder).inspect(&collection("demo-1"));
    assert_eq!(
        findings[0].place,
        FieldPlace::Auth {
            field: "Authorization".to_owned()
        }
    );
    assert!(!format!("{:?}", findings).contains("demo-1"));
}

fn request(text: &str) -> Document {
    read(DocKind::Request, text)
}

fn moved(document: &Document) -> (String, Vec<(String, String)>) {
    let home = Home {
        is_this_document: false,
        ..Home::here()
    };
    let passed = home
        .pass(document, Answer::KeepSecret)
        .expect("every value can move");
    let values = passed.for_the_home.iter();
    let values = values.map(|(name, value)| (name.to_string(), value.expose().to_owned()));
    (written(passed.document.get()), values.collect())
}

fn pairs(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
    let pairs = pairs.iter();
    pairs
        .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
        .collect()
}

#[test]
fn a_variable_inside_a_credential_stays_outside_the_secret_value() {
    let (text, values) = moved(&request(
        r#"{"headers":[{"name":"X-Api-Key","value":"made-up-{{region}}-key"}]}"#,
    ));
    assert!(
        text.contains(r#""value":"{{x_api_key}}{{region}}{{x_api_key_2}}""#),
        "{text}"
    );
    assert_eq!(
        values,
        pairs(&[("x_api_key", "made-up-"), ("x_api_key_2", "-key")])
    );
}

#[test]
fn a_credential_in_a_body_is_named_after_its_own_label() {
    let (text, values) = moved(&request(
        r#"{"body":{"kind":"raw","text":"{\"partner_key\": \"made-up-partner-1\", \"password\": \"made-up-word-2\"}"}}"#,
    ));
    assert!(text.contains(r#"\"{{partner_key}}\""#), "{text}");
    assert_eq!(
        values,
        pairs(&[
            ("partner_key", "made-up-partner-1"),
            ("password", "made-up-word-2")
        ])
    );
}

#[test]
fn more_fields_of_a_token_are_asked_about_for_what_they_hold() {
    let finder = finder();
    let with = |fields: &str| {
        request(&format!(
            r#"{{"auth":{{"type":"oauth2","more_token_fields":"{fields}"}}}}"#
        ))
    };
    let plain = with("audience=blue-horse-7\\nresource=orders");
    assert!(SaveGuard::new(&finder).inspect(&plain).is_empty());
    let (text, values) = moved(&with(
        "audience=blue-horse-7\\nclient_secret=made-up-client-1",
    ));
    assert!(
        text.contains(r"audience=blue-horse-7\nclient_secret={{client_secret}}"),
        "{text}"
    );
    assert_eq!(values, pairs(&[("client_secret", "made-up-client-1")]));
}

#[test]
fn the_kind_of_token_openid_connect_sends_is_not_a_credential() {
    let finder = finder();
    let login = request(r#"{"auth":{"type":"openid_connect","token":"access_token"}}"#);
    assert!(SaveGuard::new(&finder).inspect(&login).is_empty());
}

#[test]
fn a_token_typed_where_openid_connect_names_its_kind_is_found() {
    let finder = finder();
    let login = request(r#"{"auth":{"type":"openid_connect","token":"made-up-bearer-7"}}"#);
    let findings = SaveGuard::new(&finder).inspect(&login);
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].pointer(), "/auth/token");
}

#[test]
fn every_line_with_a_credential_is_shown_without_it() {
    let finder = finder();
    let document = request(
        r#"{"scripts":{"before_request":"const a = 1\napi_key = \"made-up-first-1\"\nb()\npassword = \"made-up-second-2\"\r\n"}}"#,
    );
    let findings = SaveGuard::new(&finder).inspect(&document);
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].pointer(), "/scripts/before_request");
    assert_eq!(
        findings[0].masked_lines("***"),
        [
            (2, "api_key = \"***\"".to_owned()),
            (4, "password = \"***\"".to_owned())
        ]
    );
    let credentials: Vec<String> = findings[0]
        .credentials()
        .iter()
        .map(|value| value.expose().to_owned())
        .collect();
    assert_eq!(credentials, ["made-up-first-1", "made-up-second-2"]);
}

#[test]
fn the_names_of_a_move_are_told_before_it_is_made() {
    let finder = finder();
    let document = request(
        r#"{"headers":[{"name":"X-Api-Key","value":"made-up-one-1"}],"docs":"password = \"made-up-two-2\"","params":[{"name":"token","value":"made-up-three-3"}]}"#,
    );
    let findings = SaveGuard::new(&finder).inspect(&document);
    let home = VariableHome {
        is_this_document: false,
        names_in_use: [name("x_api_key")].into(),
        secrets: &SecretMap::new(),
    };
    let names = SaveGuard::names_of_the_moves(&findings, &home);
    let told: Vec<(&str, Vec<String>)> = findings
        .iter()
        .zip(&names)
        .map(|(finding, names)| {
            let names = names.iter().map(ToString::to_string);
            (finding.pointer(), names.collect())
        })
        .collect();
    assert_eq!(
        told,
        [
            ("/params/0/value", vec!["token".to_owned()]),
            ("/headers/0/value", vec!["x_api_key_2".to_owned()]),
            ("/docs", vec![]),
        ]
    );
}
