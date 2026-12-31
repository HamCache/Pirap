use pirap_application::ports::StoreError;
use pirap_application::session::{NewName, Place, SessionError, TreeError};
use pirap_domain::{Actor, DocPath, Document, Event, NameError, SecretSlot};

use crate::lab::{Lab, dev};
use crate::shop::{
    SECRET, create, list, move_to, new_name, orders, path, received, refund, request, returns,
    shop, shown, users,
};

fn title(lab: &Lab, path: &DocPath) -> String {
    lab.on_disk(path).unwrap().0.title(path).to_owned()
}

#[test]
fn a_new_item_is_written_to_its_place_and_recorded() {
    let lab = shop();
    let session = lab.open();
    let actor = Actor::User;
    let pay = session
        .create_collection(&new_name("Pay / Cards"), &actor)
        .unwrap();
    assert_eq!(pay, path("collections/Pay - Cards/collection.yaml"));
    let folder = session
        .create_folder(&pay, &new_name("New"), &actor)
        .unwrap();
    let request = session.create_request(&folder, &new_name("Add"), &actor);
    let request = request.unwrap();
    assert_eq!(request, path("collections/Pay - Cards/New/Add.yaml"));
    assert_eq!(title(&lab, &request), "Add");
    assert!(shown(&session).ends_with(&[
        "# Pay / Cards".to_owned(),
        "  / New".to_owned(),
        "    GET Add".to_owned(),
        "# Users".to_owned(),
        "  GET Get".to_owned()
    ]));
    let saved = lab.events().into_iter().map(|(_, event)| match event {
        Event::Saved { document, .. } => document,
        other => panic!("{other:?}"),
    });
    assert_eq!(saved.collect::<Vec<_>>(), [pay, folder, request]);
}

#[test]
fn a_name_that_is_taken_beside_it_is_refused_whatever_its_case() {
    let lab = shop();
    let session = lab.open();
    let actor = Actor::User;
    let taken = |result: Result<DocPath, TreeError>| result == Err(TreeError::NameTaken);
    let name = new_name("CREATE");
    assert!(taken(session.create_request(&orders(), &name, &actor)));
    assert!(taken(session.create_collection(&new_name("users"), &actor)));
    let name = new_name("returns");
    assert!(taken(session.create_folder(&orders(), &name, &actor)));
    let renamed = session.rename_in_tree(&list(), &new_name("create"), &actor);
    assert_eq!(renamed, Err(TreeError::NameTaken));
    let copied = session.duplicate_in_tree(&list(), &new_name("Create"), None, &actor);
    assert_eq!(copied.unwrap_err(), TreeError::NameTaken);
    assert!(lab.events().is_empty());

    let request = session.create_request(&orders(), &new_name("returns"), &actor);
    assert_eq!(request.unwrap(), path("collections/orders/returns.yaml"));
}

#[test]
fn a_file_name_that_is_taken_gets_a_number_and_a_reserved_one_is_passed_over() {
    let lab = shop();
    let session = lab.open();
    let actor = Actor::User;
    let name = new_name("Make");
    session.rename_in_tree(&create(), &name, &actor).unwrap();
    assert_eq!(title(&lab, &create()), "Make");
    let new = session.create_request(&orders(), &new_name("Create"), &actor);
    assert_eq!(new.unwrap(), path("collections/orders/Create-2.yaml"));
    let new = session.create_request(&orders(), &new_name("Folder"), &actor);
    assert_eq!(new.unwrap(), path("collections/orders/Folder-2.yaml"));

    for name in ["", " . "] {
        assert!(NewName::parse(name).is_err(), "{name:?}");
    }
    assert_eq!(NewName::parse(" "), Err(NameError::Empty));
}

#[test]
fn a_request_and_a_folder_are_never_outside_a_collection() {
    let session = shop().open();
    let actor = Actor::User;
    let name = new_name("New");
    let not_in_the_tree = |path: DocPath| Err(TreeError::NotInTheTree(path));
    assert_eq!(
        session.create_folder(&dev(), &name, &actor),
        not_in_the_tree(dev())
    );
    let flow = path("flows/checkout/pay.yaml");
    assert_eq!(
        session.create_request(&flow, &name, &actor),
        not_in_the_tree(flow)
    );
    assert_eq!(
        session.create_request(&create(), &name, &actor),
        Err(TreeError::OutsideACollection)
    );
    let gone = path("collections/gone/collection.yaml");
    assert_eq!(
        session.create_request(&gone, &name, &actor),
        Err(SessionError::NotOpen(gone).into())
    );
}

#[test]
fn a_new_name_changes_the_yaml_and_the_draft_but_not_the_file_name() {
    let lab = shop();
    let session = lab.open();
    let edit = |document: &mut Document| {
        if let Document::Request(request) = document {
            request.method = "PUT".to_owned();
        }
    };
    session.edit_document(&create(), edit).unwrap();
    let actor = Actor::User;
    let rename = |path: &DocPath, name| session.rename_in_tree(path, &new_name(name), &actor);
    rename(&create(), "Make").unwrap();
    assert_eq!(title(&lab, &create()), "Make");
    assert!(shown(&session).contains(&"  PUT Make".to_owned()));
    let view = session.document(&create()).unwrap();
    assert_eq!(view.summary.draft.unwrap().conflict, None);
    rename(&create(), "MAKE").unwrap();
    rename(&returns(), "Sent back").unwrap();
    rename(&users(), "People").unwrap();
    assert!(shown(&session).contains(&"# People".to_owned()));
    let text = serde_json::to_string(&lab.on_disk(&create()).unwrap().0).unwrap();
    assert!(text.contains("POST"), "the draft was not saved: {text}");
}

