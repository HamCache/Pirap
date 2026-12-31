use pirap_application::ports::{StoreError, WatchEvent};
use pirap_application::session::TreeKind;
use pirap_domain::{DocPath, Document, TabMenu};

use crate::lab::Lab;
use crate::shop::{
    collection, create, get, list, orders, path, refund, request, returns, shop, shown, users,
};

#[test]
fn collections_folders_and_requests_are_shown_in_the_remembered_order() {
    let session = shop().open();
    assert_eq!(
        shown(&session),
        [
            "# Orders",
            "  / Returns",
            "    POST refund",
            "  GET List",
            "  POST Create",
            "# Users",
            "  GET Get",
        ]
    );
}

#[test]
fn an_order_with_missing_and_unknown_names_still_shows_every_request() {
    let lab = shop();
    let session = lab.open();
    let order = r#"{"name":"Orders","order":["gone","CREATE.yaml","gone.yaml","create.yaml"]}"#;
    lab.edit_outside(&orders(), collection(order));
    assert_eq!(
        shown(&session)[..5],
        [
            "# Orders",
            "  POST Create",
            "  GET List",
            "  / Returns",
            "    POST refund"
        ]
    );
    let workspace = Document::Workspace(serde_json::from_str(r#"{"order":["users"]}"#).unwrap());
    lab.edit_outside(&DocPath::workspace(), workspace);
    assert_eq!(shown(&session)[..2], ["# Users", "  GET Get"]);
}

#[test]
fn a_folder_without_a_file_of_its_own_is_shown_by_its_folder_name() {
    let deep = path("collections/pay/cards/new/add.yaml");
    let session = Lab::new([(deep, request("{}"))]).open();
    assert_eq!(
        shown(&session),
        ["# pay", "  / cards", "    / new", "      GET add"]
    );
}

#[test]
fn a_change_of_another_tool_and_another_branch_are_read_again() {
    let lab = shop();
    let session = lab.open();
    lab.edit_outside(&get(), request(r#"{"name":"Get one","method":"HEAD"}"#));
    assert!(shown(&session).contains(&"  HEAD Get one".to_owned()));

    lab.workspace.documents.delete_outside(&list());
    let gone = WatchEvent::DocumentsChanged(vec![list()]);
    lab.workspace.watcher.send(&gone);
    assert!(!shown(&session).contains(&"  GET List".to_owned()));

    lab.workspace.documents.delete_outside(&refund());
    lab.workspace.documents.delete_outside(&returns());
    lab.switch_git_to("other");
    assert_eq!(
        shown(&session),
        ["# Orders", "  POST Create", "# Users", "  HEAD Get one"]
    );
}

#[test]
fn a_file_that_cannot_be_read_stays_in_the_tree_with_its_problem() {
    let lab = shop();
    let error = StoreError::Parse {
        file: create().to_string(),
        line: Some(3),
    };
    let documents = &lab.workspace.documents;
    documents.break_document(&create(), Some(error.clone()));
    let session = lab.open();
    let tree = session.tree();
    let broken = tree.iter().find(|item| item.path == create()).unwrap();
    assert_eq!(broken.problem, Some(error));
    assert_eq!(broken.name, "create");
    assert_eq!(
        broken.kind,
        TreeKind::Request {
            method: String::new()
        }
    );
}

#[test]
fn a_draft_shows_its_name_and_method_and_a_mark() {
    let session = shop().open();
    let edit = |document: &mut Document| {
        *document = request(r#"{"name":"Create all","method":"PUT","url":"http://a.test"}"#);
    };
    session.edit_document(&create(), edit).unwrap();
    let tree = session.tree();
    let item = tree.iter().find(|item| item.path == create()).unwrap();
    assert_eq!(item.name, "Create all");
    assert!(item.has_draft && item.depth == 1);
    assert_eq!(tree.iter().filter(|item| item.has_draft).count(), 1);
}

#[test]
fn open_folders_are_remembered_on_this_computer_only() {
    let lab = shop();
    let session = lab.open();
    let shown_paths = || -> Vec<DocPath> {
        let tree = session.tree().into_iter();
        tree.filter(|item| item.is_shown)
            .map(|item| item.path)
            .collect()
    };
    assert_eq!(shown_paths(), [orders(), users()]);
    session.set_folder_open(&orders(), true);
    session.set_folder_open(&orders(), true);
    assert_eq!(
        shown_paths(),
        [orders(), returns(), list(), create(), users()]
    );
    session.set_folder_open(&returns(), true);
    session.set_folder_open(&orders(), false);
    assert_eq!(shown_paths(), [orders(), users()]);
    let before = lab.on_disk(&orders()).unwrap();
    session.open_tab(TabMenu::Request, &create());
    session.close().unwrap();
    drop(session);
    let session = lab.open();
    let open: Vec<DocPath> = (session.tree().into_iter())
        .filter(|item| item.is_open)
        .map(|item| item.path)
        .collect();
    assert_eq!(open, [returns()]);
    assert_eq!(lab.on_disk(&orders()).unwrap(), before);
}
