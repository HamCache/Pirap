use pirap_application::ports::StoreError;
use pirap_application::session::{TreeDeletion, TreeError};
use pirap_domain::{Actor, Document, Event, TabMenu};

use crate::shop::{collection, create, get, list, orders, refund, returns, shop, shown, users};

fn put_a_url(document: &mut Document) {
    if let Document::Request(request) = document {
        request.url = "http://b.test".to_owned();
    }
}

#[test]
fn a_deletion_says_first_what_it_takes_with_it() {
    let lab = shop();
    lab.put_local(&orders(), "order_id", "7");
    let session = lab.open();
    session.edit_document(&create(), put_a_url).unwrap();
    session.edit_document(&get(), put_a_url).unwrap();
    let mut deletion = TreeDeletion {
        requests: 3,
        folders: 1,
        drafts: 1,
        secrets: 1,
        script_values: 1,
        keeps_private_files: false,
    };
    assert_eq!(session.preview_tree_deletion(&orders()), Ok(deletion));
    lab.workspace.git.put_on_another_branch(orders());
    deletion.keeps_private_files = true;
    assert_eq!(session.preview_tree_deletion(&orders()), Ok(deletion));
    let of_a_folder = session.preview_tree_deletion(&returns()).unwrap();
    assert_eq!((of_a_folder.requests, of_a_folder.folders), (1, 0));
    let of_a_request = session.preview_tree_deletion(&create()).unwrap();
    assert_eq!((of_a_request.requests, of_a_request.drafts), (0, 1));
}

#[test]
fn a_deletion_closes_only_its_own_tabs_and_drops_only_its_own_drafts() {
    let lab = shop();
    let session = lab.open();
    for path in [&create(), &refund(), &get()] {
        session.edit_document(path, put_a_url).unwrap();
        session.open_tab(TabMenu::Request, path);
    }
    session.flush().unwrap();
    session.delete_in_tree(&returns(), &Actor::User).unwrap();
    let tabs = session.overview().tabs[&TabMenu::Request].tabs.clone();
    assert_eq!(tabs, [create(), get()]);
    assert_eq!(lab.draft_on_disk("main", &refund()), None);
    assert!(lab.draft_on_disk("main", &create()).is_some());
    assert_eq!(
        shown(&session),
        [
            "# Orders",
            "  GET List",
            "  POST Create",
            "# Users",
            "  GET Get"
        ]
    );
    let (group, _) = lab.on_disk(&orders()).unwrap();
    let Document::Collection(group) = group else {
        panic!("a collection is read");
    };
    assert_eq!(group.order, ["list.yaml"]);
    let deleted = Event::Deleted {
        document: returns(),
    };
    assert_eq!(lab.events(), [(Actor::User, deleted)]);

    session.delete_in_tree(&create(), &Actor::User).unwrap();
    session.delete_in_tree(&users(), &Actor::User).unwrap();
    assert_eq!(shown(&session), ["# Orders", "  GET List"]);
    assert_eq!(session.overview().tabs[&TabMenu::Request].tabs, []);
}

#[test]
fn values_that_another_branch_needs_stay_on_this_computer() {
    let lab = shop();
    let session = lab.open();
    lab.workspace.git.put_on_another_branch(orders());
    session.delete_in_tree(&orders(), &Actor::User).unwrap();
    let kept = lab.workspace.documents.kept_secrets(&orders()).unwrap();
    assert_eq!(kept.len(), 1);
    assert_eq!(shown(&session), ["# Users", "  GET Get"]);
}

#[test]
fn a_folder_with_a_file_that_cannot_be_read_is_not_deleted() {
    let lab = shop();
    let error = StoreError::Parse {
        file: refund().to_string(),
        line: None,
    };
    let documents = &lab.workspace.documents;
    documents.break_document(&refund(), Some(error.clone()));
    let session = lab.open();
    let deleted = session.delete_in_tree(&orders(), &Actor::User);
    assert_eq!(deleted, Err(TreeError::from(error)));
    assert!(lab.on_disk(&list()).is_ok());
}

#[test]
fn an_open_draft_of_the_collection_stays_a_draft_when_its_order_changes() {
    let lab = shop();
    let session = lab.open();
    let edit = |document: &mut Document| {
        if let Document::Collection(group) = document {
            group.scripts.before_request = "pm.test()".to_owned();
        }
    };
    session.edit_document(&orders(), edit).unwrap();
    session.delete_in_tree(&list(), &Actor::User).unwrap();
    let view = session.document(&orders()).unwrap();
    assert_eq!(view.summary.draft.unwrap().conflict, None);
    let (group, _) = lab.on_disk(&orders()).unwrap();
    assert!(!format!("{group:?}").contains("pm.test"));
    lab.edit_outside(&orders(), collection(r#"{"name":"Others"}"#));
    assert!(shown(&session).iter().any(|line| line == "# Orders"));
}
