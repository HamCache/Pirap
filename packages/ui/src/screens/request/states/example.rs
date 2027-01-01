use pirap_application::session::{ExampleWords, RequestMenu, TreeItem, TreeKind};
use pirap_domain::{DocPath, VarName};

use super::{item, page, path};
use crate::screens::request::model::RequestModel;

const ROOT: &str = "collections/JSONPlaceholder";

const ROWS: [(&str, [(&str, &str); 7], usize); 3] = [
    (
        "Posts",
        [
            ("List posts", "GET"),
            ("Get a post", "GET"),
            ("List comments", "GET"),
            ("Create a post", "POST"),
            ("Replace a post", "PUT"),
            ("Change the title", "PATCH"),
            ("Delete a post", "DELETE"),
        ],
        7,
    ),
    (
        "Users",
        [
            ("List users", "GET"),
            ("Get a user", "GET"),
            ("", ""),
            ("", ""),
            ("", ""),
            ("", ""),
            ("", ""),
        ],
        2,
    ),
    (
        "Todos",
        [
            ("List completed todos", "GET"),
            ("", ""),
            ("", ""),
            ("", ""),
            ("", ""),
            ("", ""),
            ("", ""),
        ],
        1,
    ),
];

fn row(at: DocPath, name: &str, kind: TreeKind, depth: usize) -> TreeItem {
    TreeItem {
        path: at,
        name: name.to_owned(),
        kind,
        depth,
        is_open: depth < 2,
        is_shown: true,
        has_draft: false,
        problem: None,
    }
}

fn tree() -> Vec<TreeItem> {
    let collection = path(&format!("{ROOT}/collection.yaml"));
    let mut tree = vec![row(collection, "JSONPlaceholder", TreeKind::Collection, 0)];
    for (folder, requests, count) in ROWS {
        let at = path(&format!("{ROOT}/{folder}/folder.yaml"));
        tree.push(row(at, folder, TreeKind::Folder, 1));
        for (name, method) in requests.into_iter().take(count) {
            let at = path(&format!("{ROOT}/{folder}/{name}.yaml"));
            let kind = TreeKind::Request {
                method: method.to_owned(),
            };
            tree.push(row(at, name, kind, 2));
        }
    }
    tree
}

pub fn state(words: &ExampleWords) -> RequestModel {
    let at = path(&format!("{ROOT}/Posts/List posts.yaml"));
    let shown = item(at.clone(), "List posts", "GET", None);
    let mut page = page(shown.clone(), &["JSONPlaceholder", "Posts"]);
    page.request.params.clear();
    page.request
        .type_address("{{base_url}}/posts?userId={{user_id}}");
    page.request.scripts.after_response = "pm.test('status is 200', () => {});".to_owned();
    page.request.docs = words.list_posts.clone();
    page.around.names = ["base_url", "user_id", "post_id"]
        .iter()
        .filter_map(|name| VarName::parse(name).ok())
        .collect();
    page.around.host = Some("jsonplaceholder.typicode.com".to_owned());
    RequestModel {
        menu: RequestMenu {
            drafts: Vec::new(),
            tree: tree(),
            tabs: vec![shown],
            active: Some(at.clone()),
            preview: Some(at),
        },
        page: Some(page),
        notice: None,
        question: None,
    }
}
