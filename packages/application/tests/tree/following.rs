use pirap_application::session::{Notice, Place};
use pirap_domain::{Actor, DocPath, Document, SecretSlot, SecretValue, TabMenu};

use crate::lab::{dev, name, set, slot};
use crate::shop::{
    SECRET, collection, create, get, list, move_to, orders, path, received, refund, request,
    returns, shop, users,
};

fn put_a_url(document: &mut Document) {
    if let Document::Request(request) = document {
        request.url = "http://b.test/{{x_api_key}}".to_owned();
    }
}

fn there(name: &str) -> DocPath {
    path(&format!("collections/users/{name}"))
}

#[test]
fn open_tabs_drafts_and_open_folders_follow_a_moved_folder() {
    let lab = shop();
    let session = lab.open();
    for path in [create(), refund(), get()] {
        session.open_tab(TabMenu::Request, &path);
    }
    session.open_tab(TabMenu::Request, &refund());
    session.set_folder_open(&returns(), true);
    session.edit_document(&refund(), put_a_url).unwrap();
    session.flush().unwrap();
    lab.take_notices();
    move_to(&session, &returns(), &Place::at_the_end_of(&users()));
    let new = there("returns/refund.yaml");
    let tabs = session.overview().tabs[&TabMenu::Request].clone();
    assert_eq!(tabs.tabs, [create(), new.clone(), get()]);
    assert_eq!(tabs.active, Some(new.clone()));
    let tree = session.tree();
    let open = tree.iter().find(|item| item.is_open).unwrap();
    assert_eq!(open.path, there("returns/folder.yaml"));
    assert_eq!(lab.draft_on_disk("main", &refund()), None);
    let (draft, _) = lab.draft_on_disk("main", &new).unwrap();
    assert!(draft.contains("http://b.test/{{x_api_key_2}}"), "{draft}");
    let draft = session.document(&new).unwrap().summary.draft.unwrap();
    assert_eq!((draft.changes, draft.conflict), (1, None));
    let notices = lab.take_notices();
    assert!(notices.contains(&Notice::TabsChanged));
    assert!(notices.contains(&Notice::DraftChanged(new.clone())));

    session.close().unwrap();
    drop(session);
    let session = lab.open();
    assert_eq!(
        session.request(&new).unwrap().url,
        "http://b.test/{{x_api_key_2}}"
    );
}

#[test]
fn an_undo_brings_the_draft_and_its_names_back() {
    let lab = shop();
    let session = lab.open();
    session.edit_document(&refund(), put_a_url).unwrap();
    let place = Place::at_the_end_of(&users());
    let moved = session.move_in_tree(&refund(), &place, &Actor::User);
    let undo = moved.unwrap().undo.unwrap();
    session.undo_move(&undo, &Actor::User).unwrap();
    let request = session.request(&refund()).unwrap();
    assert_eq!(request.url, "http://b.test/{{x_api_key}}");
    let draft = session.document(&refund()).unwrap().summary.draft.unwrap();
    assert_eq!(draft.conflict, None);
    assert!(lab.draft_on_disk("main", &refund()).is_some());
    assert_eq!(lab.draft_on_disk("main", &there("refund.yaml")), None);
}

#[test]
fn a_draft_is_never_lost_when_its_new_file_cannot_be_written() {
    use pirap_application::ports::StoreError;
    let lab = shop();
    let session = lab.open();
    session.edit_document(&refund(), put_a_url).unwrap();
    session.flush().unwrap();
    let documents = &lab.workspace.documents;
    documents.refuse_new_drafts(Some(StoreError::DiskFull));
    let moved = move_to(&session, &refund(), &Place::at_the_end_of(&users()));
    assert!(lab.draft_on_disk("main", &refund()).is_some());
    documents.refuse_new_drafts(None);
    session.flush().unwrap();
    assert!(lab.draft_on_disk("main", &moved).is_some());
}

