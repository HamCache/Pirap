use pirap_application::VariableEdit;
use pirap_application::ports::AddedState;
use pirap_application::session::AroundRequest;
use pirap_application::testing::FakeSender;
use pirap_domain::{Document, Group, SecretValue, Variable};

use crate::lab::{Lab, dev, environment, name};
use crate::sending::{collection, create, request, use_dev};

fn shop() -> Lab {
    let secret = |variable: &str| Variable::secret(name(variable));
    let group = Group {
        name: "Orders".to_owned(),
        variables: vec![
            secret("held"),
            secret("not_here"),
            Variable::plain(name("both"), "1"),
        ],
        auth: serde_json::from_str(r#"{"type":"bearer"}"#).unwrap(),
        ..Group::default()
    };
    let lab = Lab::new([
        (create(), request(r#"{"url":"http://a.test"}"#)),
        (collection(), Document::Collection(group)),
        (dev(), environment(&[("host", "a.test")])),
    ]);
    lab.put_secret(&collection(), "held", "hunter-22");
    lab
}

fn around(session: &pirap_application::session::WorkspaceSession) -> AroundRequest {
    let sender = FakeSender::default();
    session.around_request(&sender, &create()).unwrap()
}

fn names(around: &AroundRequest) -> Vec<&str> {
    let names = around.names.iter().map(|name| name.as_str());
    names.filter(|name| !name.starts_with('$')).collect()
}

#[test]
fn only_a_variable_with_a_value_at_some_level_is_known() {
    let session = shop().open();
    assert_eq!(names(&around(&session)), ["both", "held"]);
    use_dev(&session);
    assert_eq!(names(&around(&session)), ["both", "held", "host"]);
    let add = VariableEdit::Add {
        name: name("typed"),
        value: SecretValue::new("1"),
    };
    session.edit_variable(&dev(), add).unwrap();
    assert_eq!(names(&around(&session)), ["both", "held", "host", "typed"]);
    let known = around(&session).names;
    assert!(known.contains(&name("$guid")));
}

#[test]
fn a_secret_that_only_a_script_wrote_is_known() {
    let lab = shop();
    lab.put_secret_of_a_script(&dev(), "access_token", "made-up-token");
    let session = lab.open();
    use_dev(&session);
    let known = around(&session).names;
    assert!(known.contains(&name("access_token")), "{known:?}");
}

#[test]
fn the_nearest_auth_above_is_told_until_it_says_none() {
    let session = shop().open();
    let above = around(&session).auth_above.unwrap();
    assert_eq!((above.title.as_str(), above.path), ("Orders", collection()));
    session
        .edit_document(&collection(), |document| {
            if let Document::Collection(group) = document {
                group.auth = serde_json::from_str(r#"{"type":"none"}"#).unwrap();
            }
        })
        .unwrap();
    assert_eq!(around(&session).auth_above, None);
}

#[test]
fn added_headers_follow_what_the_request_types_and_turns_off() {
    let session = shop().open();
    let states = |around: AroundRequest| -> Vec<(&str, AddedState)> {
        let headers = around.added_headers.into_iter();
        headers.map(|header| (header.name, header.state)).collect()
    };
    let all = states(around(&session));
    assert!(all.iter().all(|(_, state)| *state == AddedState::Sent));
    let json = r#"{"url":"http://a.test","headers":[{"name":"accept","value":"a/b"},
        {"name":"Host","value":"b","enabled":false}],"added_headers_off":["User-Agent"]}"#;
    session
        .edit_document(&create(), |document| *document = request(json))
        .unwrap();
    assert_eq!(
        states(around(&session)),
        [
            ("Host", AddedState::Sent),
            ("User-Agent", AddedState::TurnedOff),
            ("Accept", AddedState::Replaced),
        ]
    );
}
