use pirap_application::save_guard::Answers;
use pirap_application::session::{EditPlace, Landed, Notice, Place, SessionError};
use pirap_application::session::{SaveOutcome, WorkspaceSession};
use pirap_domain::{Actor, DocPath, Document};

use crate::lab::Lab;
use crate::shop::{
    create, folder, get, move_to, new_name, orders, path, refund, request, returns, shop, users,
};

fn place_of(session: &WorkspaceSession, path: &DocPath) -> EditPlace {
    session.document(path).unwrap().place
}

fn type_url(
    session: &WorkspaceSession,
    place: &EditPlace,
    url: &str,
) -> Result<Landed, SessionError> {
    session.edit_document_at(place, |document| {
        if let Document::Request(request) = document {
            url.clone_into(&mut request.url);
        }
    })
}

fn url_of(session: &WorkspaceSession, path: &DocPath) -> String {
    session.request(path).unwrap().url
}

fn save_first(session: &WorkspaceSession, new: &DocPath) -> DocPath {
    let (name, answers) = (new_name("First"), Answers::default());
    let saved = session.save_new_request(new, &orders(), &name, &answers, &Actor::User);
    let (outcome, target) = saved.unwrap();
    assert!(matches!(outcome, SaveOutcome::Saved { .. }));
    target.unwrap()
}

#[test]
fn a_letter_typed_after_the_first_save_lands_in_the_saved_request() {
    let lab = shop();
    let session = lab.open();
    let new = session.start_request();
    let place = place_of(&session, &new);
    type_url(&session, &place, "http://a.test/n").unwrap();
    let saved = save_first(&session, &new);
    lab.take_notices();
    let landed = type_url(&session, &place, "http://a.test/ne").unwrap();
    assert_eq!(landed, Landed::OnTheShownBranch);
    assert_eq!(url_of(&session, &saved), "http://a.test/ne");
    assert_eq!(session.request_at(&place).unwrap().url, "http://a.test/ne");
    assert!(session.request(&new).is_none());
    assert_eq!(lab.take_notices(), [Notice::DraftChanged(saved)]);
}

#[test]
fn a_letter_typed_after_a_move_lands_in_the_moved_request() {
    let lab = shop();
    let session = lab.open();
    let place = place_of(&session, &refund());
    move_to(&session, &returns(), &Place::at_the_end_of(&users()));
    type_url(&session, &place, "http://a.test/moved").unwrap();
    let there = path("collections/users/returns/refund.yaml");
    assert_eq!(url_of(&session, &there), "http://a.test/moved");

    let back = path("collections/users/returns/folder.yaml");
    move_to(&session, &back, &Place::at_the_end_of(&orders()));
    type_url(&session, &place, "http://a.test/back").unwrap();
    assert_eq!(url_of(&session, &refund()), "http://a.test/back");
}

#[test]
fn a_letter_typed_after_a_move_that_changed_names_is_refused() {
    let lab = shop();
    let session = lab.open();
    let place = place_of(&session, &create());
    move_to(&session, &create(), &Place::at_the_end_of(&users()));
    let late = type_url(&session, &place, "{{host}}/late");
    assert_eq!(late, Err(SessionError::NotOpen(create())));
}

#[test]
fn a_letter_for_a_new_request_with_the_name_of_a_saved_one_stays_out_of_the_saved_one() {
    let lab = shop();
    let session = lab.open();
    let first = session.start_request();
    let saved = save_first(&session, &first);
    let second = session.start_request();
    assert_eq!(second, first);
    let place = place_of(&session, &second);
    session.discard_draft(&second, &Actor::User).unwrap();
    let late = type_url(&session, &place, "http://a.test/second");
    assert_eq!(late, Err(SessionError::NotOpen(second)));
    assert_ne!(url_of(&session, &saved), "http://a.test/second");
}

#[test]
fn a_letter_for_a_deleted_request_stays_out_of_the_one_that_was_there_before() {
    let lab = shop();
    let session = lab.open();
    let moved = move_to(&session, &get(), &Place::at_the_end_of(&orders()));
    let json = r#"{"name":"Another","url":"http://a.test/another"}"#;
    lab.edit_outside(&get(), request(json));
    let place = place_of(&session, &get());
    session.delete_in_tree(&get(), &Actor::User).unwrap();
    let late = type_url(&session, &place, "http://a.test/late");
    assert_eq!(late, Err(SessionError::NotOpen(get())));
    assert_ne!(url_of(&session, &moved), "http://a.test/late");
}

