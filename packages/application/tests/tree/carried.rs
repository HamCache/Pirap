use pirap_application::VariableEdit;
use pirap_application::ports::{DocumentStore, LocalChanges, SecretChanges};
use pirap_application::session::{CarriedVariable, MovePreview, Place};
use pirap_domain::{
    Actor, DocPath, Document, LocalValue, Reach, SecretMap, SecretSlot, SecretValue,
};

use crate::lab::{Lab, dev, environment, name, set, slot};
use crate::shop::{
    SECRET, collection, create, folder, get, new_name, orders, path, received, refund, request,
    returns, shop, users,
};

fn text(document: &Document) -> String {
    serde_json::to_string(document).unwrap()
}

fn on_disk(lab: &Lab, path: &DocPath) -> (String, SecretMap) {
    let (document, secrets) = lab.on_disk(path).unwrap();
    (text(&document), secrets)
}

fn carried(told: &MovePreview) -> Vec<(String, String)> {
    let pair = |one: &CarriedVariable| (one.from.to_string(), one.to.to_string());
    let mut all: Vec<_> = told.carried.iter().map(pair).collect();
    all.sort();
    all
}

fn pair(from: &str, to: &str) -> (String, String) {
    (from.to_owned(), to.to_owned())
}

fn nothing_leaks(lab: &Lab, secret: &str) {
    assert!(!lab.history_text().contains(secret));
    for path in [orders(), users(), create(), get()] {
        if let Ok((document, _)) = lab.on_disk(&path) {
            assert!(!text(&document).contains(secret), "{path}");
        }
    }
}

#[test]
fn the_server_receives_the_same_after_a_move_to_a_collection_with_other_values() {
    let lab = shop();
    let session = lab.open();
    let before = received(&session, &create());
    assert!(
        before.contains("of-orders") && before.contains(SECRET),
        "{before}"
    );
    let place = Place::at_the_end_of(&users());
    let expected = session.preview_move(&create(), &place).unwrap();
    let moved = session
        .move_in_tree(&create(), &place, &Actor::User)
        .unwrap();
    assert_eq!(moved.told, expected);
    assert_eq!(
        carried(&moved.told),
        [
            pair("domain", "domain"),
            pair("host", "host"),
            pair("login", "login"),
            pair("x_api_key", "x_api_key_2")
        ]
    );
    assert_eq!(received(&session, &moved.path), before);
    let (there, secrets) = on_disk(&lab, &users());
    assert!(there.contains("of-users") && there.contains("of-orders"));
    assert_eq!(secrets[&slot("login")].expose(), SECRET);
    assert_eq!(on_disk(&lab, &orders()).1.len(), 1, "the old one keeps it");
    nothing_leaks(&lab, SECRET);

    session
        .undo_move(&moved.undo.unwrap(), &Actor::User)
        .unwrap();
    assert_eq!(received(&session, &create()), before);
    assert_eq!(on_disk(&lab, &users()).1, SecretMap::new());
}

#[test]
fn a_copy_in_another_collection_sends_the_same_and_leaves_the_original() {
    let lab = shop();
    let session = lab.open();
    let before = received(&session, &create());
    let copy = |title: &str| {
        let name = crate::shop::new_name(title);
        let place = Place::at_the_end_of(&users());
        let copy = session.duplicate_in_tree(&create(), &name, Some(&place), &Actor::User);
        copy.unwrap()
    };
    let first = copy("First");
    assert_eq!(received(&session, &first.path), before);
    let second = copy("Second");
    assert_eq!(received(&session, &second.path), before);
    let used_again = [pair("x_api_key", "x_api_key_2")];
    assert_eq!(carried(&second.told), used_again);
    assert!(!second.told.carried[0].is_new_there);
    assert_eq!(received(&session, &create()), before);
    nothing_leaks(&lab, SECRET);
}

#[test]
fn a_secret_with_another_value_there_gets_a_new_name() {
    let lab = shop();
    let there = r#"{"name":"Users","variables":[{"name":"login","secret":true}]}"#;
    lab.edit_outside(&users(), collection(there));
    lab.put_secret(&users(), "login", "red-horse-8");
    let session = lab.open();
    let before = received(&session, &create());
    let place = Place::at_the_end_of(&users());
    let moved = session.move_in_tree(&create(), &place, &Actor::User);
    let moved = moved.unwrap();
    assert!(carried(&moved.told).contains(&pair("login", "login_2")));
    assert_eq!(received(&session, &moved.path), before);
    let (_, secrets) = on_disk(&lab, &users());
    assert_eq!(secrets[&slot("login")].expose(), "red-horse-8");
    assert_eq!(secrets[&slot("login_2")].expose(), SECRET);
    nothing_leaks(&lab, SECRET);
    nothing_leaks(&lab, "red-horse-8");
}

