mod support;

use std::hash::{BuildHasher, Hasher, RandomState};
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use pirap_application::SendPorts;
use pirap_application::VariableEdit;
use pirap_application::ports::{HistoryCursor, HistoryQuery, LocalChanges, Payload, Workspaces};
use pirap_application::save_guard::Answer;
use pirap_application::session::{CertificatePart, WorkspaceSession};
use pirap_application::testing::{FakeConsent, FakeSender, answer_to};
use pirap_domain::{
    Actor, CertificateId, DocPath, Document, HistoryFilter, HistoryMenu, SecretSlot, SecretValue,
    WorkspaceRoot,
};
use pirap_store::FolderWorkspaces;

use support::shop::{
    COOKIE, LOGIN, ORDER_ID, SESSION, Shop, VISITOR, real_ports, request, send, write_the_requests,
};
use support::{
    TestFolder, add, answer, assert_index_is_clean, assert_only_in_secret_files, child_folder,
    commit_all, environment, files_that_hold, git, index_files, name, open, save_now, set, start,
    this_test_in_a_child, wait_until, write,
};

const LABELLED: &str = "labelled-value-7f3a";
const TYPED: &str = "typed-value-91bc";
const LOCAL: &str = "local-value-55de";

fn repository_with_a_branch_without_pirap(root: &Path) {
    git(root, &["init", "-q", "-b", "empty"]);
    write(root, "readme.txt", "hello\n");
    commit_all(root, "before Pirap");
    git(root, &["switch", "-q", "-c", "main"]);
    write(
        root,
        "pirap/environments/dev.yaml",
        "pirap: 1\nvariables:\n- name: base_url\n  value: http://localhost\n",
    );
}

fn check_the_branch_without_pirap(root: &Path, values: &[&str]) {
    git(root, &["switch", "-q", "empty"]);
    git(root, &["add", "-A"]);
    assert_index_is_clean(root, values);
    let new_files = index_files(root);
    assert_eq!(new_files, ["readme.txt"]);
    git(root, &["switch", "-q", "main"]);
}

fn set_local(root: &Path) {
    let root = WorkspaceRoot::new(root).expect("an absolute folder");
    let workspace = FolderWorkspaces::default().open(&root).expect("it opens");
    let changes = LocalChanges {
        set: [(name("order_id"), LOCAL.into())].into(),
        ..LocalChanges::default()
    };
    let changed = workspace
        .documents
        .change_locals(&environment("dev"), changes);
    changed.expect("the local value is written");
}

#[test]
fn a_secret_is_only_in_a_secret_file() {
    let app_folder = TestFolder::new("app");
    let folder = TestFolder::new("leak");
    let root = folder.path();
    repository_with_a_branch_without_pirap(root);
    let app = start(app_folder.path());
    let session = open(&app, root);
    let dev = environment("dev");
    add(&session, &dev, "api_key", LABELLED);
    answer(&session, &dev, Answer::KeepSecret);
    set_local(root);
    session.refresh();
    commit_all(root, "with Pirap");
    assert_index_is_clean(root, &[LABELLED, LOCAL]);

    add(&session, &dev, "other_key", TYPED);
    session.flush().expect("the draft is written");
    let seen = session.reveal_secret(&dev, &name("api_key"));
    assert_eq!(seen.expect("a stored secret").expose(), LABELLED);
    let copied = session.copy_secret(&dev, &name("api_key"));
    assert_eq!(copied.expect("a stored secret").expose(), LABELLED);
    session
        .switch_environment(Some(&dev), &Actor::User)
        .expect("a known Environment");
    let query = HistoryQuery {
        menu: HistoryMenu::Workspace,
        filter: HistoryFilter::default(),
        older_than: None,
        limit: 100.try_into().expect("100 is not zero"),
    };
    let history = format!("{:?}", session.history(&query, "").expect("history reads"));
    assert!(history.contains("SecretViewed") && history.contains("SecretCopied"));

    for value in [LABELLED, TYPED] {
        assert!(!history.contains(value));
        assert!(!files_that_hold(root, value).is_empty());
        assert_only_in_secret_files(root, value);
        assert!(files_that_hold(app_folder.path(), value).is_empty());
    }
    git(root, &["add", "-A"]);
    assert_index_is_clean(root, &[LABELLED, TYPED, LOCAL]);
    check_the_branch_without_pirap(root, &[LABELLED, TYPED, LOCAL]);

    session.refresh();
    let keep = VariableEdit::KeepScriptValue(name("order_id"));
    session
        .discard_draft(&dev, &Actor::User)
        .expect("discarded");
    session.edit_variable(&dev, keep).expect("a script value");
    save_now(&session, &dev);
    git(root, &["add", "-A"]);
    assert_index_is_clean(root, &[LABELLED, TYPED]);
    let yaml = git(root, &["show", ":pirap/environments/dev.yaml"]);
    assert!(support::holds(&yaml, LOCAL));
}

