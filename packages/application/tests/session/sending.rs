use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::slice;
use std::sync::mpsc::channel;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use pirap_application::ports::{
    Certificate, Credentials, ExternalFileError, Part, PartContent, Payload, Proxy, SendError,
    SendOrder, StopSwitch, StoreError, WatchEvent,
};
use pirap_application::save_guard::Answers;
use pirap_application::session::{SaveOutcome, SessionError, WorkspaceSession};
use pirap_application::testing::{
    CountingBytes, FakeCallbacks, FakeConsent, FakeScripts, FakeSender, RecordingBrowser,
    RecordingWatcher, answer_to, packages_in_memory,
};
use pirap_application::{
    FileUse, Missing, SendPorts, SendProblem, SentAnswer, VariableEdit, WhyMissing,
};
use pirap_domain::history::SendResult;
use pirap_domain::request::AuthError;
use pirap_domain::{
    Actor, Address, AddressError, Carried, CommitId, Cookies, DocPath, Document, Event, Globals,
    Group, Head, SecretSlot, SecretValue, Timestamp, Variable,
};

use crate::lab::{DAY, Lab, branch, dev, environment, name, set, staging};

pub fn path(text: &str) -> DocPath {
    text.parse().unwrap()
}

pub fn create() -> DocPath {
    path("collections/orders/new/create.yaml")
}

pub fn collection() -> DocPath {
    path("collections/orders/collection.yaml")
}

fn folder() -> DocPath {
    path("collections/orders/new/folder.yaml")
}

pub fn request(json: &str) -> Document {
    Document::Request(Box::new(serde_json::from_str(json).unwrap()))
}

fn group(values: &[(&str, &str)], auth: &str) -> Group {
    let variables = values.iter();
    Group {
        variables: variables
            .map(|(variable, value)| Variable::plain(name(variable), *value))
            .collect(),
        auth: serde_json::from_str(auth).unwrap(),
        ..Group::default()
    }
}

pub fn ports(sender: &Arc<FakeSender>) -> SendPorts {
    SendPorts {
        sender: sender.clone(),
        browser: Arc::new(RecordingBrowser::default()),
        callbacks: Arc::new(FakeCallbacks::new(|_| Ok(Vec::new()))),
        random: Arc::new(CountingBytes::default()),
        scripts: Arc::new(FakeScripts::default()),
        watcher: Arc::new(RecordingWatcher::default()),
        packages: packages_in_memory(),
    }
}

pub fn send_with(
    session: &WorkspaceSession,
    sender: &Arc<FakeSender>,
) -> Result<SentAnswer, SendProblem> {
    let stop = StopSwitch::default();
    session.send(
        &ports(sender),
        &create(),
        &Actor::User,
        &FakeConsent::yes(),
        &stop,
    )
}

fn order_of(session: &WorkspaceSession) -> SendOrder {
    let sender = Arc::new(FakeSender::default());
    send_with(session, &sender).unwrap();
    sender.orders().remove(0)
}

fn problem_of(session: &WorkspaceSession) -> SendProblem {
    let sender = Arc::new(FakeSender::default());
    let problem = send_with(session, &sender).unwrap_err();
    assert!(sender.orders().is_empty(), "nothing is sent");
    problem
}

fn order_for(json: &str) -> SendOrder {
    order_of(&Lab::new([(create(), request(json))]).open())
}

fn text_of(payload: &Payload) -> &str {
    let Payload::Bytes { bytes, .. } = payload else {
        panic!("{payload:?}");
    };
    std::str::from_utf8(bytes).unwrap()
}

fn pairs(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
    let pairs = pairs.iter();
    pairs
        .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
        .collect()
}

pub fn use_dev(session: &WorkspaceSession) {
    session
        .switch_environment(Some(&dev()), &Actor::User)
        .unwrap();
}

fn missing(variable: &str, why: WhyMissing) -> Missing {
    let name = name(variable);
    Missing::Variable { name, why }
}

#[test]
fn every_field_takes_variables_and_only_enabled_rows_are_sent() {
    let json = r#"{
        "method": " PATCH ", "url": "{{v}}.test/{{v}}/:id/x:y#end",
        "params": [{"name":"{{v}}","value":"a&{{v}}"},{"name":"off","value":"1","enabled":false},{"name":"","value":"1"}],
        "path_variables": [{"name":"id","value":"{{v}}/2"}],
        "headers": [{"name":"X-{{v}}","value":"{{v}}"},{"name":"Off","value":"1","enabled":false}],
        "added_headers_off": ["accept"],
        "auth": {"type":"basic","username":"{{v}}","password":"{{v}}"},
        "body": {"kind":"urlencoded","rows":[{"name":"{{v}}","value":"{{v}}"},{"name":"off","value":"1","enabled":false}]},
        "settings": {"timeout_ms":1500,"proxy":{"custom":{"url":"{{v}}:1","username":"{{v}}","password":"{{v}}","bypass":["{{v}}"]}}}
    }"#;
    let lab = Lab::new([
        (create(), request(json)),
        (dev(), environment(&[("v", "a")])),
    ]);
    let session = lab.open();
    use_dev(&session);
    let order = order_of(&session);
    assert_eq!(order.method, "PATCH");
    assert_eq!(order.url, "http://a.test/a/a%2F2/x:y?a=a%26a#end");
    assert_eq!(order.headers, pairs(&[("X-a", "a")]));
    assert_eq!(order.added_headers_off, ["accept"]);
    let (username, password) = ("a".to_owned(), SecretValue::new("a"));
    assert_eq!(
        order.credentials,
        Credentials::Basic {
            username: username.clone(),
            password: password.clone()
        }
    );
    assert_eq!(order.payload, Payload::Form(pairs(&[("a", "a")])));
    assert_eq!(order.settings.timeout, Some(Duration::from_millis(1500)));
    let proxy = Proxy::Custom {
        url: "http://a:1".to_owned(),
        username,
        password,
        bypass: vec!["a".to_owned()],
    };
    assert_eq!(order.settings.proxy, proxy);
}