#[test]
fn a_new_name_is_used_nowhere_not_even_in_an_environment_or_a_kept_secret() {
    let lab = shop();
    lab.edit_outside(&dev(), environment(&[("x_api_key_2", "of-dev")]));
    lab.put_secret(&users(), "x_api_key_3", "of-another-branch");
    lab.put_secret_of_a_script(&returns(), "x_api_key_4", "of-a-script");
    lab.put_secret(&users(), "login", "of-another-branch");
    let session = lab.open();
    let before = received(&session, &create());
    let place = Place::at_the_end_of(&users());
    let moved = session.move_in_tree(&create(), &place, &Actor::User);
    let moved = moved.unwrap();
    let names = carried(&moved.told);
    assert!(
        names.contains(&pair("x_api_key", "x_api_key_5")),
        "{names:?}"
    );
    assert!(names.contains(&pair("login", "login_2")), "{names:?}");
    assert_eq!(received(&session, &moved.path), before);
    let (_, secrets) = on_disk(&lab, &users());
    assert_eq!(secrets[&slot("login")].expose(), "of-another-branch");
}

#[test]
fn a_value_of_a_script_moves_from_local_to_local() {
    let lab = shop();
    lab.put_local(&orders(), "x_api_key", "from-a-script");
    lab.put_local(&orders(), "domain", "script.test");
    let session = lab.open();
    let before = received(&session, &create());
    assert!(before.contains("from-a-script") && before.contains("script.test"));
    let place = Place::at_the_end_of(&users());
    let moved = session.move_in_tree(&create(), &place, &Actor::User);
    assert_eq!(received(&session, &moved.unwrap().path), before);
    let locals = lab.workspace.documents.load(&users()).unwrap().locals;
    assert_eq!(locals[&name("x_api_key_2")].text(), "from-a-script");
    assert_eq!(locals[&name("domain")].text(), "script.test");
    for path in [orders(), users()] {
        assert!(!on_disk(&lab, &path).0.contains("from-a-script"));
    }
}

#[test]
fn a_secret_that_a_script_set_moves_with_its_type_and_only_to_a_secret_file() {
    let lab = shop();
    for (path, value) in [(orders(), "blue-fox-3"), (users(), "red-fox-4")] {
        lab.put_secret_of_a_script(&path, "x_api_key", value);
    }
    lab.edit_outside(
        &create(),
        request(r#"{"url":"a.test/{{x_api_key}}/{{pin}}"}"#),
    );
    let pin = SecretSlot::parse("script_json/pin").unwrap();
    let changes = SecretChanges {
        set: SecretMap::from([(pin.clone(), SecretValue::new("5"))]),
        ..SecretChanges::default()
    };
    let documents = &lab.workspace.documents;
    documents.change_secrets(&orders(), changes).unwrap();
    let session = lab.open();
    let before = received(&session, &create());
    assert!(before.contains("/blue-fox-3/5"), "{before}");
    let place = Place::at_the_end_of(&users());
    let moved = session
        .move_in_tree(&create(), &place, &Actor::User)
        .unwrap();
    assert!(moved.told.carried.iter().all(|one| one.is_secret));
    assert_eq!(received(&session, &moved.path), before);
    let (_, secrets) = on_disk(&lab, &users());
    let of_a_script = |variable: &str| SecretSlot::set_by_a_script(&name(variable));
    assert_eq!(secrets[&of_a_script("x_api_key_2")].expose(), "blue-fox-3");
    assert_eq!(secrets[&of_a_script("x_api_key")].expose(), "red-fox-4");
    assert_eq!(secrets[&pin].expose(), "5");
    assert!(documents.load(&users()).unwrap().locals.is_empty());
    nothing_leaks(&lab, "blue-fox-3");

    let copy = new_name("Copy of Orders");
    let copy = session.duplicate_in_tree(&orders(), &copy, None, &Actor::User);
    let (_, of_the_copy) = on_disk(&lab, &copy.unwrap().path);
    assert_eq!(of_the_copy[&pin].expose(), "5");
}

#[test]
fn a_value_inside_a_value_is_followed_to_the_end() {
    let lab = shop();
    let there = r#"{"name":"Users","variables":[
        {"name":"host","value":"http://{{domain}}"},{"name":"domain","value":"users.test"}]}"#;
    lab.edit_outside(&users(), collection(there));
    let session = lab.open();
    let before = received(&session, &create());
    let place = Place::at_the_end_of(&users());
    let moved = session.move_in_tree(&create(), &place, &Actor::User);
    let moved = moved.unwrap();
    let names = carried(&moved.told);
    assert!(names.contains(&pair("host", "host_2")), "{names:?}");
    assert!(names.contains(&pair("domain", "domain_2")), "{names:?}");
    assert_eq!(received(&session, &moved.path), before);
}

