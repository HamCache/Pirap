use pirap_application::ports::StoreError;
use pirap_application::save_guard::{Answer, Answers};
use pirap_application::session::{Place, SaveOutcome, TreeItem, WorkspaceSession};
use pirap_domain::{Actor, DocPath, Document, TabMenu};

use crate::lab::Lab;
use crate::shop::{
    collection, create, folder, get, list, move_to, new_name, orders, path, refund, request,
    returns, shop, users,
};

type Cause = (&'static str, fn(&Lab, &WorkspaceSession));

fn built_anew(session: &WorkspaceSession) -> Vec<TreeItem> {
    let mut items = session.tree();
    items.retain(|item| item.is_shown);
    items
}

fn change(session: &WorkspaceSession, path: &DocPath, change: impl FnOnce(&mut Document)) {
    session.edit_document(path, change).unwrap();
}

fn type_url(session: &WorkspaceSession, path: &DocPath, url: &str) {
    change(session, path, |document| {
        if let Document::Request(request) = document {
            url.clone_into(&mut request.url);
        }
    });
}

fn choose_method(session: &WorkspaceSession, path: &DocPath, method: &str) {
    change(session, path, |document| {
        if let Document::Request(request) = document {
            method.clone_into(&mut request.method);
        }
    });
}

fn name_group(session: &WorkspaceSession, path: &DocPath, name: &str) {
    change(session, path, |document| {
        if let Some(group) = document.group_mut() {
            name.clone_into(&mut group.name);
        }
    });
}

fn save(session: &WorkspaceSession, path: &DocPath) {
    let asked = session.save(path, &Answers::default(), &Actor::User);
    let SaveOutcome::NeedsAnswer(findings) = asked.unwrap() else {
        panic!("the key of the shop looks like a secret");
    };
    let answers = Answers::the_same_for(&findings, Answer::SaveAsItIs);
    let saved = session.save(path, &answers, &Actor::User).unwrap();
    assert!(matches!(saved, SaveOutcome::Saved { .. }), "{saved:?}");
}

fn break_the_file(lab: &Lab, path: &DocPath, error: Option<StoreError>) {
    lab.workspace.documents.break_document(path, error);
    let event = pirap_application::ports::WatchEvent::DocumentsChanged(vec![path.clone()]);
    lab.workspace.watcher.send(&event);
}

const CAUSES: [Cause; 27] = [
    ("a folder opened", |_, session| {
        session.set_folder_open(&orders(), true);
    }),
    ("a folder in it opened", |_, session| {
        session.set_folder_open(&returns(), true);
    }),
    ("another collection opened", |_, session| {
        session.set_folder_open(&users(), true);
    }),
    ("a draft begun", |_, session| {
        type_url(session, &list(), "http://a.test/typed");
    }),
    ("a draft gone by typing back", |_, session| {
        type_url(session, &list(), "http://a.test/list");
    }),
    ("a method changed", |_, session| {
        choose_method(session, &list(), "PUT");
    }),
    ("a method changed again", |_, session| {
        choose_method(session, &list(), "PATCH");
    }),
    ("a draft discarded", |_, session| {
        session.discard_draft(&list(), &Actor::User).unwrap();
    }),
    ("the name of a collection typed", |_, session| {
        name_group(session, &orders(), "Buying");
    }),
    ("the name typed on", |_, session| {
        name_group(session, &orders(), "Buying here");
    }),
    ("a save", |_, session| save(session, &orders())),
    ("a rename", |_, session| {
        let name = new_name("All");
        session
            .rename_in_tree(&list(), &name, &Actor::User)
            .unwrap();
    }),
    ("a move in the same folder", |_, session| {
        move_to(session, &create(), &Place::before(&list()));
    }),
    ("a move to another collection", |_, session| {
        move_to(session, &create(), &Place::at_the_end_of(&users()));
    }),
    ("a new request", |_, session| {
        let name = new_name("Cancel");
        session
            .create_request(&orders(), &name, &Actor::User)
            .unwrap();
    }),
    ("a first save", |_, session| {
        let (new, name) = (session.start_request(), new_name("First"));
        let answers = Answers::default();
        let saved = session.save_new_request(&new, &orders(), &name, &answers, &Actor::User);
        assert!(saved.unwrap().1.is_some());
    }),
    ("a delete", |_, session| {
        let mut items = built_anew(session).into_iter();
        let first = items.find(|item| item.name == "First").unwrap();
        session.delete_in_tree(&first.path, &Actor::User).unwrap();
    }),
    ("a change on the disk", |lab, _| {
        let json = r#"{"name":"From outside","method":"DELETE","url":"http://a.test/list"}"#;
        lab.edit_outside(&list(), request(json));
    }),
    ("an order changed on the disk", |lab, _| {
        let json = r#"{"name":"Orders","order":["list.yaml","returns"]}"#;
        lab.edit_outside(&orders(), collection(json));
    }),
    ("a new file on the disk", |lab, _| {
        let new = path("collections/orders/late/folder.yaml");
        lab.edit_outside(&new, folder(r#"{"name":"Late"}"#));
    }),
    ("a draft before a conflict", |_, session| {
        type_url(session, &refund(), "http://a.test/mine");
    }),
    ("a conflict", |lab, _| {
        let json = r#"{"name":"Theirs","method":"GET","url":"http://a.test/theirs"}"#;
        lab.edit_outside(&refund(), request(json));
    }),
    ("the file kept in a conflict", |_, session| {
        session.discard_draft(&refund(), &Actor::User).unwrap();
    }),
    ("a file that cannot be read", |lab, _| {
        break_the_file(lab, &get(), Some(StoreError::DiskFull));
    }),
    ("the file read again", |lab, _| {
        break_the_file(lab, &get(), None);
    }),
    ("another branch", |lab, session| {
        choose_method(session, &get(), "HEAD");
        lab.switch_git_to("work");
    }),
    ("a folder closed", |_, session| {
        session.set_folder_open(&orders(), false);
    }),
];

#[test]
fn the_tree_on_the_screen_is_as_if_built_anew_after_each_change() {
    let lab = shop();
    let session = lab.open();
    for (cause, happen) in CAUSES {
        let before = session.request_menu().tree;
        assert_eq!(*before, built_anew(&session), "before {cause}");
        happen(&lab, &session);
        let after = session.request_menu().tree;
        assert_eq!(*after, built_anew(&session), "after {cause}");
    }
}

#[test]
fn a_key_that_no_row_shows_builds_no_row_again() {
    let lab = shop();
    let session = lab.open();
    session.set_folder_open(&orders(), true);
    session.open_tab(TabMenu::Request, &list());
    type_url(&session, &list(), "http://a.test/o");
    let before = session.request_menu().tree;
    for url in ["http://a.test/or", "http://a.test/ord"] {
        type_url(&session, &list(), url);
        let after = session.request_menu().tree;
        assert!(std::ptr::eq(before.as_ptr(), after.as_ptr()), "{url}");
    }
    choose_method(&session, &list(), "PUT");
    let after = session.request_menu().tree;
    assert!(!std::ptr::eq(before.as_ptr(), after.as_ptr()));
}