#[test]
fn a_draft_that_was_in_conflict_stays_in_conflict() {
    let lab = shop();
    let session = lab.open();
    session.edit_document(&list(), put_a_url).unwrap();
    lab.edit_outside(&list(), request(r#"{"name":"List","method":"PUT"}"#));
    let is_in_conflict = |path: &DocPath| {
        let summary = session.document(path).unwrap().summary;
        summary.draft.unwrap().conflict.is_some()
    };
    assert!(is_in_conflict(&list()));
    let moved = move_to(&session, &list(), &Place::at_the_end_of(&users()));
    assert!(is_in_conflict(&moved));
}

#[test]
fn drafts_of_another_branch_stay_where_they_are() {
    let lab = shop();
    let session = lab.open();
    session.edit_document(&list(), put_a_url).unwrap();
    lab.switch_git_to("other");
    move_to(&session, &list(), &Place::at_the_end_of(&users()));
    assert!(lab.draft_on_disk("main", &list()).is_some());
}

#[test]
fn a_known_host_stays_known_and_a_new_one_stays_new() {
    let lab = shop();
    let session = lab.open();
    session.edit_variable(&dev(), set("stage", "x")).unwrap();
    received(&session, &create());
    let place = Place::at_the_end_of(&users());
    let moved = move_to(&session, &create(), &place);
    assert_eq!(session.new_deliveries(&moved).unwrap(), []);

    let lab = shop();
    let session = lab.open();
    let moved = move_to(&session, &create(), &place);
    let new = session.new_deliveries(&moved).unwrap();
    assert_eq!(new.len(), 1, "nothing was sent there yet");
    drop(lab);
}

#[test]
fn a_known_host_of_a_secret_with_a_new_name_stays_known() {
    let lab = shop();
    let there = r#"{"name":"Users","variables":[{"name":"login","secret":true}]}"#;
    lab.edit_outside(&users(), collection(there));
    lab.put_secret(&users(), "login", "red-horse-8");
    let session = lab.open();
    received(&session, &create());
    let moved = move_to(&session, &create(), &Place::at_the_end_of(&users()));
    assert_eq!(session.new_deliveries(&moved).unwrap(), []);
    session
        .edit_document(&moved, |document| {
            *document = request(
                r#"{"name":"Create","url":"http://orders.test",
                    "auth":{"type":"bearer","token":"{{login}}"}}"#,
            );
        })
        .unwrap();
    let new = session.new_deliveries(&moved).unwrap();
    assert_eq!(new.len(), 1, "the secret of Users never went there");
}

#[test]
fn a_token_and_typed_secrets_move_with_the_request_and_a_copy_gets_no_token() {
    use pirap_application::ports::{DocumentStore, SecretChanges};
    let lab = shop();
    let with_login = r#"{"name":"List","url":"http://a.test","auth":{"type":"oauth2"}}"#;
    lab.edit_outside(&list(), request(with_login));
    let token = SecretSlot::parse("oauth2/access_token").unwrap();
    let password = SecretSlot::parse("auth/client_secret").unwrap();
    let secrets = [(&token, "green-horse-9"), (&password, "red-horse-8")];
    let secrets = secrets.map(|(slot, value)| (slot.clone(), SecretValue::new(value)));
    let changes = SecretChanges {
        set: secrets.clone().into(),
        ..SecretChanges::default()
    };
    let documents = &lab.workspace.documents;
    documents.change_secrets(&list(), changes).unwrap();
    let session = lab.open();
    let copy_name = crate::shop::new_name("Copy");
    let copy = session.duplicate_in_tree(&list(), &copy_name, None, &Actor::User);
    let (_, of_the_copy) = lab.on_disk(&copy.unwrap().path).unwrap();
    assert_eq!(of_the_copy.keys().collect::<Vec<_>>(), [&password]);
    let moved = move_to(&session, &list(), &Place::at_the_end_of(&users()));
    let (_, moved_secrets) = lab.on_disk(&moved).unwrap();
    assert_eq!(moved_secrets, secrets.into());
    assert_eq!(documents.kept_secrets(&list()), None);
    for value in ["green-horse-9", "red-horse-8", SECRET] {
        assert!(!lab.history_text().contains(value));
    }
}

#[test]
fn values_that_another_branch_needs_stay_beside_the_old_place() {
    let lab = shop();
    let session = lab.open();
    lab.workspace.git.put_on_another_branch(list());
    let slot = slot("kept");
    lab.put_secret(&list(), "kept", "red-horse-8");
    session.refresh();
    let moved = move_to(&session, &list(), &Place::at_the_end_of(&users()));
    let kept = lab.workspace.documents.kept_secrets(&list()).unwrap();
    assert_eq!(kept[&slot].expose(), "red-horse-8");
    assert_eq!(
        lab.on_disk(&moved).unwrap().1[&slot].expose(),
        "red-horse-8"
    );
    assert!(name("kept").as_str() == "kept" && lab.on_disk(&orders()).is_ok());
}