#[test]
fn a_kill_while_a_secret_is_written_leaks_nothing() {
    if let Some(folder) = child_folder() {
        write_secrets_until_killed(&folder);
        return;
    }
    let folder = TestFolder::new("kill");
    let root = folder.join("work");
    std::fs::create_dir_all(&root).expect("the folder is writable");
    repository_with_a_branch_without_pirap(&root);
    drop(open(&start(&folder.join("app")), &root));
    commit_all(&root, "with Pirap");
    for round in 0..20_u64 {
        let mut child = this_test_in_a_child(
            "a_kill_while_a_secret_is_written_leaks_nothing",
            folder.path(),
        )
        .spawn()
        .expect("the test program starts again");
        wait_until("the first secret", Duration::from_secs(20), || {
            !files_that_hold(&root, LABELLED).is_empty()
        });
        std::thread::sleep(Duration::from_micros(round * 700));
        child.kill().expect("the child runs");
        child.wait().expect("the child ends");
        assert_only_in_secret_files(&root, LABELLED);
        git(&root, &["add", "-A"]);
        assert_index_is_clean(&root, &[LABELLED]);
        git(&root, &["reset", "-q", "--hard"]);
        check_the_branch_without_pirap(&root, &[LABELLED]);
        std::fs::remove_file(root.join("pirap/environments/dev.secret")).ok();
        let session = open(&start(&folder.join("app")), &root);
        session
            .discard_draft(&environment("dev"), &Actor::User)
            .expect("the draft is discarded");
    }
}

fn write_secrets_until_killed(folder: &Path) {
    let session = open(&start(&folder.join("app")), &folder.join("work"));
    let dev = environment("dev");
    add(&session, &dev, "api_key", LABELLED);
    answer(&session, &dev, Answer::KeepSecret);
    for number in 0..u64::MAX {
        set(&session, &dev, "api_key", &format!("{LABELLED}-{number}"));
        session.flush().expect("the draft is written");
        save_now(&session, &dev);
    }
}

#[test]
fn a_secret_stays_until_no_other_branch_has_the_document() {
    let app_folder = TestFolder::new("app");
    let folder = TestFolder::new("shared-secret");
    let root = folder.path();
    let app = start(app_folder.path());
    let dev = environment("dev");
    let is_kept = |value| !files_that_hold(&root.join("pirap"), value).is_empty();
    repository_with_a_branch_without_pirap(root);
    let session = open(&app, root);
    for (variable, value) in [("api_key", LABELLED), ("pay_key", TYPED)] {
        add(&session, &dev, variable, value);
        answer(&session, &dev, Answer::KeepSecret);
    }
    session.close().expect("everything is written");
    drop(session);
    commit_all(root, "an Environment");
    git(root, &["switch", "-q", "-c", "other"]);

    let session = open(&app, root);
    let remove = |variable| session.edit_variable(&dev, VariableEdit::Remove(name(variable)));
    remove("api_key").expect("the variable is there");
    save_now(&session, &dev);
    assert!(is_kept(LABELLED), "main still uses it");
    let deleted = session.delete_environment(&dev, &Actor::User);
    deleted.expect("the Environment is deleted");
    assert!(is_kept(LABELLED) && is_kept(TYPED), "main still uses both");
    drop(session);
    commit_all(root, "no Environment");
    git(root, &["switch", "-q", "main"]);

    let session = open(&app, root);
    for (variable, value) in [("api_key", LABELLED), ("pay_key", TYPED)] {
        let found = session.reveal_secret(&dev, &name(variable));
        assert_eq!(found.expect("the value is kept").expose(), value);
    }
    let removed = session.edit_variable(&dev, VariableEdit::Remove(name("api_key")));
    removed.expect("the variable is there");
    save_now(&session, &dev);
    assert!(!is_kept(LABELLED) && is_kept(TYPED));
    let deleted = session.delete_environment(&dev, &Actor::User);
    deleted.expect("the Environment is deleted");
    assert!(!is_kept(TYPED));
}