#[test]
fn a_name_in_a_script_and_in_a_secret_field_is_changed_too() {
    let lab = shop();
    let script = "const k = pm.variables.get('x_api_key'); // x_api_key";
    let mut document = request(r#"{"url":"http://a.test","auth":{"type":"bearer"}}"#);
    if let Document::Request(request) = &mut document {
        request.scripts.before_request = script.to_owned();
    }
    lab.edit_outside(&create(), document);
    let session = lab.open();
    let token = SecretSlot::parse("auth/token").unwrap();
    let value = SecretValue::new("green-{{x_api_key}}");
    session.set_secret_field(&create(), &token, value).unwrap();
    let answers = Default::default();
    let _ = session.save(&create(), &answers, &Actor::User).unwrap();
    let before = received(&session, &create());
    assert!(before.contains("green-of-orders"), "{before}");
    let place = Place::at_the_end_of(&users());
    let moved = session.move_in_tree(&create(), &place, &Actor::User);
    let moved = moved.unwrap().path;
    assert_eq!(received(&session, &moved), before);
    let (document, secrets) = on_disk(&lab, &moved);
    assert!(
        document.contains("get('x_api_key_2'); // x_api_key\""),
        "{document}"
    );
    assert_eq!(secrets[&token].expose(), "green-{{x_api_key_2}}");
    nothing_leaks(&lab, "green-");
}

#[test]
fn a_folder_keeps_the_values_it_has_inside() {
    let lab = shop();
    let inside = r#"{"name":"Returns","variables":[{"name":"x_api_key","value":"of-returns"}]}"#;
    lab.edit_outside(&returns(), folder(inside));
    let uses = r#"{"url":"{{host}}/{{x_api_key}}"}"#;
    lab.edit_outside(&refund(), request(uses));
    let session = lab.open();
    let before = received(&session, &refund());
    let place = Place::at_the_end_of(&users());
    let moved = session.move_in_tree(&returns(), &place, &Actor::User);
    let moved = moved.unwrap();
    assert_eq!(
        carried(&moved.told),
        [pair("domain", "domain"), pair("host", "host")]
    );
    let refund = path("collections/users/returns/refund.yaml");
    assert_eq!(received(&session, &refund), before);
}

#[test]
fn a_value_of_a_folder_follows_a_request_that_leaves_it() {
    let lab = shop();
    let inside = r#"{"name":"Returns","variables":[{"name":"x_api_key","value":"of-returns"}]}"#;
    lab.edit_outside(&returns(), folder(inside));
    lab.edit_outside(&refund(), request(r#"{"url":"{{host}}/{{x_api_key}}"}"#));
    let session = lab.open();
    let before = received(&session, &refund());
    let place = Place::at_the_end_of(&orders());
    let moved = session.move_in_tree(&refund(), &place, &Actor::User);
    let moved = moved.unwrap();
    assert_eq!(carried(&moved.told), [pair("x_api_key", "x_api_key_2")]);
    assert_eq!(received(&session, &moved.path), before);
}

#[test]
fn a_name_that_the_environment_decides_keeps_its_name_and_is_told() {
    let lab = shop();
    lab.edit_outside(&dev(), environment(&[("x_api_key", "of-dev")]));
    let session = lab.open();
    let place = Place::at_the_end_of(&users());
    let told = session.preview_move(&create(), &place).unwrap();
    assert!(carried(&told).contains(&pair("x_api_key", "x_api_key_2")));
    assert_eq!(told.decided_by_another_environment, [name("x_api_key")]);
    let use_dev = Some(&dev());
    session.switch_environment(use_dev, &Actor::User).unwrap();
    let before = received(&session, &create());
    assert!(before.contains("of-dev"));
    let moved = session.move_in_tree(&create(), &place, &Actor::User);
    let moved = moved.unwrap();
    assert_eq!(moved.told.decided_by_the_environment, [name("x_api_key")]);
    assert_eq!(received(&session, &moved.path), before);
}

#[test]
fn a_name_used_only_inside_an_environment_is_carried_or_told() {
    let lab = shop();
    let values = [("base", "http://{{domain}}/{{x_api_key}}")];
    lab.edit_outside(&dev(), environment(&values));
    lab.edit_outside(&create(), request(r#"{"name":"Create","url":"{{base}}"}"#));
    let session = lab.open();
    let place = Place::at_the_end_of(&users());
    let told = session.preview_move(&create(), &place).unwrap();
    assert_eq!(carried(&told), [pair("domain", "domain")]);
    assert_eq!(told.with_another_value_there, [name("x_api_key")]);
}

#[test]
fn an_unsaved_value_stays_in_its_draft_and_is_told() {
    let lab = shop();
    let session = lab.open();
    let edit = set("x_api_key", "unsaved");
    session.edit_variable(&orders(), edit).unwrap();
    let place = Place::at_the_end_of(&users());
    let moved = session.move_in_tree(&create(), &place, &Actor::User);
    let moved = moved.unwrap();
    assert_eq!(moved.told.with_an_unsaved_value, [name("x_api_key")]);
    assert!(!on_disk(&lab, &users()).0.contains("unsaved"));
    assert!(!on_disk(&lab, &orders()).0.contains("unsaved"));
    let draft = session.document(&orders()).unwrap().summary.draft;
    assert_eq!(draft.unwrap().changes, 1);
}

#[test]
fn a_secret_that_is_not_on_this_computer_is_carried_as_a_label() {
    let lab = shop();
    let old = r#"{"name":"Orders","variables":[{"name":"far","secret":true}]}"#;
    lab.edit_outside(&orders(), collection(old));
    lab.edit_outside(&create(), request(r#"{"url":"http://a.test/{{far}}"}"#));
    let session = lab.open();
    let place = Place::at_the_end_of(&users());
    let moved = session.move_in_tree(&create(), &place, &Actor::User);
    let moved = moved.unwrap();
    let one = &moved.told.carried[0];
    assert!(one.is_secret && one.is_new_there && !one.is_on_this_computer);
    let (there, secrets) = on_disk(&lab, &users());
    assert!(there.contains("far") && secrets.is_empty());
}

#[test]
fn an_open_draft_there_learns_the_new_variables_and_stays_a_draft() {
    let lab = shop();
    let session = lab.open();
    let add = VariableEdit::Add {
        name: name("mine"),
        value: SecretValue::new("1"),
    };
    session.edit_variable(&users(), add).unwrap();
    let place = Place::at_the_end_of(&users());
    let moved = session.move_in_tree(&create(), &place, &Actor::User);
    let moved = moved.unwrap();
    let view = session.document(&users()).unwrap();
    let names: Vec<String> = view.rows.iter().map(|row| row.name.to_string()).collect();
    assert!(names.contains(&"x_api_key_2".to_owned()), "{names:?}");
    let draft = view.summary.draft.unwrap();
    assert_eq!((draft.changes, draft.conflict), (1, None));
    assert!(!on_disk(&lab, &users()).0.contains("mine"));
    session
        .undo_move(&moved.undo.unwrap(), &Actor::User)
        .unwrap();
    let view = session.document(&users()).unwrap();
    assert_eq!(view.rows.len(), 2);
    let draft = view.summary.draft.unwrap();
    assert_eq!((draft.changes, draft.conflict), (1, None));
}

#[test]
fn a_private_value_keeps_its_mark_where_a_harmless_one_says_the_same() {
    let lab = shop();
    for (path, reach) in [(orders(), Reach::Private), (users(), Reach::NothingPrivate)] {
        let value = LocalValue {
            value: "from-a-script".into(),
            reach,
        };
        let changes = LocalChanges {
            set: [(name("x_api_key"), value)].into(),
            ..LocalChanges::default()
        };
        let documents = &lab.workspace.documents;
        documents.change_locals(&path, changes).unwrap();
    }
    let session = lab.open();
    let place = Place::at_the_end_of(&users());
    let moved = session.move_in_tree(&create(), &place, &Actor::User);
    let moved = moved.unwrap();
    assert!(carried(&moved.told).contains(&pair("x_api_key", "x_api_key_2")));
    let locals = lab.workspace.documents.load(&users()).unwrap().locals;
    assert_eq!(locals[&name("x_api_key_2")].reach, Reach::Private);
    assert_eq!(locals[&name("x_api_key")].reach, Reach::NothingPrivate);
}
