mod support;

use std::fs;
use std::time::Duration;

use pirap_application::session::WorkspaceSession;
use pirap_application::{RowValue, VariableEdit};
use pirap_domain::{BranchKey, DocPath};

use support::{
    TestFolder, add, commit_all, environment, files_below, git, hashes_below, name, open, save_now,
    set, start, wait_until, write,
};

const DOCUMENTS: usize = 500;
const ROUNDS: usize = 20;

fn time_to_follow() -> Duration {
    let is_a_shared_machine = std::env::var_os("CI").is_some();
    Duration::from_secs(if is_a_shared_machine { 10 } else { 1 })
}

fn write_documents(folder: &std::path::Path, value: &str) {
    for number in 0..DOCUMENTS {
        let file = format!("pirap/environments/env-{number:03}.yaml");
        let text = format!("pirap: 1\nvariables:\n- name: where\n  value: {value}-{number}\n");
        write(folder, &file, &text);
    }
}

fn value_of(session: &WorkspaceSession, path: &DocPath) -> Option<String> {
    let view = session.document(path)?;
    match &view.rows.first()?.value {
        RowValue::Plain(text) => Some(text.clone()),
        RowValue::FromScript(_) | RowValue::Secret { .. } => None,
    }
}

fn is_on(session: &WorkspaceSession, branch: &str) -> bool {
    let wanted: BranchKey = format!("branch:{branch}").parse().expect("a branch");
    session.overview().head.branch == wanted
}

#[test]
fn the_screen_follows_the_branch_and_no_draft_is_lost() {
    let app_folder = TestFolder::new("app");
    let folder = TestFolder::new("switch");
    let root = folder.path();
    git(root, &["init", "-q", "-b", "main"]);
    write(root, "src/main.rs", "fn main() {}\n");
    write(root, ".gitignore", "target/\n");
    write_documents(root, "main");
    let app = start(app_folder.path());
    drop(open(&app, root));
    commit_all(root, "main");
    git(root, &["switch", "-q", "-c", "feature"]);
    write_documents(root, "feature");
    commit_all(root, "feature");
    git(root, &["switch", "-q", "main"]);

    let session = open(&app, root);
    let (drafted, plain) = (environment("env-000"), environment("env-499"));
    set(&session, &drafted, "where", "typed on main");
    add(&session, &drafted, "api_key", "typed-secret");
    session.flush().expect("the draft is written");
    let drafts = hashes_below(&root.join("pirap/drafts"));
    assert!(!drafts.is_empty());
    let user_files = [".gitignore", "src/main.rs"].map(|file| fs::read(root.join(file)).ok());

    for round in 0..ROUNDS {
        for (branch, draft) in [("feature", None), ("main", Some("typed on main"))] {
            git(root, &["switch", "-q", branch]);
            let took = wait_until("the new branch", time_to_follow(), || {
                let first = draft.map_or_else(|| format!("{branch}-0"), str::to_owned);
                is_on(&session, branch)
                    && value_of(&session, &plain) == Some(format!("{branch}-499"))
                    && value_of(&session, &drafted) == Some(first)
            });
            eprintln!("round {round} to {branch}: {took:?}");
            assert_eq!(hashes_below(&root.join("pirap/drafts")), drafts);
        }
    }
    let after = [".gitignore", "src/main.rs"].map(|file| fs::read(root.join(file)).ok());
    assert_eq!(after, user_files);
    assert_eq!(git(root, &["status", "--porcelain"]), b"");
}

#[test]
fn pirap_changes_nothing_in_the_repository() {
    let app_folder = TestFolder::new("app");
    let folder = TestFolder::new("read-only");
    let root = folder.path();
    git(root, &["init", "-q", "-b", "main"]);
    git(root, &["config", "maintenance.auto", "false"]);
    write(root, "notes.txt", "mine\n");
    write_documents(root, "main");
    let app = start(app_folder.path());
    drop(open(&app, root));
    commit_all(root, "main");
    git(root, &["branch", "other"]);

    let before = hashes_below(&root.join(".git"));
    let outside = |root: &std::path::Path| {
        let mut files = files_below(root);
        files.retain(|path| {
            !path.starts_with(root.join("pirap")) && !path.starts_with(root.join(".git"))
        });
        files
            .into_iter()
            .map(|path| (path.clone(), fs::read(path).ok()))
            .collect::<Vec<_>>()
    };
    let outside_before = outside(root);
    let session = open(&app, root);
    let path = environment("env-000");
    set(&session, &path, "where", "changed");
    save_now(&session, &path);
    let rename = VariableEdit::Rename {
        from: name("where"),
        to: name("place"),
    };
    session.edit_variable(&path, rename).expect("a free name");
    session.flush().expect("the draft is written");
    session.branch_panel().expect("the branches are readable");
    session
        .commits(0, 200.try_into().expect("200 is not zero"))
        .expect("the commits are readable");
    session.refresh();
    drop(session);
    assert_eq!(hashes_below(&root.join(".git")), before);
    assert_eq!(outside(root), outside_before);
}

#[test]
fn the_panel_asks_to_commit_the_ignore_line_before_a_switch() {
    let app_folder = TestFolder::new("app");
    let folder = TestFolder::new("ignore-line");
    let root = folder.path();
    git(root, &["init", "-q", "-b", "main"]);
    write(root, ".gitignore", "target/\n");
    commit_all(root, "main");
    git(root, &["switch", "-q", "-c", "other"]);
    write(root, ".gitignore", "build/\n");
    commit_all(root, "other");
    git(root, &["switch", "-q", "main"]);

    let session = open(&start(app_folder.path()), root);
    let must_commit = || {
        let panel = session.branch_panel().expect("the branches are readable");
        panel.must_commit_ignore_line
    };
    assert!(must_commit());
    let switch = std::process::Command::new("git")
        .args(["switch", "-q", "other"])
        .current_dir(root)
        .output()
        .expect("git is installed");
    assert!(!switch.status.success(), "git keeps the changed file");
    commit_all(root, "ignore what Pirap keeps to itself");
    assert!(!must_commit());
    git(root, &["switch", "-q", "other"]);
}