const PASSWORD: &str = "blue-horse-walks-7";
const CLIENT_SECRET: &str = "green-owl-sleeps-9";
const DOOR: &str = "yellow-door-opens";

fn request_history(session: &WorkspaceSession) -> String {
    let query = HistoryQuery {
        menu: HistoryMenu::Request,
        filter: HistoryFilter::default(),
        older_than: None,
        limit: 100.try_into().expect("100 is not zero"),
    };
    format!("{:?}", session.history(&query, "").expect("history reads"))
}

fn write_the_requests_with_auth(root: &Path) {
    write(
        root,
        "pirap/collections/shop/basic.yaml",
        "pirap: 1\nname: Basic\nurl: '{{base_url}}/open/basic?door={{door}}'\n\
         auth:\n  type: basic\n  username: ann\n\
         scripts:\n  after_response: |\n    console.log(pm.response.text());\n",
    );
    write(
        root,
        "pirap/collections/shop/oauth.yaml",
        "pirap: 1\nname: OAuth\nurl: '{{base_url}}/open/oauth'\n\
         auth:\n  type: oauth2\n  grant: client_credentials\n  client_id: shop\n\
         \u{20} token_url: '{{base_url}}/oauth/token'\n",
    );
}

fn type_a_secret(session: &WorkspaceSession, document: &DocPath, slot: &str, value: &str) {
    let slot: SecretSlot = slot.parse().expect("a valid slot");
    session
        .set_secret_field(document, &slot, SecretValue::new(value))
        .expect("the field takes a secret");
    save_now(session, document);
}