#[test]
fn a_folder_without_a_file_gets_one_when_it_is_named() {
    let deep = path("collections/pay/cards/add.yaml");
    let lab = Lab::new([(deep, request("{}"))]);
    let session = lab.open();
    let folder = path("collections/pay/cards/folder.yaml");
    let name = new_name("Cards");
    session
        .rename_in_tree(&folder, &name, &Actor::User)
        .unwrap();
    assert_eq!(title(&lab, &folder), "Cards");
    assert_eq!(shown(&session), ["# pay", "  / Cards", "    GET add"]);
}

#[test]
fn a_file_that_another_tool_changed_is_never_written_over() {
    let lab = shop();
    let session = lab.open();
    let theirs = request(r#"{"name":"Theirs"}"#);
    let documents = lab.workspace.documents.clone();
    documents.edit_outside(create(), theirs.clone());
    let actor = Actor::User;
    let is_conflict = |error: TreeError| {
        let TreeError::Session(SessionError::Store(StoreError::Conflict { path, .. })) = error
        else {
            return false;
        };
        path == create()
    };
    let renamed = session.rename_in_tree(&create(), &new_name("Mine"), &actor);
    assert!(is_conflict(renamed.unwrap_err()));

    documents.edit_outside(create(), request(r#"{"name":"Later"}"#));
    let place = Place::at_the_end_of(&users());
    let moved = session.move_in_tree(&create(), &place, &actor);
    assert!(is_conflict(moved.unwrap_err()));
    assert!(shown(&session).contains(&"  GET Later".to_owned()));

    documents.edit_outside(create(), theirs.clone());
    let deleted = session.delete_in_tree(&create(), &actor);
    assert!(is_conflict(deleted.unwrap_err()));
    assert_eq!(lab.on_disk(&create()).unwrap().0, theirs);
    assert!(lab.events().is_empty());
}

#[test]
fn a_full_disk_leaves_everything_as_it_was() {
    let lab = shop();
    let session = lab.open();
    let before = shown(&session);
    let actor = Actor::User;
    let full = || lab.workspace.documents.fail_next(StoreError::DiskFull);
    let expected = TreeError::from(StoreError::DiskFull);
    full();
    let place = Place::at_the_end_of(&users());
    let moved = session.move_in_tree(&returns(), &place, &actor);
    assert_eq!(moved.unwrap_err(), expected);
    full();
    let copied = session.duplicate_in_tree(&returns(), &new_name("Copy"), None, &actor);
    assert_eq!(copied.unwrap_err(), expected);
    full();
    assert_eq!(
        session.delete_in_tree(&orders(), &actor),
        Err(expected.clone())
    );
    full();
    let created = session.create_collection(&new_name("Pay"), &actor);
    assert_eq!(created, Err(expected));
    assert_eq!(shown(&session), before);
    assert!(lab.events().is_empty());
}

#[test]
fn a_copy_stands_after_the_original_with_the_same_values() {
    let lab = shop();
    let session = lab.open();
    let actor = Actor::User;
    let slot = SecretSlot::parse("proxy/password").unwrap();
    let edit = |document: &mut Document| {
        *document = request(
            r#"{"name":"List","url":"http://a.test/list","settings":{"proxy":{"custom":
                {"url":"http://p.test","password":"red-horse-8"}}}}"#,
        );
    };
    session.edit_document(&list(), edit).unwrap();
    let answers = pirap_application::save_guard::Answers::default();
    let _ = session.save(&list(), &answers, &actor).unwrap();
    assert_eq!(lab.on_disk(&list()).unwrap().1.len(), 1);

    let copy = session.duplicate_in_tree(&list(), &new_name("List 2"), None, &actor);
    let copy = copy.unwrap().path;
    assert_eq!(copy, path("collections/orders/List 2.yaml"));
    assert_eq!(
        shown(&session)[3..6],
        ["  GET List", "  GET List 2", "  POST Create"]
    );
    let (document, secrets) = lab.on_disk(&copy).unwrap();
    assert_eq!(secrets[&slot].expose(), "red-horse-8");
    assert!(!format!("{document:?}{}", lab.history_text()).contains("red-horse-8"));
}

#[test]
fn a_copy_of_what_has_no_remembered_place_gets_none() {
    let lab = shop();
    let session = lab.open();
    let before = lab.on_disk(&orders()).unwrap();
    let copy = session.duplicate_in_tree(&create(), &new_name("Make"), None, &Actor::User);
    assert_eq!(
        received(&session, &copy.unwrap().path),
        received(&session, &create())
    );
    assert_eq!(lab.on_disk(&orders()).unwrap(), before);
}

#[test]
fn a_copy_of_a_folder_and_of_a_collection_takes_everything_inside() {
    let lab = shop();
    let session = lab.open();
    let actor = Actor::User;
    let place = Place::at_the_end_of(&users());
    let copy = session.duplicate_in_tree(&returns(), &new_name("Back"), Some(&place), &actor);
    assert_eq!(
        copy.unwrap().path,
        path("collections/users/Back/folder.yaml")
    );
    assert!(lab.on_disk(&refund()).is_ok());
    assert!(
        lab.on_disk(&path("collections/users/Back/refund.yaml"))
            .is_ok()
    );

    let copy = session.duplicate_in_tree(&orders(), &new_name("Orders 2"), None, &actor);
    let copy = copy.unwrap().path;
    let create_2 = path("collections/Orders 2/create.yaml");
    assert_eq!(received(&session, &create_2), received(&session, &create()));
    assert_eq!(lab.on_disk(&copy).unwrap().1.len(), 1);
    assert!(!lab.history_text().contains(SECRET));
    let returns_2 = path("collections/Orders 2/returns/folder.yaml");
    let moved = move_to(&session, &returns_2, &Place::at_the_end_of(&copy));
    assert_eq!(moved, returns_2);
}