#[test]
fn the_request_goes_out_as_it_is_on_screen() {
    let lab = Lab::new([
        (create(), request(r#"{"url":"http://{{host}}/saved"}"#)),
        (dev(), environment(&[("host", "saved.test")])),
    ]);
    lab.put_local(&dev(), "host", "script.test");
    let session = lab.open();
    use_dev(&session);
    assert_eq!(order_of(&session).url, "http://script.test/saved");
    session
        .edit_variable(&dev(), set("host", "typed.test"))
        .unwrap();
    session
        .edit_document(&create(), |document| {
            *document = request(r#"{"url":"http://{{host}}/typed"}"#);
        })
        .unwrap();
    assert_eq!(order_of(&session).url, "http://typed.test/typed");
}

#[test]
fn the_nearest_level_gives_the_value_and_a_value_may_name_another() {
    let lab = Lab::new([
        (
            create(),
            request(r#"{"url":"http://a.test/{{a}}/{{b}}/{{c}}/{{d}}"}"#),
        ),
        (dev(), environment(&[("a", "environment")])),
        (
            folder(),
            Document::Folder(group(&[("a", "x"), ("b", "folder")], "null")),
        ),
        (
            collection(),
            Document::Collection(group(&[("a", "x"), ("b", "x"), ("c", "of-{{d}}")], "null")),
        ),
        (
            DocPath::globals(),
            Document::Globals(Globals {
                variables: vec![
                    Variable::plain(name("c"), "x"),
                    Variable::plain(name("d"), "global"),
                ],
                ..Globals::default()
            }),
        ),
    ]);
    let session = lab.open();
    use_dev(&session);
    assert_eq!(
        order_of(&session).url,
        "http://a.test/environment/folder/of-global/global"
    );
    session.switch_environment(None, &Actor::User).unwrap();
    assert_eq!(
        order_of(&session).url,
        "http://a.test/x/folder/of-global/global"
    );
}

#[test]
fn a_dynamic_variable_gets_a_new_value_each_time_unless_a_variable_has_its_name() {
    let json = r#"{"url":"http://a.test/{{$timestamp}}/{{$guid}}/{{$randomUUID}}/{{mine}}","headers":[{"name":"At","value":"{{$isoTimestamp}}"}]}"#;
    let lab = Lab::new([
        (create(), request(json)),
        (dev(), environment(&[("mine", "x{{$randomInt}}")])),
    ]);
    let session = lab.open();
    use_dev(&session);
    let order = order_of(&session);
    let parts: Vec<&str> = order.url.split('/').skip(3).collect();
    assert_eq!(parts[0], (100 * DAY / 1000).to_string());
    assert_eq!(parts[1].len(), 36);
    assert_ne!(parts[1], parts[2]);
    assert!(parts[3].starts_with('x') && parts[3][1..].parse::<u16>().unwrap() <= 1000);
    assert_eq!(order.headers[0].1, "1970-04-11T00:00:00.000Z");

    let json = r#"{"url":"http://a.test/{{$randomEmail}}"}"#;
    let session = Lab::new([(create(), request(json))]).open();
    let SendProblem::Missing(names) = problem_of(&session) else {
        panic!("an unknown name is missing");
    };
    assert_eq!(names, [missing("$randomEmail", WhyMissing::NoValue)]);
}

#[test]
fn every_value_that_is_missing_is_named_and_nothing_is_sent() {
    let json = r#"{
        "url": "http://{{none}}/:id/:gone/:typed/:off", "headers": [{"name":"A","value":"{{secret}} {{loop}}"}],
        "path_variables": [{"name":"id","value":""},{"name":"typed","value":"1"},{"name":"off","value":"","enabled":false}],
        "auth": {"type":"bearer"}
    }"#;
    let mut secrets = environment(&[("loop", "{{back}}"), ("back", "{{loop}}")]);
    let variables = secrets.variables_mut().unwrap();
    variables.push(Variable::secret(name("secret")));
    let lab = Lab::new([(create(), request(json)), (dev(), secrets)]);
    let session = lab.open();
    use_dev(&session);
    let SendProblem::Missing(found) = problem_of(&session) else {
        panic!("the values are missing");
    };
    let expected = [
        missing("none", WhyMissing::NoValue),
        missing("secret", WhyMissing::NotOnThisComputer),
        missing("loop", WhyMissing::RefersToItself),
        Missing::PathVariable("id".to_owned()),
        Missing::PathVariable("gone".to_owned()),
        Missing::SecretField(SecretSlot::parse("auth/token").unwrap()),
    ];
    let found: BTreeSet<Missing> = found.into_iter().collect();
    assert_eq!(found, expected.into());
    assert!(
        lab.events()
            .iter()
            .all(|(_, event)| !matches!(event, Event::RequestSent { .. }))
    );
}

#[test]
fn a_value_that_only_another_branch_chose_is_not_sent_after_a_save() {
    let mut secrets = environment(&[]);
    let labelled = ["a", "b"].map(|variable| Variable::secret(name(variable)));
    secrets.variables_mut().unwrap().extend(labelled);
    let lab = Lab::new([
        (create(), request(r#"{"url":"http://a.test/{{b}}"}"#)),
        (dev(), secrets),
    ]);
    lab.put_secret(&dev(), "b", "of-the-other-branch");
    lab.workspace.git.put_on_another_branch(dev());
    let session = lab.open();
    use_dev(&session);
    let rename = VariableEdit::Rename {
        from: name("a"),
        to: name("b"),
    };
    for edit in [VariableEdit::Remove(name("b")), rename] {
        session.edit_variable(&dev(), edit).unwrap();
    }
    let saved = session.save(&dev(), &Answers::default(), &Actor::User);
    assert!(matches!(saved, Ok(SaveOutcome::Saved { .. })), "{saved:?}");
    let SendProblem::Missing(found) = problem_of(&session) else {
        panic!("the value is missing");
    };
    assert_eq!(found, [missing("b", WhyMissing::NotOnThisComputer)]);
}

#[test]
fn a_document_that_cannot_be_read_is_told_and_not_skipped() {
    let lab = Lab::new([
        (create(), request(r#"{"url":"http://a.test/{{a}}"}"#)),
        (
            collection(),
            Document::Collection(group(&[("a", "1")], "null")),
        ),
        (staging(), environment(&[])),
    ]);
    let broken = StoreError::Parse {
        file: "collection.yaml".to_owned(),
        line: Some(3),
    };
    lab.workspace
        .documents
        .break_document(&collection(), Some(broken.clone()));
    let session = lab.open();
    let expected = SendProblem::Session(SessionError::Store(broken.clone()));
    assert_eq!(problem_of(&session), expected);

    let own = Lab::new([(create(), request(r#"{"url":"http://a.test/"}"#))]);
    let session_of_own = own.open();
    session_of_own
        .edit_document(&create(), |document| {
            *document = request(r#"{"url":"http://a.test/typed","auth":{"type":"basic"}}"#);
        })
        .unwrap();
    own.workspace
        .documents
        .break_document(&create(), Some(broken));
    let changed = WatchEvent::DocumentsChanged(vec![create()]);
    own.workspace.watcher.send(&changed);
    assert_eq!(
        problem_of(&session_of_own),
        expected,
        "a draft hides nothing"
    );
    let stop = StopSwitch::default();
    let sender = Arc::new(FakeSender::default());
    let not_a_request = session.send(
        &ports(&sender),
        &staging(),
        &Actor::User,
        &FakeConsent::yes(),
        &stop,
    );
    assert_eq!(not_a_request, Err(SendProblem::NotARequest(staging())));
}

#[test]
fn a_path_variable_that_is_switched_off_goes_as_it_is_typed() {
    let order = order_for(
        r#"{"url":"a.test/:id/:no","path_variables":[{"name":"id","value":"7"},{"name":"no","value":"8","enabled":false}]}"#,
    );
    assert_eq!(order.url, "http://a.test/7/:no");
}

#[test]
fn a_url_that_leads_nowhere_is_refused() {
    let refused = |url: &str| {
        let json = serde_json::json!({ "url": url }).to_string();
        problem_of(&Lab::new([(create(), request(&json))]).open())
    };
    assert_eq!(refused(""), SendProblem::BadUrl(AddressError::Empty));
    assert_eq!(
        refused("ftp://a.test"),
        SendProblem::BadUrl(AddressError::Scheme)
    );
    assert_eq!(
        refused("http://a.test:99999"),
        SendProblem::BadUrl(AddressError::Port)
    );
}

#[test]
fn comments_leave_a_json_body_before_the_variables_come_in() {
    let body = r#"{"url":"a.test","body":{"kind":"raw","language":"json","text":"{\n  // {{gone}}\n  \"a\": \"//b\", /* c */ \"n\": {{n}}\n}"}}"#;
    let lab = Lab::new([
        (create(), request(body)),
        (dev(), environment(&[("n", "\"// kept\"")])),
    ]);
    let session = lab.open();
    use_dev(&session);
    let order = order_of(&session);
    assert_eq!(
        text_of(&order.payload),
        "{\n  \n  \"a\": \"//b\",  \"n\": \"// kept\"\n}"
    );
    let text =
        order_for(r#"{"url":"a.test","body":{"kind":"raw","language":"text","text":"a // b"}}"#);
    let expected = Payload::Bytes {
        content_type: Some("text/plain".to_owned()),
        bytes: b"a // b".to_vec(),
    };
    assert_eq!(text.payload, expected);
}

#[test]
fn a_graphql_body_has_the_query_the_variables_and_the_operation() {
    let body = |fields: &str| format!(r#"{{"url":"a.test","body":{{"kind":"graphql",{fields}}}}}"#);
    let order = order_for(&body(
        r#""query":"query A { a(b: \"c\") }","variables":"{ \"n\": 12345678901234567890.10 /* x */ }","operation":"A""#,
    ));
    assert_eq!(
        text_of(&order.payload),
        r#"{"query":"query A { a(b: \"c\") }","variables":{ "n": 12345678901234567890.10  },"operationName":"A"}"#
    );
    let order = order_for(&body(r#""query":"{ a }""#));
    assert_eq!(
        text_of(&order.payload),
        r#"{"query":"{ a }","variables":{}}"#
    );
    for variables in ["[1]", "{", "1"] {
        let json = body(&format!(r#""query":"{{ a }}","variables":"{variables}""#));
        let session = Lab::new([(create(), request(&json))]).open();
        assert_eq!(problem_of(&session), SendProblem::BadGraphQlVariables);
    }
}

#[test]
fn auth_comes_from_the_nearest_group_and_none_stops_it() {
    let bearer = |token: &str| format!(r#"{{"type":"bearer","token":"{{{{{token}}}}}"}}"#);
    let sent = |own: &str, of_the_folder: &str| {
        let json = format!(r#"{{"url":"a.test","auth":{own}}}"#);
        let lab = Lab::new([
            (create(), request(&json)),
            (
                folder(),
                Document::Folder(group(&[("f", "folder")], of_the_folder)),
            ),
            (
                collection(),
                Document::Collection(group(&[("c", "collection")], &bearer("c"))),
            ),
        ]);
        match order_of(&lab.open()).credentials {
            Credentials::Text { value, .. } => value.expose().to_owned(),
            Credentials::None => "none".to_owned(),
            other => format!("{other:?}"),
        }
    };
    let none = r#"{"type":"none"}"#;
    assert_eq!(sent("null", "null"), "Bearer collection");
    assert_eq!(sent("null", &bearer("f")), "Bearer folder");
    assert_eq!(sent("null", none), "none");
    assert_eq!(sent(none, "null"), "none");
    assert_eq!(sent(&bearer("c"), &bearer("f")), "Bearer collection");
}

#[test]
fn a_secret_of_the_collections_auth_form_is_used_by_its_requests() {
    let auth = r#"{"type":"api_key","key":"X-Key","place":"query"}"#;
    let lab = Lab::new([
        (create(), request(r#"{"url":"a.test"}"#)),
        (collection(), Document::Collection(group(&[], auth))),
    ]);
    let session = lab.open();
    let slot = SecretSlot::parse("auth/value").unwrap();
    session
        .set_secret_field(&collection(), &slot, SecretValue::new("hunter2"))
        .unwrap();
    let Credentials::Text { name, value, .. } = order_of(&session).credentials else {
        panic!("an API key is a text");
    };
    assert_eq!((name.as_str(), value.expose()), ("X-Key", "hunter2"));
}

#[test]
fn an_auth_that_cannot_be_read_is_refused_without_its_secrets() {
    let refused = |auth: &str| {
        let json = format!(r#"{{"url":"a.test","auth":{auth}}}"#);
        let mut labelled = environment(&[]);
        let variables = labelled.variables_mut().unwrap();
        variables.push(Variable::secret(name("pin")));
        let lab = Lab::new([(create(), request(&json)), (dev(), labelled)]);
        lab.put_secret(&dev(), "pin", "hunter2");
        let session = lab.open();
        use_dev(&session);
        problem_of(&session)
    };
    let choice = |value: &str| {
        SendProblem::BadAuth(AuthError::UnknownChoice {
            field: "algorithm",
            value: value.to_owned(),
        })
    };
    assert_eq!(
        refused(r#"{"type":"jwt","algorithm":"HS1"}"#),
        choice("HS1")
    );
    assert_eq!(
        refused(r#"{"type":"jwt","algorithm":"a {{pin}}"}"#),
        choice("a ***")
    );
    let unknown = AuthError::UnknownKind("future".to_owned());
    assert_eq!(
        refused(r#"{"type":"future"}"#),
        SendProblem::BadAuth(unknown)
    );
}

#[test]
fn headers_whose_value_is_a_secret_are_named_for_a_redirect() {
    let json = r#"{"url":"a.test","headers":[
        {"name":"Accept","value":"{{plain}}"},
        {"name":"X-{{plain}}","value":"n {{pin}}"},
        {"name":"X-Through","value":"{{through}}"},
        {"name":"X-Api-Key","value":"sk_live_51demoNOTREAL00000000"},
        {"name":"X-Api-Key","value":"sk_live_51demoNOTREAL00000000"},
        {"name":"Off","value":"{{pin}}","enabled":false}
    ]}"#;
    let mut labelled = environment(&[("plain", "a"), ("through", "{{pin}}")]);
    let variables = labelled.variables_mut().unwrap();
    variables.push(Variable::secret(name("pin")));
    let lab = Lab::new([(create(), request(json)), (dev(), labelled)]);
    lab.put_secret(&dev(), "pin", "12");
    let session = lab.open();
    use_dev(&session);
    let order = order_of(&session);
    assert_eq!(order.private_headers, ["X-a", "X-Through", "X-Api-Key"]);
    assert_eq!(order.headers.len(), 5);
}

#[test]
fn a_body_that_holds_a_secret_is_named_for_a_redirect() {
    let is_private = |body: &str| {
        let json = format!(
            r#"{{"url":"a.test","headers":[{{"name":"X","value":"{{{{pin}}}}"}}],"body":{body}}}"#
        );
        let mut labelled = environment(&[("through", "{{pin}}"), ("plain", "a")]);
        let variables = labelled.variables_mut().unwrap();
        variables.push(Variable::secret(name("pin")));
        let lab = Lab::new([(create(), request(&json)), (dev(), labelled)]);
        lab.put_secret(&dev(), "pin", "12");
        let session = lab.open();
        use_dev(&session);
        order_of(&session).is_payload_private
    };
    let raw = |text: &str| format!(r#"{{"kind":"raw","language":"text","text":"{text}"}}"#);
    assert!(is_private(&raw("{{through}}")));
    assert!(is_private(
        r#"{"kind":"form_data","rows":[{"name":"a","value":"{{pin}}"}]}"#
    ));
    assert!(!is_private(&raw("{{plain}}")));
    assert!(!is_private(r#"{"kind":"none"}"#));
}

#[test]
fn values_that_double_each_other_end_in_a_problem_and_not_in_a_full_memory() {
    let of = |values: Vec<(String, String)>| {
        let values: Vec<(&str, &str)> = values
            .iter()
            .map(|(name, value)| (name.as_str(), value.as_str()))
            .collect();
        let lab = Lab::new([
            (create(), request(r#"{"url":"http://a.test/{{v0}}"}"#)),
            (dev(), environment(&values)),
        ]);
        let session = lab.open();
        use_dev(&session);
        session
    };
    let doubled = (0..31).map(|n| {
        let next = n + 1;
        (format!("v{n}"), format!("{{{{v{next}}}}}{{{{v{next}}}}}"))
    });
    let doubled = doubled.chain([("v31".to_owned(), "x".to_owned())]);
    let session = of(doubled.collect());
    assert_eq!(problem_of(&session), SendProblem::ValuesGrowTooLarge);
    let stop = StopSwitch::default();
    stop.stop();
    let ports = ports(&Arc::new(FakeSender::default()));
    let stopped = session.send(&ports, &create(), &Actor::User, &FakeConsent::yes(), &stop);
    let error = SendError::Stopped;
    let branch = branch("main");
    assert_eq!(stopped, Err(SendProblem::NotAnswered { branch, error }));

    let chain = |length: usize| {
        let links = (0..length).map(|n| (format!("v{n}"), format!("{{{{v{}}}}}", n + 1)));
        let end = (format!("v{length}"), "x".to_owned());
        of(links.chain([end]).collect())
    };
    assert_eq!(order_of(&chain(30)).url, "http://a.test/x");
    assert_eq!(problem_of(&chain(40)), SendProblem::ValuesGrowTooLarge);
}

const WITH_FILES: &str = r#"{
    "url": "a.test",
    "body": {"kind":"form_data","rows":[
        {"name":"note","value":"x","content_type":"text/markdown"},
        {"name":"receipt","file":"files/r.pdf"},
        {"name":"off","file":"files/never.pdf","enabled":false}
    ]},
    "settings": {"client_certificate":{"pem":{"certificate":"/keys/me.pem","key":"/keys/me.key"}}}
}"#;

#[test]
fn a_file_is_sent_only_after_the_user_chose_it_for_that_use() {
    let lab = Lab::new([(create(), request(WITH_FILES))]);
    let inside = Path::new("/work/shop/files/r.pdf");
    let session = lab.open();
    let missing = ExternalFileError::NotFound(inside.to_owned());
    assert_eq!(problem_of(&session), SendProblem::ExternalFile(missing));
    let keys = ["/keys/me.pem", "/keys/me.key"].map(Path::new);
    for file in [inside, keys[0], keys[1]] {
        lab.files.put(file, "x");
    }
    let refused = |purpose, file: &Path| SendProblem::FileNotChosen(purpose, file.to_owned());
    assert_eq!(problem_of(&session), refused(FileUse::Body, inside));
    let choose = |purpose, file: &Path| session.choose_file(purpose, file).unwrap();
    choose(FileUse::Certificate, inside);
    assert_eq!(problem_of(&session), refused(FileUse::Body, inside));
    assert_eq!(choose(FileUse::Body, inside), "files/r.pdf");
    assert_eq!(problem_of(&session), refused(FileUse::Certificate, keys[0]));
    assert_eq!(choose(FileUse::Certificate, keys[0]), "/keys/me.pem");
    choose(FileUse::Certificate, keys[1]);

    let order = order_of(&lab.open());
    assert!(order.is_payload_private);
    let part = |name: &str, content_type: Option<&str>, content| Part {
        name: name.to_owned(),
        content_type: content_type.map(str::to_owned),
        content,
    };
    let parts = vec![
        part(
            "note",
            Some("text/markdown"),
            PartContent::Text("x".to_owned()),
        ),
        part("receipt", None, PartContent::Attached(inside.to_owned())),
    ];
    assert_eq!(order.payload, Payload::Multipart(parts));
    let certificate = Certificate::Pem {
        certificate: keys[0].to_owned(),
        key: keys[1].to_owned(),
        passphrase: SecretValue::new(""),
    };
    assert_eq!(order.settings.client_certificate, Some(certificate));
}

#[test]
fn a_chosen_name_that_now_leads_to_another_file_is_refused() {
    let json = r#"{"url":"a.test","body":{"kind":"binary","file":"files/data"}}"#;
    let lab = Lab::new([(create(), request(json))]);
    let session = lab.open();
    let (link, safe, private) = ("/work/shop/files/data", "/data/safe", "/home/me/id_rsa");
    lab.files.put(safe, "x");
    lab.files.put(private, "x");
    lab.files.link(link, safe);
    session.choose_file(FileUse::Body, Path::new(link)).unwrap();
    let sent = Payload::Attached(PathBuf::from(safe));
    assert_eq!(order_of(&session).payload, sent);
    lab.files.link(link, private);
    let refused = SendProblem::FileNotChosen(FileUse::Body, PathBuf::from(link));
    assert_eq!(problem_of(&session), refused);
}

#[test]
fn a_yes_for_a_file_does_not_hold_for_another_file_behind_the_same_link() {
    let link = "/work/shop/files/data";
    let body = r#""body":{"kind":"binary","file":"files/data"}"#;
    let pfx = r#""settings":{"client_certificate":{"pfx":{"file":"files/data"}}}"#;
    let pem = r#""settings":{"client_certificate":{"pem":{"certificate":"files/data","key":"files/data"}}}"#;
    for (purpose, what) in [
        (FileUse::Body, body),
        (FileUse::Certificate, pfx),
        (FileUse::Certificate, pem),
    ] {
        let json = format!(r#"{{"url":"http://a.test/",{what}}}"#);
        let lab = Lab::new([(create(), request(&json))]);
        let session = lab.open();
        let files = ["/data/safe", "/data/private"];
        for file in files {
            lab.files.put(file, "x");
            session.choose_file(purpose, Path::new(file)).unwrap();
        }
        let asks_with = |target: &str| {
            lab.files.link(link, target);
            let consent = FakeConsent::yes();
            let ports = ports(&Arc::default());
            let stop = StopSwitch::default();
            let sent = session.send(&ports, &create(), &Actor::User, &consent, &stop);
            sent.unwrap();
            consent.asked().concat().len()
        };
        let asked = [files[0], files[0], files[1], files[1]].map(asks_with);
        assert_eq!(asked, [1, 0, 1, 0], "{what}");
    }
}

#[test]
fn cookies_are_kept_after_the_answer_and_go_with_the_next_request() {
    let lab = Lab::new([(create(), request(r#"{"url":"http://a.test/x"}"#))]);
    let session = lab.open();
    let sender = Arc::new(FakeSender::new(|order, _| {
        let set = [
            ("set-cookie", "id=blue-horse-7"),
            ("X-Echo", "blue-horse-7"),
            ("Set-Cookie", "b=2; Domain=other.test"),
        ];
        Ok(answer_to(order, 200, &set, ""))
    }));
    send_with(&session, &sender).unwrap();
    send_with(&session, &sender).unwrap();
    let id = Some("id=blue-horse-7".to_owned());
    assert_eq!(sender.cookie_headers(), [None, id]);
    assert!(!lab.history_text().contains("blue-horse"));
    assert_eq!(session.cookies().unwrap().iter().count(), 1);
    session
        .edit_document(&create(), |document| {
            *document = request(r#"{"url":"http://a.test/x","settings":{"use_cookies":false}}"#);
        })
        .unwrap();
    assert!(order_of(&session).cookies.is_none());
}

const THROUGH_A_PROXY: &str = r#""proxy":{"custom":{"url":"http://proxy.test:3128"}}"#;
const UNCHECKED: &str = r#""verify_tls":false"#;

struct Shopper {
    session: Arc<WorkspaceSession>,
    sender: Arc<FakeSender>,
    consent: FakeConsent,
}

impl Shopper {
    fn new(url: &str, settings: &str, consent: FakeConsent) -> Self {
        let json = format!(r#"{{"url":"{url}","settings":{{{settings}}}}}"#);
        Self {
            session: Lab::new([(create(), request(&json))]).open(),
            sender: Arc::default(),
            consent,
        }
    }

    fn with_a_cookie_of(self, url: &str, text: &str) -> Self {
        let from = Address::of(url).unwrap();
        let take = |cookies: &mut Cookies| {
            let now = Timestamp::from_millis(0);
            cookies.take(text, &from, now).unwrap();
        };
        self.session.change_cookies(take).unwrap();
        self
    }

    fn send(&self) -> Result<SentAnswer, SendProblem> {
        let stop = StopSwitch::default();
        let ports = ports(&self.sender);
        self.session
            .send(&ports, &create(), &Actor::User, &self.consent, &stop)
    }

    fn asked(&self) -> Vec<(String, Carried)> {
        let asked = self.consent.asked().into_iter().flatten();
        asked.map(|one| (one.to.host, one.what)).collect()
    }
}

#[test]
fn cookies_take_a_proxy_of_the_workspace_or_unchecked_tls_only_after_a_yes() {
    let cookies = ("a.test".to_owned(), Carried::Cookies);
    for settings in [THROUGH_A_PROXY, UNCHECKED] {
        let shopper = |consent| {
            Shopper::new("https://a.test/x", settings, consent)
                .with_a_cookie_of("https://a.test/", "id=blue-horse-7")
        };
        let refused = shopper(FakeConsent::no());
        let problem = refused.send().unwrap_err();
        assert!(matches!(problem, SendProblem::NotAgreed(_)), "{problem:?}");
        assert_eq!(refused.sender.orders().len(), 0, "{settings}");

        let agreed = shopper(FakeConsent::yes());
        agreed.send().unwrap();
        agreed.send().unwrap();
        assert_eq!(agreed.asked(), slice::from_ref(&cookies), "{settings}");
        let id = Some("id=blue-horse-7".to_owned());
        assert_eq!(agreed.sender.cookie_headers(), [id.clone(), id]);
    }
}

#[test]
fn cookies_for_a_host_in_another_script_are_asked_about_under_its_ascii_name() {
    for typed in ["bücher.test", "BÜCHER.test", "xn--bcher-kva.test"] {
        let url = format!("https://{typed}/x");
        let shopper = Shopper::new(&url, UNCHECKED, FakeConsent::yes())
            .with_a_cookie_of("https://xn--bcher-kva.test/", "id=blue-horse-7");
        shopper.send().unwrap();
        let ascii = ("xn--bcher-kva.test".to_owned(), Carried::Cookies);
        assert_eq!(shopper.asked(), [ascii], "{typed}");
        let id = Some("id=blue-horse-7".to_owned());
        assert_eq!(shopper.sender.cookie_headers(), [id], "{typed}");
    }
}

#[test]
fn cookies_of_another_path_of_the_same_server_are_asked_about_too() {
    let shopper = Shopper::new("https://a.test/x", UNCHECKED, FakeConsent::yes())
        .with_a_cookie_of("https://a.test/", "id=blue-horse-7; Path=/account");
    shopper.send().unwrap();
    assert_eq!(shopper.asked().len(), 1, "a redirect can lead to that path");
}

#[test]
fn nobody_is_asked_about_cookies_that_do_not_leave_or_take_a_safe_route() {
    let asked = |url: &str, settings: &str| {
        let shopper = Shopper::new(url, settings, FakeConsent::no())
            .with_a_cookie_of("https://a.test/", "id=blue-horse-7; Secure");
        shopper.send().unwrap();
        shopper.sender.cookie_headers().remove(0)
    };
    let id = Some("id=blue-horse-7".to_owned());
    for settings in ["", r#""proxy":"off""#, r#""send_auth_to_other_hosts":true"#] {
        assert_eq!(asked("https://a.test/x", settings), id, "{settings}");
    }
    let switched_off = format!(r#"{UNCHECKED},"use_cookies":false"#);
    for (url, settings) in [
        ("https://b.test/x", THROUGH_A_PROXY),
        ("http://a.test/x", THROUGH_A_PROXY),
        ("https://b.test/x", UNCHECKED),
        ("https://a.test/x", &switched_off),
    ] {
        assert_eq!(asked(url, settings), None, "{url} {settings}");
    }
}

#[test]
fn on_a_route_that_is_not_safe_a_redirect_to_another_host_gets_no_cookies_but_may_set_some() {
    let after_a_redirect = |settings: &str| {
        let shopper = Shopper::new("https://a.test/x", settings, FakeConsent::yes())
            .with_a_cookie_of("https://a.test/", "id=blue-horse-7")
            .with_a_cookie_of("https://b.test/", "other=red-cow-8");
        shopper.send().unwrap();
        let jar = shopper.sender.orders().remove(0).cookies.unwrap();
        let given = |url: &str| {
            let cookies = jar.header_for(url)?;
            Some(cookies.expose().to_owned())
        };
        jar.take("https://c.test/", &["new=1".to_owned()]);
        let is_kept = shopper.session.cookies().unwrap().iter().count() == 3;
        assert!(is_kept, "{settings}");
        [
            "https://a.test/y",
            "https://b.test/",
            "http://a.test/",
            "https://a.test:8443/",
        ]
        .map(|url| given(url).is_some())
    };
    for settings in [THROUGH_A_PROXY, UNCHECKED] {
        let given = after_a_redirect(settings);
        assert_eq!(given, [true, false, false, false], "{settings}");
    }
    assert_eq!(after_a_redirect(""), [true; 4]);
}

fn sent_events(lab: &Lab) -> Vec<Event> {
    let events = lab.events().into_iter().map(|(_, event)| event);
    events
        .filter(|event| matches!(event, Event::RequestSent { .. }))
        .collect()
}

#[test]
fn history_tells_what_was_sent_and_hides_every_secret() {
    const TOKEN: &str = "blue horse/7";
    let json = r#"{
        "method":"POST","url":"http://a.test/orders","params":[{"name":"k","value":"{{token}}"}],
        "headers":[{"name":"Cookie","value":"plain=1"},{"name":"Accept","value":"text/html"},{"name":"X-Note","value":"n {{token}}"}],
        "auth":{"type":"bearer","token":"{{token}}"},
        "body":{"kind":"raw","language":"text","text":"12345"}}"#;
    let lab = Lab::new([
        (create(), request(json)),
        (dev(), environment(&[("token", "")])),
    ]);
    lab.put_secret(&dev(), "token", TOKEN);
    let mut labelled = environment(&[]);
    labelled
        .variables_mut()
        .unwrap()
        .push(Variable::secret(name("token")));
    lab.edit_outside(&dev(), labelled);
    let session = lab.open();
    use_dev(&session);
    let sender = Arc::new(FakeSender::new(|order, _| {
        let Credentials::Text { name, value, .. } = &order.credentials else {
            panic!("{:?}", order.credentials);
        };
        let headers = [
            ("Set-Cookie", "s=1"),
            ("X-Echo", value.expose()),
            ("X-Id", "7"),
        ];
        let mut answer = answer_to(order, 201, &headers, "made");
        answer.reason = "Created".to_owned();
        answer
            .sent
            .headers
            .push((name.clone(), value.expose().to_owned()));
        Ok(answer)
    }));
    let sent = send_with(&session, &sender).unwrap();
    assert_eq!(sent.branch, branch("main"));
    assert_eq!(sent.answer.status, 201);
    let events = sent_events(&lab);
    let [
        Event::RequestSent {
            document,
            environment,
            method,
            url,
            headers,
            body_bytes,
            millis,
            result,
            tests: None,
        },
    ] = &events[..]
    else {
        panic!("{events:?}");
    };
    assert_eq!((document, environment.as_ref()), (&create(), Some(&dev())));
    assert_eq!((method.as_str(), *body_bytes, *millis), ("POST", 5, 84));
    assert_eq!(url.as_str(), "http://a.test/orders?k=***");
    let shown = |headers: &[pirap_domain::history::HeaderLine<pirap_domain::RedactedText>]| {
        let lines = headers
            .iter()
            .map(|line| format!("{}: {}", line.name, line.value));
        lines.collect::<Vec<_>>()
    };
    let expected = [
        "Cookie: ***",
        "Accept: text/html",
        "X-Note: n ***",
        "Authorization: ***",
    ];
    assert_eq!(shown(headers), expected);
    let SendResult::Answered {
        status,
        reason,
        headers,
        body_bytes,
    } = result
    else {
        panic!("{result:?}");
    };
    assert_eq!((*status, reason.as_str(), *body_bytes), (201, "Created", 4));
    assert_eq!(
        shown(headers),
        ["Set-Cookie: ***", "X-Echo: Bearer ***", "X-Id: 7"]
    );
}

#[test]
fn a_secret_that_was_changed_while_the_answer_came_is_hidden_too() {
    let json = r#"{"url":"a.test","auth":{"type":"bearer"}}"#;
    let lab = Lab::new([(create(), request(json))]);
    let session = lab.open();
    let slot = SecretSlot::parse("auth/token").unwrap();
    let put = |session: &WorkspaceSession, text: &str| {
        session
            .set_secret_field(&create(), &slot, SecretValue::new(text))
            .unwrap();
    };
    put(&session, "blue-horse-7");
    let edited = Mutex::new(Some(session.clone()));
    let again = slot.clone();
    let sender = Arc::new(FakeSender::new(move |_, _| {
        let session = edited.lock().unwrap().take().unwrap();
        session
            .set_secret_field(&create(), &again, SecretValue::new("other"))
            .unwrap();
        Err(SendError::BadAnswer("echo blue-horse-7".to_owned()))
    }));
    send_with(&session, &sender).unwrap_err();
    let text = lab.history_text();
    assert!(!text.contains("blue-horse"), "{text}");
    assert!(
        text.contains("the answer is not valid HTTP: echo ***"),
        "{text}"
    );
}

#[test]
fn a_stop_and_an_error_each_leave_an_entry() {
    let lab = Lab::new([(create(), request(r#"{"url":"a.test"}"#))]);
    let session = lab.open();
    let clock = lab.clock.clone();
    let failing = Arc::new(FakeSender::new(move |_, _| {
        clock.advance_millis(250);
        Err(SendError::ConnectionLost)
    }));
    let problem = send_with(&session, &failing).unwrap_err();
    let error = SendError::ConnectionLost;
    let branch = branch("main");
    assert_eq!(problem, SendProblem::NotAnswered { branch, error });

    let sender = Arc::new(FakeSender::default());
    let stop = StopSwitch::default();
    stop.stop();
    let stopped = session.send(
        &ports(&sender),
        &create(),
        &Actor::User,
        &FakeConsent::yes(),
        &stop,
    );
    assert!(matches!(
        stopped,
        Err(SendProblem::NotAnswered {
            error: SendError::Stopped,
            ..
        })
    ));
    assert!(sender.orders().is_empty());
    let results = sent_events(&lab).into_iter().map(|event| match event {
        Event::RequestSent { result, millis, .. } => (result, millis),
        other => panic!("{other:?}"),
    });
    let results: Vec<_> = results.collect();
    assert!(
        matches!(&results[0], (SendResult::Failed { error }, 250) if error.as_str() == "the server closed the connection"),
        "{results:?}"
    );
    assert_eq!(results[1].0, SendResult::Stopped);
}

#[test]
fn sends_run_side_by_side_and_leave_the_session_free() {
    let other = path("collections/orders/new/list.yaml");
    let lab = Lab::new([
        (create(), request(r#"{"url":"a.test/1"}"#)),
        (other.clone(), request(r#"{"url":"a.test/2"}"#)),
        (dev(), environment(&[("a", "")])),
    ]);
    let session = lab.open();
    let (arrived, both) = channel();
    let (release, released) = channel::<()>();
    let (arrived, released) = (Mutex::new(arrived), Mutex::new(released));
    let sender = Arc::new(FakeSender::new(move |order, _| {
        arrived.lock().unwrap().send(order.url.clone()).unwrap();
        released.lock().unwrap().recv().unwrap();
        Ok(answer_to(order, 200, &[], ""))
    }));
    thread::scope(|scope| {
        let sends = [&create(), &other].map(|path| {
            let (path, session, ports) = (path.clone(), &session, ports(&sender));
            scope.spawn(move || {
                let stop = StopSwitch::default();
                session.send(&ports, &path, &Actor::User, &FakeConsent::yes(), &stop)
            })
        });
        let wait = || both.recv_timeout(Duration::from_secs(10)).unwrap();
        let urls: BTreeSet<String> = [wait(), wait()].into();
        assert_eq!(urls.len(), 2);
        session.edit_variable(&dev(), set("a", "1")).unwrap();
        session.flush().unwrap();
        lab.switch_git_to("other");
        assert_eq!(session.current_branch(), branch("other"));
        for _ in 0..2 {
            release.send(()).unwrap();
        }
        for send in sends {
            assert_eq!(send.join().unwrap().unwrap().branch, branch("main"));
        }
    });
    let sent = lab.workspace.history.written().into_iter();
    let sent = sent.filter(|entry| matches!(entry.event, Event::RequestSent { .. }));
    let branches: Vec<_> = sent.map(|entry| entry.stamp.branch).collect();
    assert_eq!(branches, [branch("main"), branch("main")]);
}

#[test]
fn an_entry_names_the_commit_that_was_out_when_the_request_left() {
    let lab = Lab::new([(create(), request(r#"{"url":"a.test"}"#))]);
    let commit = |digit: &str| CommitId::parse(&digit.repeat(40)).unwrap();
    let head = |digit: &str| Head {
        branch: branch("main"),
        commit: Some(commit(digit)),
    };
    lab.workspace.git.switch_to(head("a"));
    let session = lab.open();
    let (git, watcher) = (lab.workspace.git.clone(), lab.workspace.watcher.clone());
    let next = head("b");
    let sender = Arc::new(FakeSender::new(move |order, _| {
        git.switch_to(next.clone());
        watcher.send(&pirap_application::ports::WatchEvent::HeadMoved(
            next.clone(),
        ));
        Ok(answer_to(order, 200, &[], ""))
    }));
    send_with(&session, &sender).unwrap();
    let last = lab.workspace.history.written().pop().unwrap();
    assert_eq!(last.stamp.commit, Some(commit("a")));
}

#[test]
fn a_token_that_was_emptied_is_not_sent_when_another_branch_has_the_request() {
    let bearer = r#"{"url":"http://a.test","auth":{"type":"bearer"}}"#;
    let lab = Lab::new([(create(), request(bearer))]);
    let session = lab.open();
    let token = SecretSlot::parse("auth/token").unwrap();
    let save_with = |text: &str| {
        let text = SecretValue::new(text);
        session.set_secret_field(&create(), &token, text).unwrap();
        let answers = Answers::default();
        let saved = session.save(&create(), &answers, &Actor::User).unwrap();
        assert!(matches!(saved, SaveOutcome::Saved { .. }), "{saved:?}");
    };
    save_with("blue-horse-7");
    lab.workspace.git.put_on_another_branch(create());
    save_with("");
    let problem = SendProblem::Missing(vec![Missing::SecretField(token.clone())]);
    assert_eq!(problem_of(&session), problem);
    assert_eq!(problem_of(&lab.open()), problem);
}

#[test]
fn history_hides_a_secret_that_holds_escapes_and_the_server_gets_it_unchanged() {
    const SIGNED: &str = "sv=2024%2D01&sig=Zm9vYmFy%3D/x";
    let json = r#"{"url":"http://a.test/:id","params":[{"name":"k","value":"{{signed}}"}],
        "path_variables":[{"name":"id","value":"{{signed}}"}]}"#;
    let mut labelled = environment(&[]);
    let variable = Variable::secret(name("signed"));
    labelled.variables_mut().unwrap().push(variable);
    let lab = Lab::new([(create(), request(json)), (dev(), labelled)]);
    lab.put_secret(&dev(), "signed", SIGNED);
    let session = lab.open();
    use_dev(&session);
    let url = "http://a.test/sv=2024%2D01&sig=Zm9vYmFy%3D%2Fx?k=sv=2024%2D01%26sig=Zm9vYmFy%3D/x";
    assert_eq!(order_of(&session).url, url);
    let events = sent_events(&lab);
    let [Event::RequestSent { url, .. }] = &events[..] else {
        panic!("{events:?}");
    };
    assert_eq!(url.as_str(), "http://a.test/***?k=***");
}

#[test]
fn a_secret_that_starts_the_fragment_is_hidden_in_both_pieces() {
    let path_variable = r#""url":"http://a.test/:id","path_variables":[{"name":"id","value":"{{signed}}"}],"settings":{"encode_url":false}"#;
    for (url, signed, before, after) in [
        (
            r#""url":"http://a.test/{{signed}}""#,
            "left-7731#sig%3Dright",
            "left-7731",
            "#sig%3Dright",
        ),
        (r#""url":"http://a.test/{{signed}}""#, "qz#jv", "qz", "#jv"),
        (path_variable, "left-7731#right", "left-7731", "#right"),
    ] {
        let json = format!(r#"{{{url},"params":[{{"name":"k","value":"v"}}]}}"#);
        let mut labelled = environment(&[]);
        let variable = Variable::secret(name("signed"));
        labelled.variables_mut().unwrap().push(variable);
        let lab = Lab::new([(create(), request(&json)), (dev(), labelled)]);
        lab.put_secret(&dev(), "signed", signed);
        let session = lab.open();
        use_dev(&session);
        let sender = Arc::new(FakeSender::new(|order, _| {
            let mut answer = answer_to(order, 200, &[], "");
            let page = order.url.split('#').next().unwrap().to_owned();
            answer.sent.headers.push(("Referer".to_owned(), page));
            Ok(answer)
        }));
        let _sent = send_with(&session, &sender).unwrap();
        assert_eq!(
            sender.orders()[0].url,
            format!("http://a.test/{before}?k=v{after}")
        );
        let events = sent_events(&lab);
        let [Event::RequestSent { url, headers, .. }] = &events[..] else {
            panic!("{events:?}");
        };
        assert_eq!(url.as_str(), "http://a.test/***?k=v***");
        assert_eq!(headers[0].value.as_str(), "http://a.test/***?k=v");
        for piece in [before, after] {
            assert!(!lab.history_text().contains(piece), "{piece}");
        }
    }
}
