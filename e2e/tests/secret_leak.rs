mod support;

use std::path::Path;
use std::time::Duration;

use pirap_application::VariableEdit;
use pirap_application::ports::{HistoryQuery, LocalChanges, Workspaces};
use pirap_application::save_guard::Answer;
use pirap_domain::{Actor, HistoryFilter, HistoryMenu, WorkspaceRoot};
use pirap_store::FolderWorkspaces;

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
        set: [(name("order_id"), LOCAL.to_owned())].into(),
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
