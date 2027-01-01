#![cfg(feature = "testing")]
#![expect(clippy::unwrap_used, reason = "a failed step of a test should stop it")]

#[path = "session/lab.rs"]
#[allow(dead_code, reason = "the tests of the session use the rest")]
mod lab;

use pirap_application::session::{Found, FoundKind, Place, WorkspaceSession};
use pirap_domain::{Actor, DocPath, Document, Group, TabMenu};

use lab::{Lab, dev, environment, set, staging};

const SECRET: &str = "blue-horse-7";

fn path(text: &str) -> DocPath {
    text.parse().unwrap()
}

fn create() -> DocPath {
    path("collections/orders/create.yaml")
}

fn list() -> DocPath {
    path("collections/orders/old/list.yaml")
}

fn request(json: &str) -> Document {
    Document::Request(Box::new(serde_json::from_str(json).unwrap()))
}

fn group(name: &str) -> Group {
    Group {
        name: name.to_owned(),
        ..Group::default()
    }
}

fn shop() -> Lab {
    Lab::new([
        (
            path("collections/orders/collection.yaml"),
            Document::Collection(group("Orders")),
        ),
        (
            path("collections/orders/old/folder.yaml"),
            Document::Folder(group("Old ones")),
        ),
        (
            create(),
            request(r#"{"name":"Create order","method":"POST","url":"{{host}}/v2/Orders"}"#),
        ),
        (
            list(),
            request(r#"{"name":"List","url":"http://a.test/v1/list?create=1"}"#),
        ),
        (
            path("collections/orders/recreate.yaml"),
            request(r#"{"name":"Recreate","url":"http://a.test"}"#),
        ),
        (dev(), environment(&[("host", "http://needle.test")])),
        (staging(), environment(&[])),
    ])
}

fn names(session: &WorkspaceSession, text: &str) -> Vec<String> {
    let found = session.search(text, 20).into_iter();
    found.map(|found| found.name).collect()
}

#[test]
fn a_request_is_found_by_its_name_and_by_a_part_of_its_url() {
    let session = shop().open();
    assert_eq!(
        names(&session, "create"),
        ["Create order", "Recreate", "List"]
    );
    assert_eq!(names(&session, "ORDER"), ["Create order"]);
    assert_eq!(names(&session, "a.test/v1"), ["List"]);
    assert_eq!(names(&session, "list v1"), ["List"]);
    assert_eq!(names(&session, "list v2"), [] as [&str; 0]);
    let found = session.search("list", 20);
    let expected = Found {
        path: list(),
        kind: FoundKind::Request {
            method: "GET".to_owned(),
            url: "http://a.test/v1/list?create=1".to_owned(),
        },
        name: "List".to_owned(),
        inside: vec!["Orders".to_owned(), "Old ones".to_owned()],
        was_opened: false,
    };
    assert_eq!(found, [expected]);
}

#[test]
fn an_environment_is_found_by_its_name_and_not_by_its_values() {
    let session = shop().open();
    let found = session.search("sta", 20);
    assert_eq!(found[0].path, staging());
    assert_eq!(found[0].kind, FoundKind::Environment);
    assert_eq!(names(&session, "needle"), [] as [&str; 0]);
}

#[test]
fn what_was_opened_last_comes_first_when_nothing_is_typed() {
    let lab = shop();
    let session = lab.open();
    session.open_tab(TabMenu::Request, &list());
    session.open_tab(TabMenu::Environment, &staging());
    session.open_tab(TabMenu::Request, &create());
    session.close_tab(TabMenu::Request, &create());
    let first = |session: &WorkspaceSession| {
        let found = session.search("  ", 20);
        let opened = found.iter().filter(|found| found.was_opened).count();
        (names(session, "")[..3].to_vec(), opened, found.len())
    };
    let expected = ["Create order", "staging", "List"].map(str::to_owned);
    assert_eq!(first(&session), (expected.to_vec(), 3, 5));
    assert_eq!(session.search("", 2).len(), 2);
    session.close().unwrap();
    drop(session);
    let session = lab.open();
    assert_eq!(first(&session), (expected.to_vec(), 3, 5));

    let to = path("collections/orders/collection.yaml");
    let place = Place::at_the_end_of(&to);
    let moved = session.move_in_tree(&list(), &place, &Actor::User);
    let found = session.search("", 3);
    assert_eq!(found[2].path, moved.unwrap().path);
    session.delete_in_tree(&create(), &Actor::User).unwrap();
    assert_eq!(names(&session, "")[..2], ["staging", "List"]);
}

#[test]
fn a_change_is_found_at_once_also_in_a_draft() {
    let lab = shop();
    let session = lab.open();
    assert_eq!(names(&session, "fresh"), [] as [&str; 0]);
    lab.edit_outside(&create(), request(r#"{"name":"Fresh"}"#));
    assert_eq!(names(&session, "fresh"), ["Fresh"]);
    let edit = |document: &mut Document| *document = request(r#"{"name":"Fresher"}"#);
    session.edit_document(&list(), edit).unwrap();
    assert_eq!(names(&session, "fresh"), ["Fresh", "Fresher"]);
}

#[test]
fn a_secret_value_is_never_searched_or_shown() {
    let lab = shop();
    let edit = pirap_application::VariableEdit::LabelSecret(lab::name("token"));
    lab.edit_outside(&dev(), environment(&[("token", SECRET)]));
    let session = lab.open();
    session.edit_variable(&dev(), edit).unwrap();
    session.edit_variable(&dev(), set("token", SECRET)).unwrap();
    let with_the_secret = format!(r#"{{"name":"Typed","url":"http://a.test/{SECRET}/x"}}"#);
    lab.edit_outside(&create(), request(&with_the_secret));
    for text in [SECRET, "horse", "blue"] {
        assert_eq!(session.search(text, 20), [], "{text}");
    }
    let found = session.search("typed", 20);
    assert_eq!(found.len(), 1);
    assert!(!format!("{found:?}").contains(SECRET), "{found:?}");
}

#[test]
fn a_new_request_without_a_name_says_so_and_is_found_by_the_words_shown_for_it() {
    let session = shop().open();
    let new = session.start_request();
    let edit = |document: &mut Document| *document = request(r#"{"url":"http://a.test/fresh"}"#);
    session.edit_document(&new, edit).unwrap();
    let unnamed = |text: &str| {
        let found = session.search_with_words_for_no_name(text, "New request", 20);
        let found = found.into_iter().filter(Found::has_no_name);
        found.map(|found| found.path).collect::<Vec<_>>()
    };
    for text in ["", "new", "NEW req", "quest", "new fresh", "fresh"] {
        assert_eq!(unnamed(text), std::slice::from_ref(&new), "{text}");
    }
    assert_eq!(unnamed("request-2"), []);
    assert_eq!(unnamed("create"), []);
    assert_eq!(names(&session, "fresh"), [""]);
    assert_eq!(names(&session, "request"), [] as [&str; 0]);

    let edit = |document: &mut Document| *document = request(r#"{"name":"Fresh"}"#);
    session.edit_document(&new, edit).unwrap();
    assert_eq!(unnamed(""), []);
    assert_eq!(names(&session, "new"), [] as [&str; 0]);
}

#[test]
fn a_saved_request_without_a_name_is_found_by_its_file() {
    let lab = shop();
    lab.edit_outside(&create(), request("{}"));
    let found = lab.open().search("create", 1).remove(0);
    assert_eq!(
        (found.name.as_str(), found.has_no_name()),
        ("create", false)
    );
}