#[test]
fn a_secret_from_a_script_a_login_a_cookie_and_an_auth_field_stays_out_of_git_and_history() {
    let app_folder = TestFolder::new("app");
    let folder = TestFolder::new("four-ways");
    let root = folder.path();
    repository_with_a_branch_without_pirap(root);
    let shop = Shop::open();
    write_the_requests(root, &shop);
    write_the_requests_with_auth(root);
    let session = open(&start(app_folder.path()), root);
    let dev = environment("dev");
    session
        .switch_environment(Some(&dev), &Actor::User)
        .expect("a known Environment");
    add(&session, &dev, "door", DOOR);
    save_now(&session, &dev);
    type_a_secret(&session, &request("basic"), "auth/password", PASSWORD);
    type_a_secret(
        &session,
        &request("oauth"),
        "auth/client_secret",
        CLIENT_SECRET,
    );

    let (ports, consent) = (real_ports(), FakeConsent::yes());
    let stop = Default::default();
    session
        .get_token(&ports, &request("oauth"), &Actor::User, &consent, &stop)
        .expect("the server gives a token");
    let mut printed = String::new();
    for name in [
        "sign-up",
        "log-in",
        "create-order",
        "get-order",
        "basic",
        "oauth",
    ] {
        let sent = send(&session, &ports, &request(name), &consent);
        let sent = sent.unwrap_or_else(|problem| panic!("{name}: {problem}"));
        assert!(sent.answer.status < 400, "{name}: {}", sent.answer.status);
        printed += &format!("{:?}", sent.scripts);
    }
    let received = shop.received();
    let oauth = received.last().expect("the last request arrived");
    assert_eq!(oauth.header("authorization"), format!("Bearer {LOGIN}"));
    assert!(oauth.header("cookie").contains(COOKIE));
    session.flush().expect("everything is written");

    let values = [SESSION, VISITOR, LOGIN, COOKIE, PASSWORD, CLIENT_SECRET];
    let history = request_history(&session);
    for value in values {
        assert!(
            !support::holds(history.as_bytes(), value),
            "history: {value}"
        );
        assert!(
            !support::holds(printed.as_bytes(), value),
            "console: {value}"
        );
        assert!(!files_that_hold(root, value).is_empty(), "{value} is kept");
        assert_only_in_secret_files(root, value);
        assert!(files_that_hold(app_folder.path(), value).is_empty());
    }
    let holds = |file: &str, value: &str| {
        files_that_hold(&root.join("pirap"), value).contains(&root.join("pirap").join(file))
    };
    assert!(holds("environments/dev.secret", SESSION));
    assert!(holds("collections/shop/collection.secret", VISITOR));
    assert!(holds("globals.secret", VISITOR));
    assert!(holds("collections/shop/oauth.secret", LOGIN));
    assert!(holds("cookies.secret", COOKIE));
    let order_id = ORDER_ID.to_string();
    assert!(holds("environments/dev.local", &order_id));
    git(root, &["add", "-A"]);
    assert_index_is_clean(root, &values);
    assert_index_is_clean(root, &[&order_id]);

    let keep = VariableEdit::KeepScriptValue(name("order_id"));
    session.edit_variable(&dev, keep).expect("a script value");
    save_now(&session, &dev);
    git(root, &["add", "-A"]);
    assert_index_is_clean(root, &values);
    let yaml = git(root, &["show", ":pirap/environments/dev.yaml"]);
    assert!(support::holds(&yaml, &order_id));
    commit_all(root, "with every request");
    check_the_branch_without_pirap(root, &values);
    session.refresh();

    assert!(request_history(&session).contains(DOOR), "not a secret yet");
    let label = VariableEdit::LabelSecret(name("door"));
    session
        .edit_variable(&dev, label)
        .expect("a known variable");
    save_now(&session, &dev);
    drop(session);
    let session = open(&start(app_folder.path()), root);
    let history = request_history(&session);
    assert!(history.contains("/open/basic?door=***") && !history.contains(DOOR));
    let written_before = files_that_hold(&root.join("pirap/history"), DOOR);
    assert_eq!(written_before.len(), 1, "the old entry keeps its text");
}

fn a_random_secret() -> String {
    let random = RandomState::new().build_hasher().finish();
    format!("q{random:016x}")
}

fn write_a_request_with_a_body(root: &Path, name: &str, text: &str) {
    write(
        root,
        &format!("pirap/collections/shop/{name}.yaml"),
        &format!(
            "pirap: 1\nname: {name}\nmethod: POST\nurl: http://a.test/{name}\n\
             body:\n  kind: raw\n  language: json\n  text: '{text}'\n"
        ),
    );
}

fn sent_bodies(session: &WorkspaceSession) -> Vec<String> {
    let query = HistoryQuery {
        menu: HistoryMenu::Request,
        filter: HistoryFilter::default(),
        older_than: None,
        limit: 100.try_into().expect("100 is not zero"),
    };
    let page = session.history(&query, "").expect("history reads");
    let opened = page.newest_first.iter().map(|entry| {
        let of = HistoryCursor {
            at: entry.stamp.at,
            id: entry.stamp.id,
        };
        let bodies = session.history_bodies(of).expect("the entry opens");
        format!("{:?}", bodies.expect("the bodies are kept"))
    });
    opened.collect()
}

