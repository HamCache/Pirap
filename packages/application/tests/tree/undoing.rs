use std::sync::Arc;

use pirap_application::ports::StoreError;
use pirap_application::session::{Notice, Place, SessionError, TreeError};
use pirap_application::testing::FakeSender;
use pirap_domain::{Actor, DocPath, Document, SecretSlot, SecretValue, TabMenu};

use crate::lab::{dev, name, slot};
use crate::shop::{
    create, folder, get, list, move_to, new_name, path, received, refund, request, returns,
    send_with, shop, shown, users,
};

fn with_url(url: &str) -> impl FnOnce(&mut Document) {
    move |document| {
        if let Document::Request(request) = document {
            request.url = url.to_owned();
        }
    }
}

#[test]
fn a_move_under_the_next_free_name_keeps_what_was_typed_and_its_undo_brings_the_name_back() {
    let lab = shop();
    let theirs = path("collections/users/list.yaml");
    lab.edit_outside(&theirs, request(r#"{"name":"List"}"#));
    lab.edit_outside(
        &path("collections/users/b.yaml"),
        request(r#"{"name":"list 2"}"#),
    );
    let session = lab.open();
    session.open_tab(TabMenu::Request, &list());
    let typed = with_url("http://typed.test");
    session.edit_document(&list(), typed).unwrap();
    let place = Place::at_the_end_of(&users());
    let refused = session.move_in_tree(&list(), &place, &Actor::User);
    assert_eq!(refused.unwrap_err(), TreeError::NameTaken);

    let free = session.free_name_for_a_move(&list(), &place).unwrap();
    assert_eq!(free.as_str(), "List 3");
    let taken = session.move_in_tree_as(&list(), &new_name("List 2"), &place, &Actor::User);
    assert_eq!(taken.unwrap_err(), TreeError::NameTaken);
    let title = |path: &DocPath| session.request(path).unwrap().name;
    assert_eq!(title(&list()), "List");

    let moved = session.move_in_tree_as(&list(), &free, &place, &Actor::User);
    let moved = moved.unwrap();
    assert_eq!(title(&moved.path), "List 3");
    assert_eq!(
        session.request(&moved.path).unwrap().url,
        "http://typed.test"
    );
    assert_eq!(title(&theirs), "List");

    let undo = moved.undo.unwrap();
    assert_eq!(session.undo_move(&undo, &Actor::User), Ok(list()));
    assert_eq!(title(&list()), "List");
    assert_eq!(session.request(&list()).unwrap().url, "http://typed.test");
}

#[test]
fn an_undo_that_cannot_bring_the_name_back_changes_nothing() {
    let lab = shop();
    let session = lab.open();
    let place = Place::at_the_end_of(&users());
    let free = new_name("List 3");
    let moved = session.move_in_tree_as(&list(), &free, &place, &Actor::User);
    let moved = moved.unwrap();
    let undo = moved.undo.unwrap();
    let error = StoreError::Parse {
        file: "environments/dev.secret".to_owned(),
        line: None,
    };
    let documents = &lab.workspace.documents;
    documents.break_private_values(&dev(), Some(error.clone()));
    session.refresh();
    let before = shown(&session);

    let refused = session.undo_move(&undo, &Actor::User);

    let unread = SessionError::SecretsUnread(error);
    assert_eq!(refused, Err(TreeError::from(unread)));
    assert_eq!(shown(&session), before);
    assert!(lab.on_disk(&moved.path).is_ok());
    assert!(lab.on_disk(&list()).is_err());

    documents.break_private_values(&dev(), None);
    assert_eq!(session.undo_move(&undo, &Actor::User), Ok(list()));
    assert_eq!(session.request(&list()).unwrap().name, "List");
}

#[test]
fn an_undo_whose_old_name_became_a_secret_is_done_and_tells_that_the_name_stays() {
    let lab = shop();
    let session = lab.open();
    let place = Place::at_the_end_of(&users());
    let free = new_name("List 3");
    lab.edit_outside(&list(), request(r#"{"name":"blue-horse-7"}"#));
    session.refresh();
    let moved = session.move_in_tree_as(&list(), &free, &place, &Actor::User);
    let undo = moved.unwrap().undo.unwrap();
    lab.take_notices();

    assert_eq!(session.undo_move(&undo, &Actor::User), Ok(list()));

    assert_eq!(session.request(&list()).unwrap().name, "List 3");
    let trouble = Notice::Trouble(SessionError::NameLooksSecret);
    assert!(lab.take_notices().contains(&trouble));
}

#[test]
fn an_undo_is_refused_while_the_moved_folder_holds_a_newer_request() {
    let lab = shop();
    let session = lab.open();
    let place = Place::at_the_end_of(&users());
    let moved = session.move_in_tree(&returns(), &place, &Actor::User);
    let moved = moved.unwrap();
    let undo = moved.undo.unwrap();
    let new = session.create_request(&moved.path, &new_name("Fresh"), &Actor::User);
    let new = new.unwrap();
    session.open_tab(TabMenu::Request, &new);
    session
        .edit_document(&new, with_url("http://typed.test"))
        .unwrap();
    let refused = session.undo_move(&undo, &Actor::User);
    assert_eq!(refused, Err(TreeError::AddedSince(new.clone())));
    assert_eq!(session.request(&new).unwrap().url, "http://typed.test");
    assert_eq!(
        session.overview().tabs[&TabMenu::Request].tabs,
        std::slice::from_ref(&new)
    );

    session.delete_in_tree(&new, &Actor::User).unwrap();
    assert_eq!(session.undo_move(&undo, &Actor::User), Ok(returns()));
}

#[test]
fn an_undo_is_refused_when_another_request_uses_a_variable_that_came_along() {
    for saves in [true, false] {
        let lab = shop();
        let session = lab.open();
        let place = Place::at_the_end_of(&users());
        let moved = session.move_in_tree(&create(), &place, &Actor::User);
        let undo = moved.unwrap().undo.unwrap();
        let uses = with_url("http://a.test/{{x_api_key_2}}");
        session.edit_document(&get(), uses).unwrap();
        if saves {
            let answers = Default::default();
            let _ = session.save(&get(), &answers, &Actor::User).unwrap();
        }
        let before = received(&session, &get());
        let refused = session.undo_move(&undo, &Actor::User);
        assert_eq!(refused, Err(TreeError::UsedSince(name("x_api_key_2"))));
        assert_eq!(received(&session, &get()), before);
        let again = with_url("http://a.test");
        session.edit_document(&get(), again).unwrap();
        if saves {
            let answers = Default::default();
            let _ = session.save(&get(), &answers, &Actor::User).unwrap();
        }
        assert_eq!(session.undo_move(&undo, &Actor::User), Ok(create()));
    }
}

#[test]
fn a_name_that_was_used_there_before_the_move_does_not_stop_the_undo() {
    let lab = shop();
    lab.edit_outside(&get(), request(r#"{"url":"http://a.test/{{domain}}"}"#));
    let session = lab.open();
    let place = Place::at_the_end_of(&users());
    let moved = session.move_in_tree(&create(), &place, &Actor::User);
    let undo = moved.unwrap().undo.unwrap();
    assert_eq!(session.undo_move(&undo, &Actor::User), Ok(create()));
}

#[test]
fn what_the_move_agreed_to_is_taken_back_with_it() {
    let lab = shop();
    let session = lab.open();
    received(&session, &create());
    let known = || lab.ports.store.known_deliveries(&lab.root).unwrap();
    let before = known();
    let place = Place::at_the_end_of(&users());
    let moved = session.move_in_tree(&create(), &place, &Actor::User);
    assert!(known().len() > before.len());
    let undo = moved.unwrap().undo.unwrap();
    session.undo_move(&undo, &Actor::User).unwrap();
    assert_eq!(known(), before);
    let sender = Arc::new(FakeSender::default());
    assert_eq!(send_with(&session, &sender, &create()), []);
}

#[test]
fn private_values_stay_while_the_last_commit_has_the_document_at_its_old_place() {
    let lab = shop();
    for path in [list(), refund()] {
        lab.put_secret(&path, "kept", "red-horse-8");
    }
    lab.workspace.git.put_in_the_last_commit(list());
    let session = lab.open();
    for path in [list(), refund()] {
        move_to(&session, &path, &Place::at_the_end_of(&users()));
    }
    let documents = &lab.workspace.documents;
    let kept = documents.kept_secrets(&list()).unwrap();
    assert_eq!(kept[&slot("kept")].expose(), "red-horse-8");
    assert_eq!(documents.kept_secrets(&refund()), None);

    lab.workspace.git.put_in_the_last_commit(create());
    lab.put_secret(&create(), "kept", "red-horse-8");
    session.refresh();
    session.delete_in_tree(&create(), &Actor::User).unwrap();
    assert_eq!(documents.kept_secrets(&create()), None);
}

#[test]
fn an_item_moves_into_a_folder_that_has_only_its_private_values() {
    let lab = shop();
    let bare = path("collections/users/bare/folder.yaml");
    lab.edit_outside(
        &path("collections/users/bare/one.yaml"),
        request(r#"{"url":"http://a.test"}"#),
    );
    lab.edit_outside(&bare, folder("{}"));
    lab.put_secret(&bare, "left", "red-horse-8");
    let token = SecretSlot::parse("variables/left").unwrap();
    let values = pirap_domain::SecretMap::from([(token, SecretValue::new("red-horse-8"))]);
    lab.workspace.documents.leave_only_private_values(&bare);
    let session = lab.open();
    let place = Place::at_the_end_of(&bare);
    let moved = session.move_in_tree(&list(), &place, &Actor::User);
    let undo = moved.unwrap().undo.unwrap();
    assert_eq!(lab.on_disk(&bare).unwrap().1, values);
    session.undo_move(&undo, &Actor::User).unwrap();
    assert!(lab.on_disk(&bare).is_err());
    let documents = &lab.workspace.documents;
    assert_eq!(documents.kept_secrets(&bare), Some(values));
    assert!(shown(&session).contains(&"  GET List".to_owned()));
}
