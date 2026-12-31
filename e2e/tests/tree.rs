#![expect(clippy::unwrap_used, reason = "a failed step of a test should stop it")]

mod support;

use std::collections::BTreeMap;
use std::fs::{self, Permissions};
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::sync::Arc;

use pirap_application::ports::StoreError;
use pirap_application::session::{NewName, Place, SessionError, Step, TreeError, WorkspaceSession};
use pirap_domain::{Actor, ContentHash, DocPath};

use support::{
    TestFolder, assert_index_is_clean, assert_only_in_secret_files, commit_all, git, hashes_below,
    index_files, open, start, write,
};

const SECRET: &str = "blue-horse-7";
const FROM_A_SCRIPT: &str = "script-made-this-4711";
const ORDERS: &str = "pirap: 1
# ours, please keep this line
name: Orders
variables:
- name: x_api_key
  value: of-orders
- name: login
  secret: true
order: [list.yaml, returns] # typed by hand
";
const CREATE: &str = "pirap: 1
name: Create   # by hand
method: POST
url: \"http://a.test/{{x_api_key}}/{{order_id}}\"
auth: {type: bearer, token: \"{{login}}\"}
";

fn path(text: &str) -> DocPath {
    text.parse().unwrap()
}

fn orders() -> DocPath {
    path("collections/orders/collection.yaml")
}

fn users() -> DocPath {
    path("collections/users/collection.yaml")
}

fn create() -> DocPath {
    path("collections/orders/create.yaml")
}

struct Shop {
    folder: TestFolder,
    session: Arc<WorkspaceSession>,
}

impl Shop {
    fn new(name: &str) -> Self {
        let folder = TestFolder::new(name);
        let root = folder.join("shop");
        fs::create_dir_all(&root).unwrap();
        git(&root, &["init", "-q", "-b", "main"]);
        let write = |file: &str, text: &str| write(&root, &format!("pirap/{file}"), text);
        write(orders().as_str(), ORDERS);
        write(create().as_str(), CREATE);
        let list = "pirap: 1\nurl: http://a.test/list\n";
        write("collections/orders/list.yaml", list);
        write("collections/orders/returns/refund.yaml", list);
        let users_text = "name: Users\nvariables:\n- {name: x_api_key, value: of-users}\n";
        write(users().as_str(), users_text);
        let secret = format!("pirap: 1\nsecrets:\n  variables/login: {SECRET}\n");
        write(&orders().secret_file(), &secret);
        let local = format!("pirap: 1\nvalues:\n  order_id: {FROM_A_SCRIPT}\n");
        write(&orders().local_file(), &local);
        let session = open(&start(&folder.join("app")), &root);
        commit_all(&root, "test: first");
        Self { folder, session }
    }

    fn root(&self) -> PathBuf {
        self.folder.join("shop")
    }

    fn file(&self, path: &DocPath) -> PathBuf {
        self.root().join("pirap").join(path.as_str())
    }

    fn text(&self, path: &DocPath) -> String {
        fs::read_to_string(self.file(path)).unwrap()
    }

    fn documents(&self) -> BTreeMap<PathBuf, ContentHash> {
        let mut hashes = BTreeMap::new();
        for folder in ["collections", "environments"] {
            let folder = self.root().join("pirap").join(folder);
            if folder.exists() {
                hashes.extend(hashes_below(&folder));
            }
        }
        hashes
    }

    fn names(&self) -> Vec<String> {
        let tree = self.session.tree().into_iter();
        tree.map(|item| item.name).collect()
    }
}

#[test]
fn a_move_keeps_the_values_private_and_an_undo_brings_every_byte_back() {
    let shop = Shop::new("tree-move");
    let before = (shop.documents(), shop.names());
    let place = Place::at_the_end_of(&users());
    let moved = shop
        .session
        .move_in_tree(&create(), &place, &Actor::User)
        .unwrap();
    assert_eq!(moved.path, path("collections/users/create.yaml"));
    let text = shop.text(&moved.path);
    assert!(text.contains("{{x_api_key_2}}/{{order_id}}"), "{text}");
    assert!(shop.text(&users()).contains("of-orders"));
    let secret = shop.root().join("pirap").join(users().secret_file());
    assert!(fs::read_to_string(&secret).unwrap().contains(SECRET));
    assert_eq!(
        fs::metadata(&secret).unwrap().permissions().mode() & 0o777,
        0o600
    );
    shop.session.flush().unwrap();
    assert_only_in_secret_files(&shop.root(), SECRET);
    let with_the_script_value = support::files_that_hold(&shop.root(), FROM_A_SCRIPT);
    assert!(
        with_the_script_value
            .iter()
            .all(|file| file.extension().is_some_and(|ending| ending == "local")),
        "{with_the_script_value:?}"
    );
    git(&shop.root(), &["add", "-A"]);
    assert_index_is_clean(&shop.root(), &[SECRET, FROM_A_SCRIPT]);
    assert!(index_files(&shop.root()).contains(&format!("pirap/{}", moved.path)));

    let undo = moved.undo.unwrap();
    shop.session.undo_move(&undo, &Actor::User).unwrap();
    assert_eq!((shop.documents(), shop.names()), before);
}

#[test]
fn a_new_order_changes_only_the_order_and_the_files_that_are_not_ours_stay() {
    let shop = Shop::new("tree-order");
    assert_eq!(
        shop.names(),
        ["Orders", "list", "returns", "refund", "Create", "Users"]
    );
    let moved = shop
        .session
        .step_in_tree(&create(), Step::Up, &Actor::User)
        .unwrap();
    let expected = ORDERS.replace(
        "order: [list.yaml, returns] # typed by hand\n",
        "order:\n- list.yaml\n- create.yaml\n- returns\n",
    );
    assert_eq!(shop.text(&orders()), expected);
    assert_eq!(shop.text(&create()), CREATE);
    shop.session
        .undo_move(&moved.undo.unwrap(), &Actor::User)
        .unwrap();
    assert_eq!(shop.text(&orders()), ORDERS);

    write(
        &shop.root(),
        "pirap/collections/orders/returns/notes.txt",
        "mine",
    );
    let returns = path("collections/orders/returns/folder.yaml");
    let place = Place::at_the_end_of(&users());
    let moved = shop.session.move_in_tree(&returns, &place, &Actor::User);
    assert_eq!(
        moved.unwrap().path,
        path("collections/users/returns/folder.yaml")
    );
    let notes = "pirap/collections/orders/returns/notes.txt";
    assert_eq!(fs::read_to_string(shop.root().join(notes)).unwrap(), "mine");
}

#[test]
fn the_tree_follows_a_branch_and_keeps_what_the_other_branch_needs() {
    let shop = Shop::new("tree-branch");
    git(&shop.root(), &["switch", "-q", "-c", "other"]);
    shop.session.refresh();
    let session = &shop.session;
    let deletion = session.preview_tree_deletion(&orders()).unwrap();
    assert!(deletion.keeps_private_files);
    assert_eq!((deletion.requests, deletion.folders), (3, 1));
    assert_eq!((deletion.secrets, deletion.script_values), (1, 1));
    session.delete_in_tree(&orders(), &Actor::User).unwrap();
    assert_eq!(shop.names(), ["Users"]);
    commit_all(&shop.root(), "test: without orders");

    git(&shop.root(), &["switch", "-q", "main"]);
    session.refresh();
    assert_eq!(
        shop.names(),
        ["Orders", "list", "returns", "refund", "Create", "Users"]
    );
    let login = support::name("login");
    let value = session.reveal_secret(&orders(), &login).unwrap();
    assert_eq!(value.expose(), SECRET);
}

#[test]
fn a_read_only_folder_leaves_everything_as_it_was() {
    let shop = Shop::new("tree-refused");
    let before = (shop.documents(), shop.names());
    let place = Place::at_the_end_of(&users());
    let folder = shop.root().join("pirap/collections/users");
    fs::set_permissions(&folder, Permissions::from_mode(0o555)).unwrap();
    let refused = shop
        .session
        .move_in_tree(&create(), &place, &Actor::User)
        .map(|moved| moved.path);
    fs::set_permissions(&folder, Permissions::from_mode(0o755)).unwrap();
    assert!(
        matches!(
            refused,
            Err(TreeError::Session(SessionError::Store(
                StoreError::Permission(_)
            )))
        ),
        "{refused:?}"
    );
    assert_eq!((shop.documents(), shop.names()), before);
}

#[test]
fn a_name_with_other_letters_of_the_same_file_is_a_new_file() {
    let shop = Shop::new("tree-case");
    let name = |text: &str| NewName::parse(text).unwrap();
    let session = &shop.session;
    let user = Actor::User;
    session
        .rename_in_tree(&create(), &name("Make"), &user)
        .unwrap();
    let new = session
        .create_request(&orders(), &name("CREATE"), &user)
        .unwrap();
    assert_eq!(new, path("collections/orders/CREATE-2.yaml"));
    assert!(shop.text(&create()).contains("Make"));
    let folder = session
        .create_folder(&orders(), &name("สร้าง / é"), &user)
        .unwrap();
    assert!(shop.file(&folder).exists(), "{folder}");
    assert!(session.request(&new).is_some());
}
