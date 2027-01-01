use pirap_application::ports::StoreError;
use pirap_application::session::{Place, SessionError, Step, TreeError, WorkspaceSession};
use pirap_domain::{Actor, DocPath, Document, Event};

use crate::lab::Lab;
use crate::shop::{
    collection, create, folder, get, list, move_to, new_name, orders, path, refund, request,
    returns, shop, shown, users,
};

fn order(lab: &Lab, path: &DocPath) -> Vec<String> {
    match lab.on_disk(path).unwrap().0 {
        Document::Workspace(workspace) => workspace.order,
        Document::Collection(group) | Document::Folder(group) => group.order,
        other => panic!("{other:?} has no order"),
    }
}

fn step(session: &WorkspaceSession, item: &DocPath, step: Step) -> DocPath {
    session.step_in_tree(item, step, &Actor::User).unwrap().path
}

#[test]
fn a_drop_and_the_keys_write_the_same_order() {
    let (dropped, stepped) = (shop(), shop());
    let session = dropped.open();
    move_to(&session, &create(), &Place::before(&list()));
    assert_eq!(
        order(&dropped, &orders()),
        ["returns", "create.yaml", "list.yaml"]
    );
    let session = stepped.open();
    step(&session, &create(), Step::Up);
    assert_eq!(order(&stepped, &orders()), order(&dropped, &orders()));
    step(&session, &create(), Step::Down);
    assert_eq!(
        order(&stepped, &orders()),
        ["returns", "list.yaml", "create.yaml"]
    );
    step(&session, &returns(), Step::Down);
    assert_eq!(
        order(&stepped, &orders()),
        ["list.yaml", "returns", "create.yaml"]
    );
    let events = stepped.events().len();
    step(&session, &create(), Step::Down);
    step(&session, &list(), Step::Up);
    move_to(&session, &list(), &Place::before(&list()));
    move_to(&session, &list(), &Place::before(&returns()));
    assert_eq!(stepped.events().len(), events, "nothing changed");
}

#[test]
fn collections_keep_their_order_in_the_workspace() {
    let lab = shop();
    let session = lab.open();
    step(&session, &users(), Step::Up);
    assert_eq!(order(&lab, &DocPath::workspace()), ["users", "orders"]);
    assert_eq!(shown(&session)[0], "# Users");
    session.close().unwrap();
    drop(session);
    assert_eq!(shown(&lab.open())[0], "# Users");
}

#[test]
fn an_item_moves_to_a_place_in_another_folder_and_leaves_its_old_list() {
    let lab = shop();
    let session = lab.open();
    let moved = move_to(&session, &list(), &Place::before(&refund()));
    assert_eq!(moved, path("collections/orders/returns/list.yaml"));
    assert_eq!(order(&lab, &orders()), ["returns"]);
    assert_eq!(order(&lab, &returns()), ["list.yaml", "refund.yaml"]);
    assert!(lab.on_disk(&list()).is_err());

    let moved = move_to(&session, &returns(), &Place::at_the_end_of(&users()));
    assert_eq!(moved, path("collections/users/returns/folder.yaml"));
    assert_eq!(order(&lab, &users()), ["get.yaml", "returns"]);
    assert_eq!(
        shown(&session),
        [
            "# Orders",
            "  POST Create",
            "# Users",
            "  GET Get",
            "  / Returns",
            "    GET List",
            "    POST refund"
        ]
    );
}

