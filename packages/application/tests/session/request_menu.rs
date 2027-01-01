use pirap_application::save_guard::{Answer, Answers};
use pirap_application::session::{
    Landed, NewName, Notice, RequestMenu, SaveOutcome, TreeError, TreeItem, TreeKind,
    WorkspaceSession,
};
use pirap_domain::request::Request;
use pirap_domain::{
    Actor, DocPath, Document, Group, HeaderEntry, SecretSlot, SecretValue, TabMenu, Workspace,
};

use crate::lab::{Lab, dev, environment};

fn path(text: &str) -> DocPath {
    text.parse().unwrap()
}

fn orders() -> DocPath {
    path("collections/orders/collection.yaml")
}

fn request(name: &str, method: &str) -> Document {
    Document::Request(Box::new(Request {
        name: name.to_owned(),
        method: method.to_owned(),
        ..Request::default()
    }))
}

fn group(name: &str, order: &[&str]) -> Document {
    Document::Collection(Group {
        name: name.to_owned(),
        order: order.iter().map(|&name| name.to_owned()).collect(),
        ..Group::default()
    })
}

fn shop() -> Lab {
    let workspace = Workspace {
        order: vec!["orders".to_owned()],
        ..Workspace::default()
    };
    let in_orders = |file: &str| path(&format!("collections/orders/{file}.yaml"));
    Lab::new([
        (dev(), environment(&[])),
        (DocPath::workspace(), Document::Workspace(workspace)),
        (path("collections/auth/collection.yaml"), group("Auth", &[])),
        (
            orders(),
            group("Orders", &["list.yaml", "realtime", "create.yaml"]),
        ),
        (in_orders("create"), request("Create order", "POST")),
        (in_orders("list"), request("", "GET")),
        (in_orders("cancel"), request("Cancel order", "DELETE")),
        (in_orders("realtime/events"), request("Order events", "GET")),
    ])
}

fn rows(menu: &RequestMenu) -> Vec<String> {
    let row = |item: &TreeItem| {
        let kind = match &item.kind {
            TreeKind::Collection => "collection",
            TreeKind::Folder => "folder",
            TreeKind::Request { method } => method,
        };
        format!("{}{kind} {}", " ".repeat(item.depth), item.name)
    };
    menu.tree.iter().map(row).collect()
}

fn tabs(session: &WorkspaceSession) -> Vec<String> {
    let menu = session.request_menu();
    let name = |path: &DocPath| {
        let is = |known: &Option<DocPath>| known.as_ref() == Some(path);
        let active = if is(&menu.active) { "*" } else { "" };
        let preview = if is(&menu.preview) { "?" } else { "" };
        format!("{}{active}{preview}", path.file_stem())
    };
    menu.tabs.iter().map(|tab| name(&tab.path)).collect()
}

fn change(session: &WorkspaceSession, path: &DocPath, change: impl FnOnce(&mut Request)) {
    let place = session.document(path).unwrap().place;
    let landed = session.edit_document_at(&place, |document| {
        let Document::Request(request) = document else {
            panic!("a request is open");
        };
        change(request);
    });
    assert_eq!(landed.unwrap(), Landed::OnTheShownBranch);
}

fn type_a_url(session: &WorkspaceSession, path: &DocPath, url: &str) {
    change(session, path, |request| url.clone_into(&mut request.url));
}

fn named(name: &str) -> NewName {
    NewName::parse(name).unwrap()
}

#[test]
fn the_tree_follows_the_order_of_the_files_and_then_the_names() {
    let session = shop().open();
    let closed = ["collection Orders", "collection Auth"];
    assert_eq!(rows(&session.request_menu()), closed);
    session.show_groups_around(&path("collections/orders/realtime/events.yaml"));
    assert_eq!(
        rows(&session.request_menu()),
        [
            "collection Orders",
            " GET list",
            " folder realtime",
            "  GET Order events",
            " POST Create order",
            " DELETE Cancel order",
            "collection Auth",
        ]
    );
    let groups = session.request_groups().into_iter();
    let groups: Vec<String> = groups.map(|group| group.name).collect();
    assert_eq!(groups, ["Orders", "realtime", "Auth"]);
    let events = path("collections/orders/realtime/events.yaml");
    assert_eq!(session.titles_above(&events), ["Orders", "realtime"]);
    session.set_folder_open(&path("collections/orders/realtime/folder.yaml"), false);
    assert_eq!(rows(&session.request_menu()).len(), 6);
}

#[test]
fn a_new_request_is_a_draft_with_a_tab_and_survives_a_kill() {
    let lab = shop();
    let session = lab.open();
    let first = session.start_request();
    let second = session.start_request();
    assert_ne!(first, second);
    type_a_url(&session, &first, "http://a.test/orders");
    session.flush().unwrap();
    let again = lab.open();
    assert_eq!(tabs(&again), ["request", "request-2*"]);
    let drafts = again.request_menu().drafts;
    assert_eq!(drafts.len(), 2);
    assert!(drafts.iter().all(|draft| draft.name.is_empty()));
    assert_eq!(again.request(&first).unwrap().url, "http://a.test/orders");
}

#[test]
fn a_new_request_that_is_typed_empty_again_stays_open() {
    let session = shop().open();
    let new = session.start_request();
    type_a_url(&session, &new, "a");
    type_a_url(&session, &new, "");
    assert_eq!(tabs(&session), ["request*"]);
    assert!(session.request(&new).is_some());
}

