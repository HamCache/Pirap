#![expect(clippy::unwrap_used, reason = "a failed step of a test should stop it")]

mod support;

use std::fs;
use std::sync::Arc;

use pirap_application::SendProblem;
use pirap_application::session::WorkspaceSession;
use pirap_application::testing::FakeConsent;
use pirap_domain::{Actor, DocPath, Document};

use support::shop::{Shop, real_ports, send};
use support::{
    TestFolder, assert_index_is_clean, assert_only_in_secret_files, commit_all, environment, git,
    open, start, write,
};

const SECRET: &str = "made-up-token-5e81c0";
const LATE: &str = "collections/orders/refunds/late/get.yaml";
const LIST: &str = "collections/orders/list.yaml";
const BILL: &str = "collections/billing/bill.yaml";

fn path(text: &str) -> DocPath {
    text.parse().unwrap()
}

fn variables(value: &str) -> String {
    format!("pirap: 1\nvariables:\n- name: who\n  value: {value}\n")
}

struct Levels {
    folder: TestFolder,
    _app: TestFolder,
    shop: Shop,
    session: Arc<WorkspaceSession>,
}

impl Levels {
    fn new() -> Self {
        let shop = Shop::open();
        let [_app, folder] = ["app", "variables"].map(TestFolder::new);
        let request = |more: &str| {
            let url = shop.url();
            format!("pirap: 1\nmethod: GET\nurl: '{url}/open/{{{{who}}}}'\n{more}")
        };
        let run = "scripts:\n  before_request: |\n    pm.variables.set('who', 'run');\n";
        let (head, tail) = SECRET.split_at(8);
        let writes = format!(
            "scripts:\n  before_request: |\n    \
             pm.environment.set('who', 'script-environment');\n    \
             pm.collectionVariables.set('who', 'script-collection');\n    \
             pm.globals.set('who', 'script-globals');\n    \
             pm.environment.set('token', '{head}' + '{tail}');\n"
        );
        let only_here = "- name: only_orders\n  value: 'yes'\n";
        for (file, text) in [
            ("globals.yaml", variables("globals")),
            ("environments/dev.yaml", variables("dev")),
            ("environments/staging.yaml", variables("staging")),
            (
                "collections/orders/collection.yaml",
                variables("orders") + only_here,
            ),
            ("collections/orders/refunds/folder.yaml", variables("outer")),
            (
                "collections/orders/refunds/late/folder.yaml",
                variables("inner"),
            ),
            (LATE, request(run)),
            (LIST, request("")),
            ("collections/orders/writes.yaml", request(&writes)),
            ("collections/billing/collection.yaml", variables("billing")),
            (BILL, request("")),
            (
                "collections/billing/leak.yaml",
                request("").replace("who", "only_orders"),
            ),
        ] {
            write(folder.path(), &format!("pirap/{file}"), &text);
        }
        git(folder.path(), &["init", "-q"]);
        let session = open(&start(_app.path()), folder.path());
        Self {
            folder,
            _app,
            shop,
            session,
        }
    }

    fn switch_to(&self, stem: Option<&str>) {
        let path = stem.map(environment);
        self.session
            .switch_environment(path.as_ref(), &Actor::User)
            .unwrap();
    }

    fn try_to_send(&self, document: &str) -> Result<(), SendProblem> {
        let sent = send(
            &self.session,
            &real_ports(),
            &path(document),
            &FakeConsent::yes(),
        );
        sent.map(|_| ())
    }

    fn who_gets(&self, document: &str) -> String {
        self.try_to_send(document).unwrap();
        let last = self.shop.paths().pop().unwrap();
        last.trim_start_matches("GET /open/").to_owned()
    }

    fn change(&self, document: &str, change: impl FnOnce(&mut Document)) {
        self.session.edit_document(&path(document), change).unwrap();
    }

    fn text_of(&self, file: &str) -> String {
        fs::read_to_string(self.folder.join(&format!("pirap/{file}"))).unwrap()
    }
}

fn without_variables(document: &mut Document) {
    match document {
        Document::Collection(group) | Document::Folder(group) => group.variables.clear(),
        Document::Globals(globals) => globals.variables.clear(),
        Document::Request(request) => request.scripts.before_request.clear(),
        other => panic!("{other:?} is not a level of this test"),
    }
}

#[test]
fn the_nearest_level_that_has_a_name_gives_its_value() {
    let levels = Levels::new();
    levels.switch_to(Some("dev"));
    assert_eq!(levels.who_gets(LATE), "run");
    levels.change(LATE, without_variables);
    assert_eq!(levels.who_gets(LATE), "dev");
    levels.switch_to(None);
    for (value, group) in [
        ("inner", "collections/orders/refunds/late/folder.yaml"),
        ("outer", "collections/orders/refunds/folder.yaml"),
        ("orders", "collections/orders/collection.yaml"),
        ("globals", "globals.yaml"),
    ] {
        assert_eq!(levels.who_gets(LATE), value);
        levels.change(group, without_variables);
    }
    let refused = levels.try_to_send(LATE).unwrap_err();
    assert!(matches!(refused, SendProblem::Missing(_)), "{refused}");
}

#[test]
fn an_environment_covers_the_vars_of_a_collection_and_never_changes_them() {
    let levels = Levels::new();
    let orders = path("collections/orders/collection.yaml");
    let vars = levels.session.group(&orders).unwrap().variables;
    for (stem, in_orders, in_billing) in [
        (Some("dev"), "dev", "dev"),
        (Some("staging"), "staging", "staging"),
        (None, "orders", "billing"),
    ] {
        levels.switch_to(stem);
        assert_eq!(levels.who_gets(LIST), in_orders);
        assert_eq!(levels.who_gets(BILL), in_billing);
        assert_eq!(levels.session.group(&orders).unwrap().variables, vars);
    }
    let refused = levels.try_to_send("collections/billing/leak.yaml");
    assert!(matches!(refused, Err(SendProblem::Missing(_))));
}

#[test]
fn a_script_writes_to_the_level_it_names_and_to_private_files_only() {
    let levels = Levels::new();
    levels.switch_to(Some("dev"));
    let files = [
        ("environments/dev", "script-environment"),
        ("collections/orders/collection", "script-collection"),
        ("globals", "script-globals"),
    ];
    let yaml = || files.map(|(file, _)| levels.text_of(&format!("{file}.yaml")));
    let before = yaml();
    let writes = "collections/orders/writes.yaml";
    assert_eq!(levels.who_gets(writes), "script-environment");
    for (file, value) in files {
        let local = levels.text_of(&format!("{file}.local"));
        assert!(local.contains(value), "{file}: {local}");
        let others = files.iter().filter(|(_, other)| *other != value);
        for (_, other) in others {
            assert!(!local.contains(other), "{file}: {local}");
        }
    }
    assert_eq!(yaml(), before);

    assert_eq!(levels.who_gets(BILL), "script-environment");
    levels.switch_to(Some("staging"));
    assert_eq!(levels.who_gets(LIST), "staging");
    levels.switch_to(None);
    assert_eq!(levels.who_gets(LIST), "script-collection");
    assert_eq!(levels.who_gets(BILL), "billing");
    levels.change("collections/billing/collection.yaml", without_variables);
    assert_eq!(levels.who_gets(BILL), "script-globals");

    let root = levels.folder.path();
    assert_only_in_secret_files(root, SECRET);
    assert!(levels.text_of("environments/dev.secret").contains(SECRET));
    commit_all(root, "after the scripts");
    assert_index_is_clean(root, &[SECRET]);
}