#[test]
fn a_place_that_makes_no_sense_is_refused() {
    let lab = shop();
    let session = lab.open();
    let refused = |item: &DocPath, place: Place| {
        let error = session.move_in_tree(item, &place, &Actor::User);
        let error = error.unwrap_err();
        assert_eq!(session.preview_move(item, &place), Err(error.clone()));
        error
    };
    let nowhere = Place {
        into: None,
        before: None,
    };
    let end = Place::at_the_end_of;
    assert_eq!(refused(&returns(), end(&returns())), TreeError::IntoItself);
    assert_eq!(refused(&create(), nowhere), TreeError::OutsideACollection);
    assert_eq!(
        refused(&create(), end(&list())),
        TreeError::OutsideACollection
    );
    assert_eq!(
        refused(&orders(), end(&users())),
        TreeError::CollectionInsideAnother
    );
    let flow = path("flows/pay/flow.yaml");
    assert_eq!(
        refused(&create(), end(&flow)),
        TreeError::NotInTheTree(flow.clone())
    );
    let elsewhere = Place {
        into: Some(users()),
        before: Some(list()),
    };
    assert_eq!(
        refused(&create(), elsewhere),
        SessionError::NotOpen(list()).into()
    );
    assert!(lab.events().is_empty());
}

#[test]
fn a_name_that_is_taken_there_is_refused_and_a_file_name_gets_a_number() {
    let lab = shop();
    let there = path("collections/users/CREATE.yaml");
    lab.edit_outside(&there, request(r#"{"name":"Create"}"#));
    let session = lab.open();
    let place = Place::at_the_end_of(&users());
    let refused = session.move_in_tree(&create(), &place, &Actor::User);
    assert_eq!(refused.unwrap_err(), TreeError::NameTaken);

    let name = new_name("Other");
    session.rename_in_tree(&there, &name, &Actor::User).unwrap();
    let moved = move_to(&session, &create(), &place);
    assert_eq!(moved, path("collections/users/create-2.yaml"));

    lab.edit_outside(
        &path("collections/users/refund.yaml"),
        request(r#"{"name":"Money back"}"#),
    );
    let moved = move_to(&session, &refund(), &place);
    assert_eq!(moved, path("collections/users/refund-2.yaml"));
    let (document, _) = lab.on_disk(&moved).unwrap();
    assert_eq!(document.title(&moved), "refund", "it keeps the name shown");
}

#[test]
fn a_drop_beside_an_open_draft_of_the_collection_changes_only_the_order() {
    let lab = shop();
    let session = lab.open();
    let (before, _) = lab.on_disk(&orders()).unwrap();
    let edit = |document: &mut Document| {
        if let Document::Collection(group) = document {
            group.name = "Unsaved".to_owned();
        }
    };
    session.edit_document(&orders(), edit).unwrap();
    step(&session, &create(), Step::Up);
    let (Document::Collection(before), (Document::Collection(after), _)) =
        (before, lab.on_disk(&orders()).unwrap())
    else {
        panic!("a collection is read");
    };
    assert_ne!(before.order, after.order);
    let order = before.order.clone();
    assert_eq!(pirap_domain::Group { order, ..after }, before);
    let draft = session.document(&orders()).unwrap().summary.draft.unwrap();
    assert_eq!((draft.changes, draft.conflict), (1, None));
}

#[test]
fn a_folder_without_a_file_gets_one_for_its_order() {
    let lab = Lab::new([
        (path("collections/pay/a.yaml"), request("{}")),
        (path("collections/pay/b.yaml"), request("{}")),
    ]);
    let session = lab.open();
    let moved = session
        .step_in_tree(&path("collections/pay/b.yaml"), Step::Up, &Actor::User)
        .unwrap();
    let pay = path("collections/pay/collection.yaml");
    assert_eq!(order(&lab, &pay), ["b.yaml", "a.yaml"]);
    session
        .undo_move(&moved.undo.unwrap(), &Actor::User)
        .unwrap();
    assert!(lab.on_disk(&pay).is_err());
    assert_eq!(shown(&session), ["# pay", "  GET a", "  GET b"]);
}

#[test]
fn an_undo_brings_every_file_back() {
    let lab = shop();
    let session = lab.open();
    let all = [
        orders(),
        create(),
        list(),
        returns(),
        refund(),
        users(),
        get(),
    ];
    let files = || all.clone().map(|path| lab.on_disk(&path).ok());
    let before = (files(), shown(&session));
    for (item, place) in [
        (create(), Place::at_the_end_of(&users())),
        (returns(), Place::before(&get())),
        (list(), Place::before(&returns())),
    ] {
        let moved = session.move_in_tree(&item, &place, &Actor::User).unwrap();
        assert_ne!(files(), before.0);
        let undo = moved.undo.unwrap();
        assert_eq!(session.undo_move(&undo, &Actor::User), Ok(item));
        assert_eq!((files(), shown(&session)), before);
        let again = session.undo_move(&undo, &Actor::User).unwrap_err();
        assert!(matches!(
            again,
            TreeError::Session(SessionError::Store(StoreError::Conflict { .. }))
        ));
    }
    assert_eq!(lab.events().len() % 2, 0);
}

#[test]
fn an_undo_after_another_change_or_on_another_branch_is_refused() {
    let lab = shop();
    let session = lab.open();
    let place = Place::at_the_end_of(&users());
    let moved = session.move_in_tree(&list(), &place, &Actor::User).unwrap();
    let undo = moved.undo.unwrap();
    let theirs = request(r#"{"name":"Theirs"}"#);
    lab.edit_outside(&moved.path, theirs.clone());
    assert!(session.undo_move(&undo, &Actor::User).is_err());
    assert_eq!(lab.on_disk(&moved.path).unwrap().0, theirs);
    assert!(lab.on_disk(&list()).is_err());

    let moved = session.step_in_tree(&create(), Step::Up, &Actor::User);
    let undo = moved.unwrap().undo.unwrap();
    lab.switch_git_to("other");
    let refused = session.undo_move(&undo, &Actor::User);
    assert_eq!(refused, Err(SessionError::BranchMoved.into()));
}

#[test]
fn a_move_and_a_new_order_are_in_the_history() {
    let lab = shop();
    let session = lab.open();
    step(&session, &create(), Step::Up);
    move_to(&session, &refund(), &Place::at_the_end_of(&users()));
    let told: Vec<String> = lab
        .events()
        .into_iter()
        .map(|(_, event)| match event {
            Event::Saved { document, changes } => {
                let changes = changes.iter().map(|change| {
                    let text =
                        |side: &Option<_>| side.clone().map_or(String::new(), |t| format!("{t}"));
                    let (from, to) = (text(&change.from), text(&change.to));
                    format!("{}: {from} > {to}", change.field)
                });
                format!("{document} {}", changes.collect::<Vec<_>>().join(", "))
            }
            other => format!("{other:?}"),
        })
        .collect();
    assert_eq!(
        told,
        [
            "collections/orders/create.yaml order: 3 > 2",
            "collections/users/refund.yaml \
             place: collections/orders/returns/refund.yaml > collections/users/refund.yaml"
        ]
    );
}

#[test]
fn what_is_inherited_is_told_before_the_move() {
    let lab = shop();
    let with_auth = r#"{"auth":{"type":"none"},"scripts":{"before_request":"a()"}}"#;
    lab.edit_outside(&users(), collection(with_auth));
    let computed = r#"{"scripts":{"before_request":"pm.variables.get(a + b)"}}"#;
    lab.edit_outside(&refund(), request(computed));
    lab.edit_outside(
        &returns(),
        folder(r#"{"scripts":{"after_response":"b()"}}"#),
    );
    let session = lab.open();
    let place = Place::at_the_end_of(&users());
    let told = session.preview_move(&refund(), &place).unwrap();
    let auth = told.auth.unwrap();
    assert_eq!((auth.from, auth.to), (None, Some(users())));
    assert_eq!(told.scripts_that_stop, [returns()]);
    assert_eq!(told.scripts_that_start, [users()]);
    assert_eq!(told.scripts_with_computed_names, [refund()]);

    let own_auth = session.preview_move(&create(), &place).unwrap();
    assert_eq!(own_auth.auth, None);
    let of_the_folder = session.preview_move(&returns(), &place).unwrap();
    assert_eq!(of_the_folder.scripts_that_stop, []);
    assert!(lab.events().is_empty());
}