#[test]
fn saving_a_new_request_to_a_collection_moves_its_tab_and_its_secret() {
    let session = shop().open();
    let new = session.start_request();
    change(&session, &new, |request| {
        request.auth = serde_json::from_str(r#"{"type":"bearer"}"#).ok();
    });
    let slot = SecretSlot::parse("auth/token").unwrap();
    let place = session.document(&new).unwrap().place;
    let token = SecretValue::new("blue-horse-7");
    session.set_secret_field_at(&place, &slot, token).unwrap();
    let save = |new: &DocPath, name: &str| {
        let answers = Answers::default();
        let name = named(name);
        let saved = session.save_new_request(new, &orders(), &name, &answers, &Actor::User);
        let (outcome, target) = saved.unwrap();
        assert!(matches!(outcome, SaveOutcome::Saved { .. }));
        target.unwrap()
    };
    let target = save(&new, "Create order");
    assert_eq!(target.as_str(), "collections/orders/Create order.yaml");
    assert_eq!(tabs(&session), ["Create order*"]);
    assert!(session.request_menu().drafts.is_empty());
    assert_eq!(session.request(&target).unwrap().name, "Create order");
    let kept = session.reveal_field(&target, &slot).unwrap();
    assert_eq!(kept.expose(), "blue-horse-7");
    let again = save(&session.start_request(), "create");
    assert_eq!(again.as_str(), "collections/orders/create-2.yaml");
}

#[test]
fn a_new_request_with_a_credential_asks_before_it_is_saved() {
    let session = shop().open();
    let new = session.start_request();
    change(&session, &new, |request| {
        let key = HeaderEntry::new("X-Api-Key", "made-up-9f8e7d6c5b4a39281706");
        request.headers.push(key);
    });
    let name = named("With a key");
    let save = |answers: &Answers| {
        let saved = session.save_new_request(&new, &orders(), &name, answers, &Actor::User);
        saved.unwrap()
    };
    let (SaveOutcome::NeedsAnswer(findings), None) = save(&Answers::default()) else {
        panic!("the credential is found");
    };
    assert_eq!(session.request_menu().drafts.len(), 1);
    let answers = (findings.iter()).fold(Answers::default(), |answers, finding| {
        answers.with(finding, Answer::KeepSecret)
    });
    let (outcome, target) = save(&answers);
    assert!(matches!(outcome, SaveOutcome::Saved { moved_to, .. } if moved_to.len() == 1));
    let saved = session.request(&target.unwrap()).unwrap();
    assert!(saved.headers[0].value.starts_with("{{"));
}

#[test]
fn a_new_collection_is_open_and_its_name_is_free() {
    let session = shop().open();
    let created = session.create_collection(&named("Payments"), &Actor::User);
    let created = created.unwrap();
    assert_eq!(created.as_str(), "collections/Payments/collection.yaml");
    let menu = session.request_menu();
    let row = menu.tree.iter().find(|item| item.path == created);
    assert!(row.unwrap().is_open);
    let twice = session.create_collection(&named("orders"), &Actor::User);
    assert_eq!(twice, Err(TreeError::NameTaken));
}

#[test]
fn tabs_come_back_in_their_order_with_the_branch() {
    let lab = shop();
    let session = lab.open();
    let in_orders = |name: &str| path(&format!("collections/orders/{name}.yaml"));
    let create = in_orders("create");
    session.open_tab(TabMenu::Request, &in_orders("list"));
    session.open_tab(TabMenu::Request, &create);
    session.preview_tab(TabMenu::Request, &in_orders("cancel"));
    type_a_url(&session, &create, "http://a.test");
    lab.switch_git_to("feature");
    assert_eq!(tabs(&session), ["list", "cancel*?"]);
    assert!(session.request_menu().drafts.is_empty());
    lab.switch_git_to("main");
    assert_eq!(tabs(&session), ["list", "create", "cancel*?"]);
    assert_eq!(session.request(&create).unwrap().url, "http://a.test");
    assert!(lab.take_notices().contains(&Notice::TabsChanged));
}

#[test]
fn an_edit_or_a_second_opening_keeps_the_tab_of_a_preview() {
    let session = shop().open();
    let in_orders = |name: &str| path(&format!("collections/orders/{name}.yaml"));
    let [list, create] = ["list", "create"].map(in_orders);
    session.preview_tab(TabMenu::Request, &list);
    session.preview_tab(TabMenu::Request, &create);
    assert_eq!(tabs(&session), ["create*?"]);
    type_a_url(&session, &create, "http://a.test");
    session.preview_tab(TabMenu::Request, &list);
    assert_eq!(tabs(&session), ["create", "list*?"]);
    session.open_tab(TabMenu::Request, &list);
    assert_eq!(tabs(&session), ["create", "list*"]);
}

#[test]
fn a_tab_of_a_collection_has_the_name_of_the_collection() {
    let lab = shop();
    let session = lab.open();
    session.preview_tab(TabMenu::Request, &orders());
    session.flush().unwrap();
    let menu = lab.open().request_menu();
    assert_eq!(menu.active, Some(orders()));
    let names: Vec<_> = menu.tabs.iter().map(|tab| tab.name.as_str()).collect();
    assert_eq!(names, ["Orders"]);
}