#[test]
fn a_secret_in_a_body_is_in_no_file_of_history_also_across_the_cut() {
    let app_folder = TestFolder::new("app");
    let folder = TestFolder::new("bodies");
    let root = folder.path();
    repository_with_a_branch_without_pirap(root);
    write(
        root,
        "pirap/collections/shop/collection.yaml",
        "pirap: 1\nname: Shop\n",
    );
    write_a_request_with_a_body(root, "short", r#"{"note":"{{door}}","page":"kept-2"}"#);
    write_a_request_with_a_body(root, "login", r#"{"user":"kept-ann"}"#);
    write_a_request_with_a_body(root, "answered-long", r#"{"page":"kept-3"}"#);
    let across_the_cut = |secret: &str| {
        let secrets = format!("{secret} ").repeat(15_000);
        format!("{}{secrets}", "kept ".repeat(190_000))
    };
    write_a_request_with_a_body(root, "sent-long", &across_the_cut("{{door}}"));
    let session = open(&start(app_folder.path()), root);
    let dev = environment("dev");
    session
        .switch_environment(Some(&dev), &Actor::User)
        .expect("a known Environment");
    let (door, token) = (a_random_secret(), a_random_secret());
    add(&session, &dev, "door", &door);
    session
        .edit_variable(&dev, VariableEdit::LabelSecret(name("door")))
        .expect("a known variable");
    save_now(&session, &dev);

    let (echoed, given) = (door.clone(), token.clone());
    let long = across_the_cut(&door);
    let sender = FakeSender::new(move |order, _| {
        let answer = if order.url.ends_with("/login") {
            format!(r#"{{"access_token":"{given}","name":"kept-bob"}}"#)
        } else if order.url.ends_with("/answered-long") {
            long.clone()
        } else {
            format!(r#"{{"echo":{{"deep":["{echoed}"]}},"name":"kept-bob"}}"#)
        };
        let json = [("Content-Type", "application/json")];
        Ok(answer_to(order, 200, &json, answer))
    });
    let sender = Arc::new(sender);
    let ports = SendPorts {
        sender: sender.clone(),
        ..real_ports()
    };
    let consent = FakeConsent::yes();
    let send_now = |name: &str| {
        let sent = send(&session, &ports, &request(name), &consent);
        sent.unwrap_or_else(|problem| panic!("{name}: {problem}"));
    };
    send_now("short");
    send_now("login");
    send_now("answered-long");
    send_now("sent-long");
    session.flush().expect("everything is written");

    let sent = sender.orders().into_iter().filter(|order| {
        matches!(&order.payload, Payload::Bytes { bytes, .. } if support::holds(bytes, &door))
    });
    assert_eq!(sent.count(), 2, "the secret was really sent");
    let opened = sent_bodies(&session);
    assert_eq!(opened.len(), 4);
    assert!(opened.iter().all(|bodies| bodies.contains("kept")));
    let cut = opened.iter().filter(|text| text.contains("is_cut: true"));
    assert_eq!(cut.count(), 2);
    let history = root.join("pirap/history");
    for value in [&door, &token] {
        for piece in [&value[..], &value[..8]] {
            let found = files_that_hold(&history, piece);
            assert!(found.is_empty(), "{piece} is in {found:?}");
            assert!(opened.iter().all(|bodies| !bodies.contains(piece)));
        }
    }
}

#[test]
fn a_broken_list_of_certificate_files_that_was_kept_aside_stops_no_save() {
    let folder = TestFolder::new("broken-certificates");
    let root = folder.join("shop");
    let collection = "pirap: 1\nclient_certificates:\n- {id: c1, host: pay.test, kind: pfx}\n";
    write(&root, "pirap/collections/shop/collection.yaml", collection);
    write(
        &root,
        "pirap/collections/shop/list.yaml",
        "pirap: 1\nurl: http://a.test\n",
    );
    let broken = "certificates: [/keys/made-up";
    write(&root, "pirap/collections/shop/certificates.local", broken);
    write(folder.path(), "pay.p12", "made-up");
    let app = start(&folder.join("app"));
    let session = open(&app, &root);
    let shop: DocPath = "collections/shop/collection.yaml".parse().expect("a path");
    let row = CertificateId::parse("c1").expect("an id");
    session
        .choose_certificate_file(&shop, &row, CertificatePart::Pfx, &folder.join("pay.p12"))
        .expect("the file is chosen");
    assert_eq!(files_that_hold(&root, broken).len(), 1);

    let session = open(&start(&folder.join("app")), &root);
    let move_it = |document: &mut Document| {
        if let Document::Request(request) = document {
            request.url = "http://b.test".to_owned();
        }
    };
    session
        .edit_document(&request("list"), move_it)
        .expect("the request is edited");
    save_now(&session, &request("list"));
}