#[test]
fn a_letter_for_a_moved_request_stays_out_of_the_one_that_took_its_new_place() {
    let lab = shop();
    let session = lab.open();
    let place = place_of(&session, &get());
    let moved = move_to(&session, &get(), &Place::at_the_end_of(&orders()));
    session.delete_in_tree(&moved, &Actor::User).unwrap();
    let json = r#"{"name":"Another","url":"http://a.test/another"}"#;
    lab.edit_outside(&moved, request(json));
    let late = type_url(&session, &place, "http://a.test/late");
    assert_eq!(late, Err(SessionError::NotOpen(get())));
    assert_eq!(url_of(&session, &moved), "http://a.test/another");
}

#[test]
fn a_letter_follows_a_first_save_and_the_move_after_it() {
    let lab = shop();
    let session = lab.open();
    let new = session.start_request();
    let place = place_of(&session, &new);
    type_url(&session, &place, "http://a.test/n").unwrap();
    let saved = save_first(&session, &new);
    let moved = move_to(&session, &saved, &Place::at_the_end_of(&returns()));
    type_url(&session, &place, "http://a.test/ne").unwrap();
    assert_eq!(url_of(&session, &moved), "http://a.test/ne");
}

#[test]
fn a_letter_for_a_saved_request_stays_out_of_the_next_new_one() {
    let lab = shop();
    let session = lab.open();
    let first = session.start_request();
    let place = place_of(&session, &first);
    let saved = save_first(&session, &first);
    let second = session.start_request();
    assert_eq!(second, first);
    assert_ne!(place_of(&session, &second), place);
    type_url(&session, &place, "http://a.test/first").unwrap();
    assert_eq!(url_of(&session, &saved), "http://a.test/first");
    assert_eq!(url_of(&session, &second), "");
}

#[test]
fn the_window_hears_of_each_move_once_and_not_of_a_first_save() {
    let lab = shop();
    let session = lab.open();
    let new = session.start_request();
    let saved = save_first(&session, &new);
    assert!(!session.has_moves_to_tell());
    let moved = move_to(&session, &saved, &Place::at_the_end_of(&returns()));
    assert!(session.has_moves_to_tell());
    let told = session.take_the_moves();
    let targets: Vec<_> = told.iter().map(|one| one.target_of(&saved)).collect();
    assert_eq!(targets, [Some(moved)]);
    assert!(!session.has_moves_to_tell());
    assert!(session.take_the_moves().is_empty());
}

fn others(below: &str) -> DocPath {
    path(&format!("collections/users/returns/{below}"))
}

fn shop_with_two_folders_of_one_file_name() -> Lab {
    let lab = shop();
    let documents = &lab.workspace.documents;
    documents.edit_outside(others("folder.yaml"), folder(r#"{"name":"Others"}"#));
    let json = r#"{"name":"Other refund","url":"http://a.test/other"}"#;
    documents.edit_outside(others("refund.yaml"), request(json));
    lab
}

#[test]
fn a_followed_place_stays_with_its_folder_where_another_one_was_before() {
    for is_deleted in [false, true] {
        let lab = shop_with_two_folders_of_one_file_name();
        let session = lab.open();
        let place = place_of(&session, &others("refund.yaml"));
        let first = if is_deleted {
            session.delete_in_tree(&returns(), &Actor::User).unwrap();
            None
        } else {
            let there = Place::at_the_end_of(&users());
            Some(move_to(&session, &returns(), &there))
        };
        let place = place.after_the_moves_of(&session).unwrap();
        let moved = move_to(
            &session,
            &others("folder.yaml"),
            &Place::at_the_end_of(&orders()),
        );
        assert_eq!(moved, returns());
        let place = place.after_the_moves_of(&session).unwrap();
        assert_eq!(*place.path(), refund());
        type_url(&session, &place, "http://a.test/typed").unwrap();
        assert_eq!(url_of(&session, &refund()), "http://a.test/typed");
        if let Some(first) = first {
            let inside = refund().moved_with(&returns(), &first).unwrap();
            assert_eq!(url_of(&session, &inside), "http://a.test/refund");
        }
    }
}

#[test]
fn a_place_of_an_earlier_visit_follows_the_moves_of_this_one() {
    let lab = shop();
    let to_users = |session: &WorkspaceSession| {
        move_to(session, &returns(), &Place::at_the_end_of(&users()));
    };
    let session = lab.open();
    to_users(&session);
    let back = Place::at_the_end_of(&orders());
    move_to(&session, &others("folder.yaml"), &back);
    let place = place_of(&session, &refund());
    drop(session);
    let session = lab.open();
    to_users(&session);
    type_url(&session, &place, "http://a.test/typed").unwrap();
    let there = url_of(&session, &others("refund.yaml"));
    assert_eq!(there, "http://a.test/typed");
}
