#![expect(clippy::unwrap_used, reason = "a failed step of a test should stop it")]

mod files;

use std::collections::BTreeSet;
use std::fs::{self, File, Permissions};
use std::io;
use std::num::NonZeroU32;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::channel;
use std::thread;
use std::time::Duration;

use files::{
    FailingFolderSync, FullDisk, READY, Running, StallAtWrite, branch, dev, environment, git,
    is_in_index, mode, new_repository, open, open_on, path, private_files_in_index, role, root,
    save, save_with_secret, say, secret, snapshot, temporary, token, write,
};
use pirap_application::ports::{
    AppStore, AppStoreError, DiscardedDraft, DocumentStore, FoundFile, LocalChanges, PrivateFiles,
    SaveRequest, SecretChanges, SettingsProblem, StoreError, WatchEvent, Workspaces,
};
use pirap_application::save_guard;
use pirap_domain::{
    ContentHash, Document, Draft, FormatVersion, Globals, ImportKind, LocalValue, Reach,
    ScriptValue, SecretMap, SecretValue, Settings, TabMenu, TabSet, Theme, Timestamp, VarName,
    VariableValue, WorkspaceRoot, WorkspaceState,
};
use pirap_store::{AppFolder, Disk, FileOptions, FolderWorkspaces, RealDisk, WorkspaceFiles};

const LARGE: usize = 300_000;
const COUNTS_OF_ONE_PROCESS: usize = 40;

#[test]
fn child() {
    let Some((role, folder)) = role() else {
        return;
    };
    match role.as_str() {
        "stall in yaml" => {
            let documents = open_on(&folder, StallAtWrite::number(2)).documents;
            let base = documents.load(&dev()).unwrap().hash;
            let _ = documents.save(save_with_secret("new", "new-secret", Some(base)));
        }
        "stall in secret" => {
            let documents = open_on(&folder, StallAtWrite::number(1)).documents;
            let base = documents.load(&dev()).unwrap().hash;
            let _ = documents.save(save_with_secret("new", "new-secret", Some(base)));
        }
        "save forever" => {
            let documents = open(&folder).documents;
            let mut base = documents.load(&dev()).unwrap().hash;
            say(READY);
            loop {
                for letter in ["a", "b"] {
                    let large = letter.repeat(LARGE);
                    base = documents
                        .save(save_with_secret(&large, &large, Some(base)))
                        .unwrap();
                }
            }
        }
        "count" => {
            let documents = open(&folder).documents;
            for _ in 0..COUNTS_OF_ONE_PROCESS {
                while !count_once(&documents) {}
            }
        }
        other => panic!("no role {other}"),
    }
}

fn count_once(documents: &dyn DocumentStore) -> bool {
    let loaded = documents.load(&dev()).unwrap();
    let count: usize = plain_value(&loaded.document).parse().unwrap();
    match documents.save(save(&(count + 1).to_string(), Some(loaded.hash))) {
        Ok(_) => true,
        Err(StoreError::Conflict { .. }) => false,
        Err(error) => panic!("{error}"),
    }
}

fn plain_value(document: &Document) -> &str {
    match &document.variables()[0].value {
        VariableValue::Plain(value) => value,
        VariableValue::Secret => panic!("base_url is plain"),
    }
}

fn files_in(folder: &Path) -> usize {
    fs::read_dir(folder).map_or(0, Iterator::count)
}

#[test]
fn a_document_comes_back_with_its_secrets_and_local_values() {
    let folder = temporary();
    let documents = open(folder.path()).documents;
    documents
        .save(save_with_secret("http://localhost", "hunter2", None))
        .unwrap();
    let order_id = VarName::parse("order_id").unwrap();
    documents
        .change_locals(
            &dev(),
            LocalChanges {
                set: [(order_id.clone(), "007".into())].into(),
                ..LocalChanges::default()
            },
        )
        .unwrap();

    let loaded = open(folder.path()).documents.load(&dev()).unwrap();
    assert_eq!(loaded.document, environment("http://localhost"));
    assert_eq!(loaded.secrets, secret("hunter2"));
    assert_eq!(loaded.locals[&order_id].text(), "007");

    let environments = folder.path().join("pirap/environments");
    let yaml = fs::read_to_string(environments.join("dev.yaml")).unwrap();
    assert_eq!(
        yaml,
        "pirap: 1\nvariables:\n- name: base_url\n  value: http://localhost\n- name: api_token\n  secret: true\n"
    );
    assert_eq!(loaded.hash, ContentHash::of(yaml.as_bytes()));
    assert_eq!(mode(&environments.join("dev.secret")), 0o600);
    assert_eq!(mode(&environments.join("dev.local")), 0o600);
    assert_eq!(files_in(&folder.path().join("pirap/.state/tmp")), 0);
}

#[test]
fn a_local_value_that_is_json_is_named_beside_the_values_and_every_value_is_text() {
    let folder = temporary();
    let documents = open(folder.path()).documents;
    documents.save(save("a", None)).unwrap();
    let [count, code] = ["count", "code"].map(|name| VarName::parse(name).unwrap());
    let set = |name: &VarName, value: ScriptValue| {
        let changes = LocalChanges {
            set: [(name.clone(), value.into())].into(),
            ..LocalChanges::default()
        };
        documents.change_locals(&dev(), changes).unwrap();
    };
    let file = folder.path().join("pirap/environments/dev.local");
    let text = || fs::read_to_string(&file).unwrap();
    let count_on_disk = || documents.load(&dev()).unwrap().locals[&count].clone();

    set(&code, ScriptValue::Text("007".to_owned()));
    let only_text = "pirap: 1\nvalues:\n  code: \"007\"\n";
    assert_eq!(text(), only_text);
    set(&count, ScriptValue::Json("5".to_owned()));
    assert_eq!(
        text(),
        "pirap: 1\nvalues:\n  code: \"007\"\n  count: \"5\"\njson:\n- count\n"
    );
    assert_eq!(count_on_disk(), ScriptValue::Json("5".to_owned()).into());
    set(&count, ScriptValue::Text("5".to_owned()));
    assert_eq!(count_on_disk(), ScriptValue::Text("5".to_owned()).into());
    assert!(!text().contains("json"));

    fs::write(&file, format!("{only_text}json:\n- gone\n")).unwrap();
    let locals = documents.load(&dev()).unwrap().locals;
    assert_eq!(locals, [(code, "007".into())].into());
}

#[test]
fn what_a_script_had_reached_is_kept_beside_its_value_and_read_again() {
    let folder = temporary();
    let documents = open(folder.path()).documents;
    documents.save(save("a", None)).unwrap();
    let change = |name: &str, reach: Reach| {
        let value = ScriptValue::from("1");
        let name = VarName::parse(name).unwrap();
        let changes = LocalChanges {
            set: [(name, LocalValue { value, reach })].into(),
            ..LocalChanges::default()
        };
        documents.change_locals(&dev(), changes).unwrap();
    };
    change("learned", Reach::Private);
    change("made", Reach::NothingPrivate);
    change("older", Reach::Unknown);
    let file = folder.path().join("pirap/environments/dev.local");
    assert_eq!(
        fs::read_to_string(&file).unwrap(),
        "pirap: 1\nvalues:\n  learned: \"1\"\n  made: \"1\"\n  older: \"1\"\nprivate:\n- learned\nharmless:\n- made\n"
    );
    let reaches = || {
        let locals = open(folder.path()).documents.load(&dev()).unwrap().locals;
        let reaches = locals
            .into_iter()
            .map(|(name, local)| (name.to_string(), local.reach));
        reaches.collect::<Vec<_>>()
    };
    let of = |learned, made| {
        [
            ("learned", learned),
            ("made", made),
            ("older", Reach::Unknown),
        ]
        .map(|(name, reach)| (name.to_owned(), reach))
        .to_vec()
    };
    assert_eq!(reaches(), of(Reach::Private, Reach::NothingPrivate));
    change("made", Reach::Private);
    assert_eq!(reaches(), of(Reach::Private, Reach::Private));
}

#[test]
fn removing_the_last_secret_removes_the_file() {
    let folder = temporary();
    let documents = open(folder.path()).documents;
    let hash = documents.save(save_with_secret("a", "s", None)).unwrap();
    let file = folder.path().join("pirap/environments/dev.secret");
    assert!(file.exists());
    let mut request = save("b", Some(hash));
    request.secrets.remove.insert(token());
    documents.save(request).unwrap();
    assert!(!file.exists());
    assert!(documents.load(&dev()).unwrap().secrets.is_empty());
}

#[test]
fn a_loose_secret_file_is_closed_when_it_is_read() {
    let folder = temporary();
    let documents = open(folder.path()).documents;
    documents.save(save("a", None)).unwrap();
    let file = folder.path().join("pirap/environments/dev.secret");
    write(&file, "secrets: {variables/api_token: typed}\n");
    assert_ne!(mode(&file), 0o600);
    assert_eq!(documents.load(&dev()).unwrap().secrets, secret("typed"));
    assert_eq!(mode(&file), 0o600);
}

#[test]
fn a_changed_file_is_a_conflict_and_nothing_is_written() {
    let folder = temporary();
    let documents = open(folder.path()).documents;
    let first = documents.save(save("a", None)).unwrap();
    let file = folder.path().join("pirap/environments/dev.yaml");
    write(&file, "pirap: 1\nvariables: []\n");
    let theirs = ContentHash::of(&fs::read(&file).unwrap());
    let before = snapshot(folder.path());
    for base in [None, Some(first)] {
        assert_eq!(
            documents.save(save_with_secret("b", "hunter2", base)),
            Err(StoreError::Conflict {
                path: dev(),
                on_disk: Some(theirs)
            })
        );
    }
    assert!(matches!(
        documents.delete(&dev(), &first, PrivateFiles::Remove),
        Err(StoreError::Conflict { .. })
    ));
    assert_eq!(snapshot(folder.path()), before);

    fs::remove_file(&file).unwrap();
    let gone = StoreError::Conflict {
        path: dev(),
        on_disk: None,
    };
    assert_eq!(documents.save(save("b", Some(theirs))), Err(gone));
    assert!(matches!(
        documents.load(&dev()),
        Err(StoreError::NotFound(_))
    ));
}

#[test]
fn a_file_keeps_the_permissions_the_user_gave_it() {
    use std::os::unix::fs::PermissionsExt;
    let folder = temporary();
    let documents = open(folder.path()).documents;
    let hash = documents.save(save("a", None)).unwrap();
    let file = folder.path().join("pirap/environments/dev.yaml");
    fs::set_permissions(&file, fs::Permissions::from_mode(0o640)).unwrap();
    documents.save(save("b", Some(hash))).unwrap();
    assert_eq!(mode(&file), 0o640);
}

#[test]
fn a_save_never_replaces_a_read_only_yaml_file() {
    let folder = temporary();
    let documents = open(folder.path()).documents;
    let base = documents.save(save_with_secret("a", "old", None)).unwrap();
    let file = folder.path().join("pirap/environments/dev.yaml");
    let set_mode = |mode| fs::set_permissions(&file, Permissions::from_mode(mode)).unwrap();
    set_mode(0o444);
    let before = snapshot(folder.path());
    let refused = documents.save(save_with_secret("b", "new", Some(base)));
    let real_file = file.canonicalize().unwrap();
    assert_eq!(refused, Err(StoreError::Permission(real_file)));
    assert_eq!(snapshot(folder.path()), before);

    let only_the_secret = documents.save(save_with_secret("a", "new", Some(base)));
    assert_eq!(only_the_secret, Ok(base), "the YAML is not written");
    assert_eq!(mode(&file), 0o444);
    set_mode(0o644);
    documents.save(save("b", Some(base))).unwrap();
}

#[test]
fn deleting_takes_the_files_beside_it_and_the_empty_folder() {
    let folder = temporary();
    let documents = open(folder.path()).documents;
    let hash = documents.save(save_with_secret("a", "s", None)).unwrap();
    documents
        .delete(&dev(), &hash, PrivateFiles::Remove)
        .unwrap();
    assert!(!folder.path().join("pirap/environments").exists());
    assert!(folder.path().join("pirap/.gitignore").exists());
}

#[test]
fn the_list_has_every_document_and_names_what_it_skips() {
    let folder = temporary();
    let pirap = folder.path().join("pirap");
    for file in [
        "workspace.yaml",
        "globals.yaml",
        "packages.lock.yaml",
        "collections/orders/collection.yaml",
        "collections/orders/create.yaml",
        "collections/orders/refunds/folder.yaml",
        "collections/orders/create.secret",
        "environments/dev.yaml",
        "environments/dev.local",
        "environments/.hidden.yaml",
        "environments/notes.txt",
        "environments/deep/dev.yaml",
        "environments/x.secret.yaml",
        "drafts/main/environments/dev.yaml",
    ] {
        write(&pirap.join(file), "{}\n");
    }
    symlink("dev.yaml", pirap.join("environments/link.yaml")).unwrap();
    let listing = open(folder.path()).documents.list().unwrap();
    let documents: Vec<&str> = listing.documents.iter().map(|d| d.as_str()).collect();
    assert_eq!(
        documents,
        [
            "collections/orders/collection.yaml",
            "collections/orders/create.yaml",
            "collections/orders/refunds/folder.yaml",
            "environments/dev.yaml",
            "globals.yaml",
            "workspace.yaml",
        ]
    );
    let skipped: Vec<&str> = listing.skipped.iter().map(|s| s.file.as_str()).collect();
    assert_eq!(
        skipped,
        [
            "environments/deep/dev.yaml",
            "environments/link.yaml",
            "environments/x.secret.yaml",
        ]
    );
}

#[test]
fn a_kill_inside_the_yaml_leaves_the_old_file_and_the_new_secret() {
    let folder = temporary();
    let documents = open(folder.path()).documents;
    let hash = documents
        .save(save_with_secret("old", "old-secret", None))
        .unwrap();
    let mut child = Running::start("stall in yaml", folder.path());
    child.wait_until_ready();
    child.kill();
    let temporary_files = folder.path().join("pirap/.state/tmp");
    assert_eq!(files_in(&temporary_files), 1);

    let loaded = documents.load(&dev()).unwrap();
    assert_eq!(loaded.document, environment("old"));
    assert_eq!(loaded.hash, hash);
    assert_eq!(loaded.secrets, secret("new-secret"));

    let documents = open(folder.path()).documents;
    assert_eq!(files_in(&temporary_files), 0);
    documents.save(save("new", Some(hash))).unwrap();
}

#[test]
fn a_kill_inside_a_secret_never_reaches_git() {
    let folder = temporary();
    new_repository(folder.path());
    git(folder.path(), &["branch", "never-had-pirap"]);
    let documents = open(folder.path()).documents;
    documents
        .save(save_with_secret("old", "old-secret", None))
        .unwrap();
    git(folder.path(), &["add", "-A"]);
    git(folder.path(), &["commit", "--quiet", "-m", "pirap"]);

    let mut child = Running::start("stall in secret", folder.path());
    child.wait_until_ready();
    child.kill();
    let temporary_files = folder.path().join("pirap/.state/tmp");
    let leftover = fs::read_dir(&temporary_files).unwrap().next().unwrap();
    assert_eq!(mode(&leftover.unwrap().path()), 0o600);
    assert_eq!(
        documents.load(&dev()).unwrap().secrets,
        secret("old-secret")
    );

    for name in ["main", "never-had-pirap"] {
        git(folder.path(), &["switch", "--quiet", name]);
        assert_eq!(private_files_in_index(folder.path()), [""; 0]);
        for text in ["old-secret", "new-sec"] {
            assert!(!is_in_index(folder.path(), text));
        }
    }
    assert_eq!(files_in(&temporary_files), 1);
    git(folder.path(), &["switch", "--quiet", "main"]);
    let documents = open(folder.path()).documents;
    assert_eq!(files_in(&temporary_files), 0);
    assert_eq!(
        documents.load(&dev()).unwrap().secrets,
        secret("old-secret")
    );
}

#[test]
fn a_kill_at_any_moment_leaves_whole_files() {
    let folder = temporary();
    let documents = open(folder.path()).documents;
    documents
        .save(save_with_secret("start", "start", None))
        .unwrap();
    for round in 0_u64..12 {
        let mut child = Running::start("save forever", folder.path());
        child.wait_until_ready();
        let until = std::time::Instant::now() + std::time::Duration::from_micros(round * 1_700);
        while std::time::Instant::now() < until {
            std::hint::spin_loop();
        }
        child.kill();
        let loaded = documents.load(&dev()).unwrap();
        let is_whole = |text: &str| {
            text == "start" || ["a", "b"].iter().any(|letter| text == letter.repeat(LARGE))
        };
        assert!(is_whole(plain_value(&loaded.document)));
        assert!(is_whole(loaded.secrets[&token()].expose()));
    }
}

#[test]
fn two_processes_never_overwrite_each_other() {
    let folder = temporary();
    let documents = open(folder.path()).documents;
    documents.save(save("0", None)).unwrap();
    let children = [(); 2].map(|()| Running::start("count", folder.path()));
    for child in children {
        child.finish();
    }
    let loaded = documents.load(&dev()).unwrap();
    assert_eq!(
        plain_value(&loaded.document),
        (2 * COUNTS_OF_ONE_PROCESS).to_string()
    );
}

#[test]
fn a_full_disk_changes_nothing() {
    let folder = temporary();
    let disk = Arc::new(FullDisk::default());
    let documents = open_on(folder.path(), disk.clone()).documents;
    let hash = documents.save(save_with_secret("a", "s", None)).unwrap();
    let before = snapshot(folder.path());
    disk.set_full(true);
    for request in [
        save("b", Some(hash)),
        save_with_secret("b", "t", Some(hash)),
    ] {
        assert_eq!(documents.save(request), Err(StoreError::DiskFull));
    }
    assert_eq!(snapshot(folder.path()), before);
    disk.set_full(false);
    assert!(documents.save(save("b", Some(hash))).is_ok());
}

#[test]
fn a_workspace_opens_for_reading_while_the_disk_is_full() {
    let folder = temporary();
    open(folder.path()).documents.save(save("a", None)).unwrap();
    fs::remove_file(folder.path().join("pirap/.gitignore")).unwrap();
    let disk = Arc::new(FullDisk::default());
    disk.set_full(true);
    let documents = open_on(folder.path(), disk).documents;
    assert_eq!(documents.load(&dev()).unwrap().document, environment("a"));
    let draft = draft("branch:main", "x");
    assert_eq!(
        documents.save_draft(&draft, &secret("s")),
        Err(StoreError::DiskFull)
    );
}

#[test]
fn a_link_never_leads_a_write_out_of_the_workspace() {
    for link in [
        "pirap",
        "pirap/.state",
        "pirap/environments",
        "pirap/environments/dev.secret",
        "pirap/environments/dev.yaml",
        "pirap/.gitignore",
        "pirap/.state/tmp",
        "pirap/.state/tmp.lock",
        "pirap/.state/documents.lock",
    ] {
        let folder = temporary();
        let outside = temporary();
        write(&outside.path().join("file"), "theirs");
        let is_file = link.contains("/dev.") || link.contains(".git");
        let target = if link.ends_with(".lock") {
            outside.path().join("made")
        } else if is_file {
            outside.path().join("file")
        } else {
            outside.path().to_owned()
        };
        let link = folder.path().join(link);
        fs::create_dir_all(link.parent().unwrap()).unwrap();
        symlink(&target, &link).unwrap();
        if link.ends_with("tmp.lock") {
            fs::create_dir(link.with_extension("")).unwrap();
        }
        let before = snapshot(outside.path());
        let saved = WorkspaceFiles::open(&root(folder.path()), FileOptions::default())
            .and_then(|files| files.documents.save(save_with_secret("a", "hunter2", None)));
        assert!(matches!(saved, Err(StoreError::Symlink(_))), "{saved:?}");
        assert_eq!(snapshot(outside.path()), before, "{}", link.display());
    }
}

#[test]
fn a_folder_among_the_temporary_files_does_not_stop_the_workspace() {
    let folder = temporary();
    let temporary_files = folder.path().join("pirap/.state/tmp");
    write(&temporary_files.join("folder/theirs"), "x");
    write(&temporary_files.join("left"), "x");
    open(folder.path());
    assert!(temporary_files.join("folder/theirs").exists());
    assert!(!temporary_files.join("left").exists());
}

#[test]
fn a_workspace_that_was_moved_away_is_not_created_again() {
    let folder = temporary();
    let work = folder.path().join("work");
    fs::create_dir(&work).unwrap();
    let documents = open(&work).documents;
    fs::rename(&work, folder.path().join("moved")).unwrap();
    assert!(matches!(
        documents.save(save("a", None)),
        Err(StoreError::NotFound(_))
    ));
    assert!(!work.exists());
}

const OUTER: &str =
    "/pirap/**/*.secret\n/pirap/**/*.local\n/pirap/history/\n/pirap/drafts/\n/pirap/.state/\n";

fn fill_private_places(workspace: &Path) {
    let files = open(workspace);
    let _ = files.documents.save(save_with_secret("a", "hunter2", None));
    let locals = LocalChanges {
        set: [(VarName::parse("x").unwrap(), "local".into())].into(),
        ..LocalChanges::default()
    };
    let _ = files.documents.change_locals(&dev(), locals);
    files
        .documents
        .save_draft(&draft("branch:main", "x"), &secret("hunter2"))
        .unwrap();
    files
        .documents
        .save_state(&WorkspaceState::default())
        .unwrap();
    write(&workspace.join("pirap/cookies.secret"), "hunter2");
    write(&workspace.join("pirap/history/00000001.jsonl"), "hunter2");
}

#[test]
fn only_missing_lines_are_added_to_the_users_gitignore() {
    let complete = format!("target/\n{OUTER}");
    for (before, after) in [
        (None, OUTER.to_owned()),
        (Some("target/\n"), complete.clone()),
        (Some("target/"), complete.clone()),
        (
            Some("target/\r\nx\r\n"),
            format!("target/\r\nx\r\n{}", OUTER.replace('\n', "\r\n")),
        ),
        (Some(complete.as_str()), complete.clone()),
    ] {
        let folder = temporary();
        new_repository(folder.path());
        write(&folder.path().join("README.md"), "theirs");
        let ignore = folder.path().join(".gitignore");
        if let Some(before) = before {
            write(&ignore, before);
        }
        for _ in 0..2 {
            fill_private_places(folder.path());
            assert_eq!(fs::read_to_string(&ignore).unwrap(), after);
        }
        assert_eq!(private_files_in_index(folder.path()), [""; 0]);
        assert!(!is_in_index(folder.path(), "hunter2"));
        assert_eq!(
            git(folder.path(), &["ls-files"]),
            ".gitignore\nREADME.md\npirap/environments/dev.yaml\n"
        );
    }
}

#[test]
fn a_folder_without_git_gets_only_the_inner_file() {
    let folder = temporary();
    fill_private_places(folder.path());
    assert!(!folder.path().join(".gitignore").exists());
    new_repository(folder.path());
    assert_eq!(private_files_in_index(folder.path()), [""; 0]);
}

#[test]
fn a_workspace_inside_a_larger_repository_is_protected() {
    let folder = temporary();
    new_repository(folder.path());
    let workspace = folder.path().join("services/[api] #1 !งาน");
    fs::create_dir_all(&workspace).unwrap();
    write(&folder.path().join("other/user.secret"), "not ours");
    fill_private_places(&workspace);
    assert!(!workspace.join(".gitignore").exists());
    let inner = workspace.join("pirap/.gitignore");
    let kept = fs::read(&inner).unwrap();
    for is_inner_there in [true, false] {
        if !is_inner_there {
            fs::remove_file(&inner).unwrap();
        }
        let private = private_files_in_index(folder.path());
        assert_eq!(private, ["other/user.secret"], "{is_inner_there}");
        assert!(!is_in_index(folder.path(), "hunter2"));
    }
    fs::write(&inner, kept).unwrap();
}

#[test]
fn a_linked_worktree_is_protected_by_itself() {
    let folder = temporary();
    let main = folder.path().join("main");
    let linked = folder.path().join("linked");
    new_repository(&main);
    let arguments = ["worktree", "add", "--quiet", "-b", "side"];
    git(
        &main,
        &[&arguments[..], &[linked.to_str().unwrap()]].concat(),
    );
    fill_private_places(&linked);
    assert_eq!(
        fs::read_to_string(linked.join(".gitignore")).unwrap(),
        OUTER
    );
    assert!(!main.join(".gitignore").exists());
    assert_eq!(private_files_in_index(&linked), [""; 0]);
}

#[test]
fn both_layers_hold_on_a_branch_that_never_had_pirap() {
    let folder = temporary();
    new_repository(folder.path());
    git(folder.path(), &["branch", "never-had-pirap"]);
    fill_private_places(folder.path());
    git(folder.path(), &["add", "-A"]);
    git(folder.path(), &["commit", "--quiet", "-m", "pirap"]);
    git(folder.path(), &["switch", "--quiet", "never-had-pirap"]);
    assert!(!folder.path().join(".gitignore").exists());
    assert_eq!(private_files_in_index(folder.path()), [""; 0]);
    git(folder.path(), &["clean", "--quiet", "-fdX"]);

    let files = open(folder.path());
    fs::remove_dir_all(folder.path().join("pirap")).unwrap();
    fs::remove_file(folder.path().join(".gitignore")).unwrap();
    files
        .documents
        .save_draft(&draft("branch:main", "x"), &secret("hunter2"))
        .unwrap();
    assert!(!folder.path().join(".gitignore").exists());
    assert_eq!(private_files_in_index(folder.path()), [""; 0]);
}

#[test]
fn a_save_on_a_branch_without_the_lines_adds_them_there() {
    let folder = temporary();
    new_repository(folder.path());
    let documents = open(folder.path()).documents;
    let ignore = folder.path().join(".gitignore");
    fs::remove_file(&ignore).unwrap();
    documents.save(save("a", None)).unwrap();
    assert_eq!(fs::read_to_string(&ignore).unwrap(), OUTER);
}

#[test]
fn a_full_disk_leaves_the_users_gitignore_whole() {
    let folder = temporary();
    new_repository(folder.path());
    open(folder.path());
    let ignore = folder.path().join(".gitignore");
    write(&ignore, "target/\n");
    let disk = Arc::new(FullDisk::default());
    disk.set_full(true);
    open_on(folder.path(), disk);
    assert_eq!(fs::read_to_string(&ignore).unwrap(), "target/\n");
}

#[test]
fn an_exception_of_the_user_does_not_open_the_inner_layer() {
    let folder = temporary();
    new_repository(folder.path());
    fill_private_places(folder.path());
    for file in [".gitignore", "pirap/.gitignore"] {
        let file = folder.path().join(file);
        let text = fs::read_to_string(&file).unwrap() + "!*.secret\n!/pirap/.state/\n!/.state/\n";
        fs::write(&file, text).unwrap();
    }
    fill_private_places(folder.path());
    assert_eq!(private_files_in_index(folder.path()), [""; 0]);
}

#[test]
fn a_gitignore_that_is_a_link_is_left_alone() {
    let folder = temporary();
    let outside = temporary();
    new_repository(folder.path());
    write(&outside.path().join("shared"), "theirs\n");
    symlink(
        outside.path().join("shared"),
        folder.path().join(".gitignore"),
    )
    .unwrap();
    fill_private_places(folder.path());
    let shared = fs::read_to_string(outside.path().join("shared")).unwrap();
    assert_eq!(shared, "theirs\n");
    assert_eq!(private_files_in_index(folder.path()), [""; 0]);
}

fn draft(on: &str, value: &str) -> Draft {
    Draft {
        path: dev(),
        branch: branch(on),
        base: Some(ContentHash::of(b"base")),
        changed_at: Timestamp::from_millis(5),
        typed_over_scripts: Default::default(),
        scripts_wrote_last: Default::default(),
        document: environment(value),
    }
}

#[test]
fn a_draft_stays_with_its_branch_and_its_secret_stays_beside_it() {
    let folder = temporary();
    let documents = open(folder.path()).documents;
    let (main, side) = (draft("branch:main", "1.10"), draft("branch:feat/x", "side"));
    documents.save_draft(&main, &secret("hunter2")).unwrap();
    documents.save_draft(&side, &SecretMap::new()).unwrap();

    let documents = open(folder.path()).documents;
    let loaded = documents.load_draft(&main.branch, &dev()).unwrap().unwrap();
    assert_eq!(loaded.draft, main);
    assert_eq!(loaded.secrets, secret("hunter2"));
    let mut found = documents.list_drafts().unwrap();
    found.sort_by(|a, b| a.branch.cmp(&b.branch));
    let found: Vec<_> = found
        .iter()
        .map(|summary| (&summary.path, &summary.branch, summary.changed_at))
        .collect();
    let at = Timestamp::from_millis(5);
    assert_eq!(
        found,
        [(&dev(), &side.branch, at), (&dev(), &main.branch, at)]
    );
    let drafts = folder.path().join("pirap/drafts/main/environments");
    let yaml = fs::read_to_string(drafts.join("dev.yaml")).unwrap();
    assert!(!yaml.contains("hunter2"));
    assert_eq!(mode(&drafts.join("dev.secret")), 0o600);

    documents.save_draft(&main, &SecretMap::new()).unwrap();
    assert!(!drafts.join("dev.secret").exists());
    documents.discard_draft(&main.branch, &dev()).unwrap();
    documents.discard_draft(&main.branch, &dev()).unwrap();
    assert_eq!(documents.load_draft(&main.branch, &dev()), Ok(None));
    assert!(!folder.path().join("pirap/drafts/main").exists());
    assert!(
        documents
            .load_draft(&side.branch, &dev())
            .unwrap()
            .is_some()
    );
}

#[test]
fn a_broken_draft_is_still_in_the_list() {
    let folder = temporary();
    let documents = open(folder.path()).documents;
    let main = draft("branch:main", "a");
    documents.save_draft(&main, &SecretMap::new()).unwrap();
    let file = folder
        .path()
        .join("pirap/drafts/main/environments/dev.yaml");
    write(&file, "pirap: 1\ndraft: \"\nx");
    let found = documents.list_drafts().unwrap();
    assert_eq!((&found[0].path, &found[0].branch), (&dev(), &main.branch));
    assert!(matches!(
        documents.load_draft(&main.branch, &dev()),
        Err(StoreError::Parse { line: Some(2), .. })
    ));
}

#[test]
fn the_open_tabs_come_back_and_a_broken_list_is_kept_aside() {
    let folder = temporary();
    let documents = open(folder.path()).documents;
    assert_eq!(documents.load_state(), Ok(WorkspaceState::default()));
    let tabs = TabSet {
        tabs: vec![dev()],
        active: Some(dev()),
        preview: Some(dev()),
    };
    let state = WorkspaceState {
        active_environment: Some(dev()),
        open_tabs: [(TabMenu::Environment, tabs)].into(),
        draft_tabs: [(
            branch("branch:feat/x"),
            [(TabMenu::Environment, vec![dev()])].into(),
        )]
        .into(),
        open_folders: vec![path("collections/orders/collection.yaml")],
        branch: Some(branch("branch:main")),
        ..WorkspaceState::default()
    };
    documents.save_state(&state).unwrap();
    assert_eq!(
        open(folder.path()).documents.load_state(),
        Ok(state.clone())
    );

    let file = folder.path().join("pirap/.state/state.yaml");
    write(&file, "state: [");
    assert_eq!(documents.load_state(), Ok(WorkspaceState::default()));
    documents.save_state(&state).unwrap();
    assert_eq!(documents.load_state(), Ok(state));
    let aside = folder.path().join("pirap/.state/state.unreadable-1.yaml");
    assert_eq!(fs::read_to_string(aside).unwrap(), "state: [");
}

#[test]
fn a_state_that_breaks_twice_keeps_both_old_texts() {
    let folder = temporary();
    let documents = open(folder.path()).documents;
    let broken = ["state: [first", "state: [second"];
    for text in broken {
        write(&folder.path().join("pirap/.state/state.yaml"), text);
        documents.save_state(&WorkspaceState::default()).unwrap();
    }
    let files = fs::read_dir(folder.path().join("pirap/.state")).unwrap();
    let texts: Vec<String> = files
        .filter_map(|file| fs::read_to_string(file.unwrap().path()).ok())
        .collect();
    for text in broken {
        assert!(texts.iter().any(|kept| kept == text), "{text} is lost");
    }
}

#[test]
fn a_secret_stays_with_the_yaml_when_the_folder_cannot_be_synced() {
    let failed = |saved| matches!(saved, Err(StoreError::Io { .. }));
    for first in [save("a", None), save_with_secret("a", "old", None)] {
        for (sync, value) in [(2, "b"), (1, "a")] {
            let folder = temporary();
            let disk = Arc::new(FailingFolderSync::default());
            let documents = open_on(folder.path(), disk.clone()).documents;
            let before = first.secrets.set.clone();
            let base = documents.save(first.clone()).unwrap();
            disk.fail_at(sync);
            let saved = documents.save(save_with_secret("b", "new", Some(base)));
            assert!(failed(saved), "sync {sync}");
            let loaded = documents.load(&dev()).unwrap();
            assert_eq!(loaded.document, environment(value));
            let expected = if value == "b" { secret("new") } else { before };
            assert_eq!(loaded.secrets, expected, "sync {sync}");
        }
    }
}

#[test]
fn a_list_of_tabs_in_a_newer_format_keeps_every_byte() {
    let folder = temporary();
    let documents = open(folder.path()).documents;
    documents.save_state(&WorkspaceState::default()).unwrap();
    let file = folder.path().join("pirap/.state/state.yaml");
    write(&file, "pirap: 9\r\nstate: {a: 1}\n# end");
    let before = snapshot(folder.path());
    let saved = documents.save_state(&WorkspaceState::default());
    assert_eq!(snapshot(folder.path()), before);
    let newer = StoreError::NewerFormat {
        file: ".state/state.yaml".to_owned(),
        needed: FormatVersion::new(NonZeroU32::new(9).unwrap()),
    };
    assert_eq!(saved, Err(newer));
    assert_eq!(documents.load_state(), Ok(WorkspaceState::default()));
}

#[test]
fn settings_come_back_and_values_of_a_newer_app_stay() {
    let folder = temporary();
    let app = AppFolder::at(folder.path().join("app"));
    assert_eq!(app.load_settings(), Ok(Settings::default()));
    assert!(!folder.path().join("app").exists());

    let file = folder.path().join("app/settings.yaml");
    write(
        &file,
        "pirap: 1\ntheme: dark\nmcp_port: 7472\nhistory: {days: 5000, megabytes: 1}\n",
    );
    let mut settings = app.load_settings().unwrap();
    assert_eq!(settings.theme, Theme::Dark);
    let history = settings.history;
    assert_eq!((history.days.get(), history.megabytes.get()), (3650, 10));
    let opened = root(Path::new("/work/shop"));
    settings.remember_workspace(opened, Timestamp::from_millis(9));
    settings.history_limits_need_an_answer = true;
    app.save_settings(&settings).unwrap();
    assert_eq!(app.load_settings(), Ok(settings));
    let text = fs::read_to_string(&file).unwrap();
    assert!(text.starts_with("pirap: 1\n") && text.contains("mcp_port: 7472\n"));
    assert_eq!(mode(&file), 0o600);
}

#[test]
fn broken_settings_are_left_alone_until_the_first_write() {
    let folder = temporary();
    let app = AppFolder::at(folder.path());
    let file = folder.path().join("settings.yaml");
    for number in 1..=2 {
        let text = format!("pirap: 1\nlanguage: en\ntheme: \"dark {number}\n");
        write(&file, &text);
        let broken = AppStoreError::BrokenSettings {
            path: file.clone(),
            problem: SettingsProblem::Unreadable { line: Some(3) },
        };
        assert_eq!(app.load_settings(), Err(broken));
        assert_eq!(fs::read_to_string(&file).unwrap(), text);

        app.save_settings(&Settings::default()).unwrap();
        assert_eq!(app.load_settings(), Ok(Settings::default()));
        let aside = format!("settings.unreadable-{number}.yaml");
        let aside = fs::read_to_string(folder.path().join(aside)).unwrap();
        assert_eq!(aside, text);
    }
}

#[test]
fn settings_of_a_newer_format_keep_every_byte() {
    for text in [
        "pirap: 9\r\ntheme: {new: shape}\n# end",
        "pirap: 9\ntheme: \"a line this version cannot read\n",
    ] {
        let folder = temporary();
        let app = AppFolder::at(folder.path());
        let file = folder.path().join("settings.yaml");
        write(&file, text);
        let before = snapshot(folder.path());
        let newer = AppStoreError::BrokenSettings {
            path: file,
            problem: SettingsProblem::NewerFormat {
                needed: FormatVersion::new(NonZeroU32::new(9).unwrap()),
            },
        };
        let saved = app.save_settings(&Settings::default());
        let updated = app.update_settings(&|before| before.unwrap_or_default());
        assert_eq!(snapshot(folder.path()), before);
        assert_eq!(saved, Err(newer.clone()));
        assert_eq!(updated, Err(newer.clone()));
        assert_eq!(app.load_settings(), Err(newer));
    }
}

#[test]
fn windows_that_change_settings_at_once_lose_nothing() {
    const TIMES: u32 = 25;
    const WINDOWS: u32 = 4;
    let folder = temporary();
    let start = Settings::default().history;
    let change_often = |change: fn(&mut Settings)| {
        let app = AppFolder::at(folder.path());
        for _ in 0..TIMES {
            app.update_settings(&|before| {
                let mut settings = before.unwrap();
                change(&mut settings);
                settings
            })
            .unwrap();
        }
    };
    thread::scope(|scope| {
        for _ in 0..WINDOWS {
            scope.spawn(|| {
                change_often(|settings| {
                    settings.history.days = settings.history.days.saturating_add(1);
                })
            });
            scope.spawn(|| {
                change_often(|settings| {
                    settings.history.megabytes = settings.history.megabytes.saturating_add(1);
                })
            });
        }
    });
    let history = AppFolder::at(folder.path())
        .load_settings()
        .unwrap()
        .history;
    let changes = TIMES * WINDOWS;
    assert_eq!(
        (history.days.get(), history.megabytes.get()),
        (start.days.get() + changes, start.megabytes.get() + changes)
    );
}

#[test]
fn an_update_of_broken_settings_starts_from_nothing_and_keeps_a_copy() {
    let text = "theme: \"dark\n";
    let folder = temporary();
    let app = AppFolder::at(folder.path());
    write(&folder.path().join("settings.yaml"), text);
    let updated = app.update_settings(&|before| {
        assert_eq!(before, None);
        Settings {
            theme: Theme::Dark,
            ..Settings::default()
        }
    });
    assert_eq!(updated.as_ref().unwrap().theme, Theme::Dark);
    assert_eq!(app.load_settings(), updated);
    let aside = folder.path().join("settings.unreadable-1.yaml");
    assert_eq!(fs::read_to_string(aside).unwrap(), text);
}

#[test]
fn a_value_that_is_not_a_secret_is_remembered_per_workspace_as_a_hash() {
    let folder = temporary();
    let app = AppFolder::at(folder.path());
    let (shop, pay) = (root(Path::new("/work/shop")), root(Path::new("/work/pay")));
    let values = ["demo-key", "other-key"].map(|value| ContentHash::of(value.as_bytes()));
    for value in values {
        app.remember_not_secret(&shop, value).unwrap();
        app.remember_not_secret(&shop, value).unwrap();
    }
    let app = AppFolder::at(folder.path());
    assert_eq!(app.values_that_are_not_secret(&shop), Ok(values.into()));
    assert!(app.values_that_are_not_secret(&pay).unwrap().is_empty());
    for bytes in snapshot(folder.path()).values() {
        assert!(!String::from_utf8_lossy(bytes).contains("-key"));
    }
}

type Remember = fn(&AppFolder, &WorkspaceRoot, ContentHash) -> Result<(), AppStoreError>;
type Remembered = fn(&AppFolder, &WorkspaceRoot) -> Result<BTreeSet<ContentHash>, AppStoreError>;

const LISTS: [(&str, Remember, Remembered); 4] = [
    (
        "not-secret",
        AppStore::remember_not_secret,
        AppStore::values_that_are_not_secret,
    ),
    (
        "confirmed-sources",
        AppStore::confirm_source,
        AppStore::confirmed_sources,
    ),
    (
        "known-hosts",
        AppStore::remember_delivery,
        AppStore::known_deliveries,
    ),
    (
        "chosen-files",
        AppStore::choose_file,
        AppStore::chosen_files,
    ),
];

#[test]
fn a_delivery_that_is_forgotten_leaves_the_others() {
    let folder = temporary();
    let (shop, pay) = (root(Path::new("/work/shop")), root(Path::new("/work/pay")));
    let app = AppFolder::at(folder.path());
    let (one, other) = (ContentHash::of(b"one"), ContentHash::of(b"other"));
    for (workspace, delivery) in [(&shop, one), (&shop, other), (&pay, one)] {
        app.remember_delivery(workspace, delivery).unwrap();
    }
    app.forget_delivery(&shop, one).unwrap();
    app.forget_delivery(&shop, one).unwrap();
    assert_eq!(app.known_deliveries(&shop), Ok([other].into()));
    assert_eq!(app.known_deliveries(&pay), Ok([one].into()));
}

#[test]
fn what_the_user_confirmed_is_kept_per_workspace_and_per_question() {
    let folder = temporary();
    let (shop, pay) = (root(Path::new("/work/shop")), root(Path::new("/work/pay")));
    let source = ContentHash::of(b"dotenv ../.env.shared");
    for (_, remember, _) in LISTS {
        let other = ContentHash::of(b"other");
        remember(&AppFolder::at(folder.path()), &pay, other).unwrap();
    }
    AppFolder::at(folder.path())
        .confirm_source(&shop, source)
        .unwrap();
    let app = AppFolder::at(folder.path());
    assert_eq!(app.confirmed_sources(&shop), Ok([source].into()));
    assert!(!app.confirmed_sources(&pay).unwrap().contains(&source));
    assert_eq!(app.values_that_are_not_secret(&shop), Ok([].into()));
}

#[test]
fn a_newer_or_broken_list_of_answers_is_never_lost() {
    for (name, remember, remembered) in LISTS {
        let folder = temporary();
        let app = AppFolder::at(folder.path());
        let shop = root(Path::new("/work/shop"));
        let (one, two) = (ContentHash::of(b"one"), ContentHash::of(b"two"));
        remember(&app, &shop, one).unwrap();
        let file = snapshot(folder.path())
            .into_keys()
            .find(|path| path.ends_with(format!("{name}.yaml")))
            .unwrap();

        let newer = format!("pirap: 2\nvalues:\n- {one}\nby: me\n");
        fs::write(&file, &newer).unwrap();
        let needed = FormatVersion::new(NonZeroU32::new(2).unwrap());
        let refused = Err(AppStoreError::BrokenSettings {
            path: file.clone(),
            problem: SettingsProblem::NewerFormat { needed },
        });
        assert_eq!(remember(&app, &shop, two), refused);
        assert_eq!(fs::read_to_string(&file).unwrap(), newer);
        assert_eq!(remembered(&app, &shop), Ok([one].into()));

        let broken = "values: [broken\n";
        fs::write(&file, broken).unwrap();
        assert_eq!(remembered(&app, &shop), Ok([].into()));
        remember(&app, &shop, two).unwrap();
        assert_eq!(remembered(&app, &shop), Ok([two].into()));
        let aside = file.with_file_name(format!("{name}.unreadable-1.yaml"));
        assert_eq!(fs::read_to_string(aside).unwrap(), broken);
    }
}

#[test]
fn a_look_at_a_folder_writes_nothing_and_opening_it_makes_a_workspace() {
    let folder = temporary();
    for file in [
        ".env",
        ".env.local",
        ".env.example",
        ".envrc",
        "openapi.json",
        "compose.yaml",
        ".cargo/config.toml",
        "main.rs",
    ] {
        write(&folder.path().join(file), "x");
    }
    new_repository(folder.path());
    let workspaces = FolderWorkspaces::default();
    let root = root(folder.path());
    let before = snapshot(folder.path());
    let inspection = workspaces.inspect(&root).unwrap();
    assert_eq!(snapshot(folder.path()), before);
    assert_eq!(inspection.branch, branch("branch:main"));
    assert!(!inspection.is_pirap_workspace);
    let real = fs::canonicalize(folder.path()).unwrap();
    let variables = |kind, name: &str| FoundFile::Variables {
        kind,
        path: real.join(name),
    };
    assert_eq!(
        inspection.found,
        [
            variables(ImportKind::Dotenv, ".env"),
            variables(ImportKind::Dotenv, ".env.local"),
            variables(ImportKind::Envrc, ".envrc"),
            variables(ImportKind::Compose, "compose.yaml"),
            FoundFile::OpenApi(real.join("openapi.json")),
            variables(ImportKind::Cargo, ".cargo/config.toml"),
        ]
    );
    let open = workspaces.open(&root).unwrap();
    open.documents.save(save("a", None)).unwrap();
    assert!(workspaces.inspect(&root).unwrap().is_pirap_workspace);
    assert_eq!(open.git.head().unwrap().branch, branch("branch:main"));
    assert_eq!(open.git.has_uncommitted_ignore_line(), Ok(true));
    git(folder.path(), &["add", "-A"]);
    git(folder.path(), &["commit", "--quiet", "-m", "pirap"]);
    assert_eq!(open.git.has_uncommitted_ignore_line(), Ok(false));
    let missing = WorkspaceRoot::new(folder.path().join("gone")).unwrap();
    assert!(matches!(
        workspaces.open(&missing).err(),
        Some(StoreError::NotFound(_))
    ));
}

#[test]
fn a_look_at_a_folder_offers_no_file_that_lies_outside_it() {
    let folder = temporary();
    let at = |name: &str| folder.path().join(name);
    write(&at("other/.env"), "KEY=hunter2");
    write(&at("other/config.toml"), "x");
    write(&at("shop/config/real.env"), "INSIDE=1");
    for (to, name) in [
        ("../other/.env", "shop/.env"),
        ("../other/.env", "shop/openapi.json"),
        ("../other", "shop/.cargo"),
        ("config/real.env", "shop/.env.local"),
    ] {
        symlink(to, at(name)).unwrap();
    }
    let inspection = FolderWorkspaces::default()
        .inspect(&root(&at("shop")))
        .unwrap();
    let offered = FoundFile::Variables {
        kind: ImportKind::Dotenv,
        path: fs::canonicalize(at("shop")).unwrap().join(".env.local"),
    };
    assert_eq!(inspection.found, [offered]);
}

#[test]
fn a_look_at_a_folder_of_a_repository_offers_what_links_to_another_folder_of_it() {
    let folder = temporary();
    let at = |name: &str| folder.path().join(name);
    write(&at("repo/config/real.env"), "INSIDE=1");
    write(&at("far/.env"), "KEY=hunter2");
    fs::create_dir(at("repo/api")).unwrap();
    symlink("../config/real.env", at("repo/api/.env")).unwrap();
    symlink("../../far/.env", at("repo/api/.env.local")).unwrap();
    let found = || {
        let api = root(&at("repo/api"));
        FolderWorkspaces::default().inspect(&api).unwrap().found
    };
    assert_eq!(found(), []);
    new_repository(&at("repo"));
    let offered = FoundFile::Variables {
        kind: ImportKind::Dotenv,
        path: fs::canonicalize(at("repo/api")).unwrap().join(".env"),
    };
    assert_eq!(found(), [offered]);
}

#[test]
fn secrets_change_without_touching_the_yaml() {
    let folder = temporary();
    let documents = open(folder.path()).documents;
    let changes = || SecretChanges {
        set: SecretMap::from([(token(), SecretValue::new("s"))]),
        ..SecretChanges::default()
    };
    let order_id = VarName::parse("order_id").unwrap();
    let locals = || LocalChanges {
        set: [(order_id.clone(), "1".into())].into(),
        ..LocalChanges::default()
    };
    documents.change_secrets(&dev(), changes()).unwrap();
    documents.change_locals(&dev(), locals()).unwrap();
    let kept = documents.load_private_values(&dev()).unwrap();
    assert_eq!(kept.secrets, secret("s"), "another branch has the document");
    assert_eq!(kept.locals[&order_id].text(), "1");
    let hash = documents.save(save("a", None)).unwrap();
    documents.change_secrets(&dev(), changes()).unwrap();
    let loaded = documents.load(&dev()).unwrap();
    assert_eq!((loaded.hash, loaded.secrets), (hash, secret("s")));
}

#[test]
fn a_save_of_pirap_is_silent_and_an_outside_edit_is_not() {
    let folder = temporary();
    let open = FolderWorkspaces::default()
        .open(&root(folder.path()))
        .unwrap();
    let documents = &open.documents;
    let first = documents.save(save("a", None)).unwrap();
    let (sender, events) = channel();
    let _watch = open
        .watcher
        .start(Arc::new(move |event| {
            let _ = sender.send(event);
        }))
        .unwrap();

    let globals = path("globals.yaml");
    let second = documents
        .save(save_with_secret("b", "s", Some(first)))
        .unwrap();
    let locals = LocalChanges {
        set: [(VarName::parse("x").unwrap(), "1".into())].into(),
        ..LocalChanges::default()
    };
    documents.change_locals(&dev(), locals).unwrap();
    let new = documents.save(SaveRequest {
        path: globals.clone(),
        document: save_guard::clear(Document::Globals(Globals::default())),
        secrets: SecretChanges::default(),
        base: None,
    });
    documents
        .save_draft(&draft("branch:main", "x"), &secret("s"))
        .unwrap();
    documents
        .delete(&globals, &new.unwrap(), PrivateFiles::Remove)
        .unwrap();

    write(
        &folder.path().join("pirap/environments/theirs.yaml"),
        "pirap: 1\n",
    );
    let theirs = path("environments/theirs.yaml");
    let next = || {
        loop {
            let event = events.recv_timeout(Duration::from_secs(20));
            if event != Ok(WatchEvent::WorktreeChanged) {
                return event;
            }
        }
    };
    assert_eq!(next(), Ok(WatchEvent::DocumentsChanged(vec![theirs])));

    let file = folder.path().join("pirap/environments/dev.yaml");
    write(&file, "pirap: 1\nvariables: []\n");
    assert_eq!(next(), Ok(WatchEvent::DocumentsChanged(vec![dev()])));

    let conflict = documents.save(save("c", Some(second)));
    assert!(matches!(conflict, Err(StoreError::Conflict { .. })));
    let hash = documents.load(&dev()).unwrap().hash;
    documents
        .delete(&dev(), &hash, PrivateFiles::Remove)
        .unwrap();
    write(
        &folder.path().join("pirap/environments/theirs.yaml"),
        "pirap: 1\nname: x\n",
    );
    let theirs = path("environments/theirs.yaml");
    assert_eq!(next(), Ok(WatchEvent::DocumentsChanged(vec![theirs])));
}

#[test]
fn a_deleted_document_can_leave_its_private_files() {
    let folder = temporary();
    let documents = open(folder.path()).documents;
    let hash = documents
        .save(save_with_secret("a", "hidden", None))
        .unwrap();
    documents.delete(&dev(), &hash, PrivateFiles::Keep).unwrap();
    assert_eq!(documents.list().unwrap().documents, []);
    documents.save(save("b", None)).unwrap();
    assert_eq!(documents.load(&dev()).unwrap().secrets, secret("hidden"));
}

fn set_modes(path: &Path, folders: u32, files: u32) {
    if path.is_dir() {
        fs::set_permissions(path, Permissions::from_mode(0o700)).unwrap();
        for entry in fs::read_dir(path).unwrap() {
            set_modes(&entry.unwrap().path(), folders, files);
        }
        fs::set_permissions(path, Permissions::from_mode(folders)).unwrap();
    } else {
        fs::set_permissions(path, Permissions::from_mode(files)).unwrap();
    }
}

#[test]
fn a_read_only_workspace_that_was_saved_in_opens_for_reading() {
    let folder = temporary();
    let saved = save_with_secret("a", "hunter2", None);
    open(folder.path()).documents.save(saved).unwrap();
    set_modes(folder.path(), 0o500, 0o400);
    let opened = WorkspaceFiles::open(&root(folder.path()), FileOptions::default());
    let loaded = opened.map(|files| (files.documents.list(), files.documents.load(&dev())));
    set_modes(folder.path(), 0o700, 0o600);
    let (listing, loaded) = loaded.unwrap();
    assert_eq!(listing.unwrap().documents, [dev()]);
    assert_eq!(loaded.unwrap().secrets[&token()].expose(), "hunter2");
}

#[test]
fn a_linked_file_at_the_top_is_named_and_the_rest_opens() {
    let folder = temporary();
    let documents = open(folder.path()).documents;
    documents.save(save("a", None)).unwrap();
    for name in ["globals.yaml", "workspace.yaml"] {
        symlink(
            "environments/dev.yaml",
            folder.path().join("pirap").join(name),
        )
        .unwrap();
    }
    let listing = documents.list().unwrap();
    assert_eq!(listing.documents, [dev()]);
    let skipped: Vec<_> = listing.skipped.iter().map(|file| &*file.file).collect();
    assert_eq!(skipped, ["workspace.yaml", "globals.yaml"]);
    let inspected = FolderWorkspaces::default().inspect(&root(folder.path()));
    assert!(inspected.unwrap().is_pirap_workspace);
    let pirap = folder.path().join("pirap");
    fs::rename(&pirap, folder.path().join("elsewhere")).unwrap();
    symlink("elsewhere", &pirap).unwrap();
    let real = pirap.parent().unwrap().canonicalize().unwrap();
    assert_eq!(
        documents.list(),
        Err(StoreError::Symlink(real.join("pirap")))
    );
}

#[test]
fn a_write_that_is_still_running_is_not_cleaned_away() {
    let folder = temporary();
    let documents = open(folder.path()).documents;
    documents.save(save("a", None)).unwrap();
    let mut writer = Running::start("stall in yaml", folder.path());
    writer.wait_until_ready();
    let temporary_files = folder.path().join("pirap/.state/tmp");
    assert_eq!(files_in(&temporary_files), 1);
    drop(open(folder.path()));
    assert_eq!(files_in(&temporary_files), 1);
    writer.kill();
    drop(open(folder.path()));
    assert_eq!(files_in(&temporary_files), 0);
}

#[derive(Debug)]
struct EditsDuringAWrite {
    file: PathBuf,
    text: Option<&'static str>,
    left: AtomicUsize,
}

impl Disk for EditsDuringAWrite {
    fn write_all(&self, file: &mut File, bytes: &[u8]) -> io::Result<()> {
        if self.left.fetch_sub(1, Ordering::SeqCst) == 1 {
            match self.text {
                Some(text) => fs::write(&self.file, text)?,
                None => fs::remove_file(&self.file)?,
            }
        }
        RealDisk.write_all(file, bytes)
    }
}

#[test]
fn an_edit_from_outside_during_a_save_is_a_conflict_and_nothing_is_lost() {
    let theirs = "pirap: 1\nvariables: []\n";
    for (exists, text) in [(true, Some(theirs)), (true, None), (false, Some(theirs))] {
        for old_secret in [None, Some("old-secret")] {
            let folder = temporary();
            let documents = open(folder.path()).documents;
            let mut base = documents.save(save("a", None)).ok();
            if let Some(value) = old_secret {
                let changes = SecretChanges {
                    set: secret(value),
                    ..SecretChanges::default()
                };
                documents.change_secrets(&dev(), changes).unwrap();
            }
            let file = folder.path().join("pirap/environments/dev.yaml");
            if !exists {
                fs::remove_file(&file).unwrap();
                base = None;
            }
            let before = snapshot(&folder.path().join("pirap/environments"));
            let disk = EditsDuringAWrite {
                file: file.clone(),
                text,
                left: AtomicUsize::new(2),
            };
            let saved = open_on(folder.path(), Arc::new(disk))
                .documents
                .save(save_with_secret("b", "new-secret", base));
            let on_disk = text.map(|text| ContentHash::of(text.as_bytes()));
            let conflict = StoreError::Conflict {
                path: dev(),
                on_disk,
            };
            assert_eq!(saved, Err(conflict), "{exists} {text:?} {old_secret:?}");
            let mut expected = before;
            expected.remove(&file);
            expected.extend(text.map(|text| (file, text.as_bytes().to_vec())));
            assert_eq!(
                snapshot(&folder.path().join("pirap/environments")),
                expected
            );
        }
    }
}

#[test]
fn private_values_without_a_usable_document_are_listed_and_read() {
    let folder = temporary();
    let documents = open(folder.path()).documents;
    documents
        .save(save_with_secret("a", "blue-horse-7", None))
        .unwrap();
    let below = |file: &str| folder.path().join("pirap").join(file);
    assert_eq!(documents.list().unwrap().without_yaml, []);

    write(&below("environments/dev.yaml"), "<<<<<<< HEAD\n");
    assert!(documents.load(&dev()).is_err());
    let private = documents.load_private_values(&dev()).unwrap();
    assert_eq!(private.secrets, secret("blue-horse-7"));

    fs::remove_file(below("environments/dev.yaml")).unwrap();
    write(&below("globals.local"), "pirap: 1\nvalues:\n  a: b\n");
    write(&below("collections/shop/create.secret"), "pirap: 1\n");
    write(&below("nfts/pay.local"), "pirap: 1\n");
    symlink("dev.secret", below("environments/link.secret")).unwrap();
    let listing = documents.list().unwrap();
    assert_eq!(listing.documents, []);
    let without_yaml: Vec<_> = listing
        .without_yaml
        .iter()
        .map(|path| path.as_str())
        .collect();
    let expected = [
        "collections/shop/create.yaml",
        "environments/dev.yaml",
        "environments/link.yaml",
        "globals.yaml",
        "nfts/pay.yaml",
    ];
    assert_eq!(without_yaml, expected);
    let skipped: Vec<_> = listing.skipped.iter().map(|file| &*file.file).collect();
    assert_eq!(skipped, ["environments/link.secret"]);
    let private = documents
        .load_private_values(&path("globals.yaml"))
        .unwrap();
    assert_eq!(private.locals.len(), 1);
    let linked = documents.load_private_values(&path("environments/link.yaml"));
    assert!(matches!(linked, Err(StoreError::Symlink(_))), "{linked:?}");
}

#[test]
fn the_secrets_of_every_draft_are_listed() {
    let folder = temporary();
    let documents = open(folder.path()).documents;
    for (on, value) in [
        ("branch:main", "blue-horse-7"),
        ("branch:a/b", "green-owl-99"),
    ] {
        documents
            .save_draft(&draft(on, "x"), &secret(value))
            .unwrap();
    }
    documents
        .save_draft(&draft("branch:plain", "x"), &SecretMap::new())
        .unwrap();
    let broken = folder.path().join("pirap/drafts");
    let broken = snapshot(&broken).into_keys().find(|file| {
        file.extension().is_some_and(|ending| ending == "secret")
            && !file.to_string_lossy().contains("main")
    });
    let broken = folder.path().join("pirap/drafts").join(broken.unwrap());
    let listed = |documents: &dyn DocumentStore| {
        let listed = documents.list_draft_secrets().unwrap();
        let mut listed: Vec<_> = listed
            .into_iter()
            .map(|file| {
                assert_eq!(file.document, Some(dev()));
                (file.branch, file.secrets.ok())
            })
            .collect();
        listed.sort_by_key(|(branch, _)| branch.clone());
        listed
    };
    let (main, other) = (Some(branch("branch:main")), Some(branch("branch:a/b")));
    let known = |value: &str| Some(secret(value));
    let both = [
        (other.clone(), known("green-owl-99")),
        (main.clone(), known("blue-horse-7")),
    ];
    assert_eq!(listed(&documents), both);

    let copy = broken.with_file_name("dev.yaml.unreadable-1.secret");
    fs::copy(&broken, &copy).unwrap();
    write(&broken, "pirap: 1\nsecrets: \"cut");
    let with_a_copy = [
        (None, known("green-owl-99")),
        (other.clone(), None),
        (main.clone(), known("blue-horse-7")),
    ];
    assert_eq!(listed(&documents), with_a_copy);
    write(&copy, "pirap: 1\nsecrets: \"cut");
    assert_eq!(listed(&documents), with_a_copy[1..]);
}

#[test]
fn the_secrets_of_a_draft_belong_to_the_document_its_name_tells() {
    let on_disk = |files: &[(&str, &str)]| {
        let folder = temporary();
        for (file, text) in files {
            write(&folder.path().join("pirap/drafts").join(file), text);
        }
        let documents = open(folder.path()).documents;
        let mut found: Vec<_> = documents
            .list_draft_secrets()
            .unwrap()
            .into_iter()
            .map(|file| {
                let value = file
                    .secrets
                    .map(|secrets| secrets[&token()].expose().to_owned());
                let document = file.document.map(|document| document.to_string());
                (
                    document,
                    file.branch.is_some(),
                    value.map_err(|error| error.to_string()),
                )
            })
            .collect();
        found.sort();
        found
    };
    const WHOLE: &str = "pirap: 1\nsecrets:\n  variables/api_token: blue-horse-7\n";
    const CUT: &str = "pirap: 1\nsecrets: \"cut";
    let known = |document: &str, is_the_draft: bool| {
        let value = Ok("blue-horse-7".to_owned());
        (Some(document.to_owned()), is_the_draft, value)
    };
    let (dev, dev_v2) = ("environments/dev.yaml", "environments/dev.yaml.v2.yaml");
    for (file, belongs_to) in [
        (
            "collections/shop.yaml.v2/collection.secret",
            known("collections/shop.yaml.v2/collection.yaml", true),
        ),
        (
            "collections/shop.yaml.kept-1/create.secret",
            known("collections/shop.yaml.kept-1/create.yaml", true),
        ),
        ("environments/dev.yaml.v2.secret", known(dev_v2, true)),
        ("environments/dev.yaml.kept-1.secret", known(dev, false)),
        (
            "environments/dev.yaml.unreadable-12.secret",
            known(dev, false),
        ),
        (
            "environments/dev.yaml.v2.yaml.kept-1.secret",
            known(dev_v2, false),
        ),
        (
            "environments/dev.yaml.kept-01.secret",
            known("environments/dev.yaml.kept-01.yaml", true),
        ),
        (
            "environments/dev.yaml.kept-.secret",
            known("environments/dev.yaml.kept-.yaml", true),
        ),
        (
            "environments/dev.kept-1.secret",
            known("environments/dev.kept-1.yaml", true),
        ),
    ] {
        let file = format!("main/{file}");
        assert_eq!(on_disk(&[(&file, WHOLE)]), [belongs_to], "{file}");
    }

    let named_like_a_copy = "main/environments/dev.yaml.kept-1";
    let its_draft = format!("{named_like_a_copy}.yaml");
    let its_secret = format!("{named_like_a_copy}.secret");
    let own = known("environments/dev.yaml.kept-1.yaml", true);
    assert_eq!(on_disk(&[(&its_draft, "x"), (&its_secret, WHOLE)]), [own]);

    let unread = |file: &str| Err(format!("drafts/{file} cannot be read at line None"));
    let cut = "main/environments/dev.yaml.v2.secret";
    let found = on_disk(&[(cut, CUT)]);
    let of_dev_v2 = unread(cut).map_err(|told: String| told.replace("None", "Some(2)"));
    assert_eq!(found, [(Some(dev_v2.to_owned()), true, of_dev_v2)]);
    for stray in [
        "main/notes/x.secret",
        "main/environments/a/b.secret",
        "main/environments/.secret/x.secret",
        "x.secret",
    ] {
        let found = on_disk(&[(stray, WHOLE)]);
        let is_hidden = stray.contains("/.");
        let expected = (!is_hidden).then(|| (None, false, unread(stray)));
        assert_eq!(found, Vec::from_iter(expected), "{stray}");
    }
    assert_eq!(on_disk(&[("main/environments/._dev.secret", CUT)]), []);
}

#[test]
fn a_copy_of_a_draft_leaves_the_secrets_of_a_document_with_its_name_alone() {
    let folder = temporary();
    let (ours, theirs) = (open(folder.path()).documents, open(folder.path()).documents);
    let namesakes = ["kept", "unreadable"].map(|why| Draft {
        path: path(&format!("environments/dev.yaml.{why}-1.yaml")),
        ..draft("branch:main", "x")
    });
    for namesake in &namesakes {
        ours.save_draft(namesake, &secret("white-crow-5")).unwrap();
    }
    let of_dev = |value: &str| draft("branch:main", value);
    theirs
        .save_draft(&of_dev("theirs"), &secret("blue-horse-7"))
        .unwrap();
    let kept = ours.save_draft(&of_dev("ours"), &secret("green-owl-99"));
    let kept = kept.unwrap().expect("the caller hears of it");
    assert!(kept.file.ends_with("dev.yaml.kept-2"), "{kept:?}");

    let drafts = folder.path().join("pirap/drafts/main/environments");
    write(&drafts.join("dev.yaml"), "pirap: 1\ndraft: \"cut");
    ours.save_draft(&of_dev("ours"), &secret("green-owl-99"))
        .unwrap();
    assert!(drafts.join("dev.yaml.unreadable-2").is_file());
    for namesake in &namesakes {
        let left = ours.load_draft(&namesake.branch, &namesake.path).unwrap();
        assert_eq!(left.unwrap().secrets, secret("white-crow-5"));
    }
}

#[derive(Debug)]
struct FullAtWrite(AtomicUsize);

impl Disk for FullAtWrite {
    fn write_all(&self, file: &mut File, bytes: &[u8]) -> io::Result<()> {
        if self.0.fetch_sub(1, Ordering::SeqCst) == 1 {
            return Err(io::ErrorKind::StorageFull.into());
        }
        RealDisk.write_all(file, bytes)
    }
}

#[test]
fn a_draft_of_another_session_survives_a_full_disk_at_every_write() {
    let mut failed = 0;
    for number in 1..=4 {
        let folder = temporary();
        let theirs = open(folder.path()).documents;
        let ours = open_on(
            folder.path(),
            Arc::new(FullAtWrite(AtomicUsize::new(number))),
        )
        .documents;
        theirs
            .save_draft(&draft("branch:main", "theirs"), &secret("blue-horse-7"))
            .unwrap();
        let save = || ours.save_draft(&draft("branch:main", "ours"), &secret("green-owl-99"));
        let kept = save().or_else(|_| {
            failed += 1;
            save()
        });
        let kept = kept.unwrap().expect("the caller hears of it");
        assert_eq!(save(), Ok(None), "it is told once");
        let copy = fs::read_to_string(folder.path().join(&kept.file)).unwrap();
        assert!(copy.contains("theirs"), "{number}: {copy}");
        let its_secret = fs::read_to_string(folder.path().join(format!("{}.secret", kept.file)));
        assert!(its_secret.unwrap().contains("blue-horse-7"), "{number}");
        let here = ours
            .load_draft(&branch("branch:main"), &dev())
            .unwrap()
            .unwrap();
        assert_eq!(here.secrets, secret("green-owl-99"));
        assert_eq!(here.draft.document, environment("ours"));
        let copies = snapshot(&folder.path().join("pirap/drafts")).len();
        assert_eq!(copies, 4, "{number}");
    }
    assert_eq!(failed, 4);
}

#[test]
fn only_a_draft_that_differs_is_kept_for_another_session() {
    let folder = temporary();
    let (one, two) = (open(folder.path()).documents, open(folder.path()).documents);
    let on = |value: &str, at: i64| Draft {
        changed_at: Timestamp::from_millis(at),
        ..draft("branch:main", value)
    };
    let main = branch("branch:main");
    let nothing = SecretMap::new();
    one.save_draft(&on("same", 1), &nothing).unwrap();
    assert_eq!(two.save_draft(&on("same", 2), &nothing), Ok(None));
    assert_eq!(
        one.discard_draft(&main, &dev()),
        Ok(DiscardedDraft::LeftToAnotherSession)
    );
    let shown = one.load_draft(&main, &dev()).unwrap().unwrap();
    assert_eq!(shown.draft, on("same", 2));
    assert_eq!(
        one.discard_draft(&main, &dev()),
        Ok(DiscardedDraft::Removed)
    );
    assert_eq!(one.load_draft(&main, &dev()), Ok(None));
    assert_eq!(two.save_draft(&on("same", 3), &nothing), Ok(None));
    let kept = one.save_draft(&on("same", 3), &secret("blue-horse-7"));
    assert!(matches!(kept, Ok(Some(_))), "{kept:?}");
    two.load_draft(&main, &dev()).unwrap();
    one.save_draft(&on("same", 3), &secret("green-owl-99"))
        .unwrap();
    let kept = two.save_draft(&on("two", 4), &nothing);
    assert!(matches!(kept, Ok(Some(_))), "{kept:?}");
    let three = open(folder.path()).documents;
    let first = kept.unwrap().unwrap();
    let second = three
        .save_draft(&on("three", 5), &nothing)
        .unwrap()
        .unwrap();
    assert_ne!(first, second, "two sessions have two copies");
}

#[test]
fn a_kept_draft_is_replaced_only_by_one_that_grew_from_it() {
    let main = branch("branch:main");
    for goes_on in [
        "from theirs",
        "after a discard",
        "after theirs is gone",
        "after a new one of theirs",
    ] {
        let folder = temporary();
        let (one, two) = (open(folder.path()).documents, open(folder.path()).documents);
        let save = |documents: &dyn DocumentStore, value: &str| {
            let of_dev = draft("branch:main", value);
            documents.save_draft(&of_dev, &SecretMap::new()).unwrap()
        };
        save(&one, "long text");
        one.load_draft(&main, &dev()).unwrap();
        let first = save(&two, "two").unwrap();
        save(&one, "long text and more");
        assert_eq!(save(&two, "two").as_ref(), Some(&first));
        let text = || fs::read_to_string(folder.path().join(&first.file)).unwrap();
        assert!(text().contains("long text and more"));

        match goes_on {
            "from theirs" => drop(one.load_draft(&main, &dev()).unwrap()),
            "after a discard" => {
                let left = one.discard_draft(&main, &dev());
                assert_eq!(left, Ok(DiscardedDraft::LeftToAnotherSession));
            }
            _ => {
                let gone = two.discard_draft(&main, &dev());
                assert_eq!(gone, Ok(DiscardedDraft::Removed));
                if goes_on == "after a new one of theirs" {
                    assert_eq!(one.list_drafts(), Ok(Vec::new()));
                    save(&two, "two again");
                }
            }
        }
        save(&one, "short");
        one.load_draft(&main, &dev()).unwrap();
        save(&one, "short and more");
        let second = save(&two, "two").unwrap();
        assert_ne!(first, second, "{goes_on}");
        assert!(text().contains("long text and more"));
        save(&one, "short and even more");
        assert_eq!(save(&two, "two"), Some(second), "it grew from its own");
    }
}

#[test]
fn a_draft_of_another_session_stays_theirs_after_a_failed_write() {
    let main = branch("branch:main");
    let ours_and_theirs = || {
        let folder = temporary();
        let theirs = open(folder.path()).documents;
        theirs
            .save_draft(&draft("branch:main", "theirs"), &secret("blue-horse-7"))
            .unwrap();
        (folder, theirs)
    };
    let of_ours = draft("branch:main", "ours");
    for number in 1..=4 {
        let (folder, theirs) = ours_and_theirs();
        let disk = Arc::new(FullAtWrite(AtomicUsize::new(number)));
        let ours = open_on(folder.path(), disk).documents;
        let failed = ours.save_draft(&of_ours, &secret("green-owl-99"));
        assert_eq!(failed, Err(StoreError::DiskFull), "{number}");
        let left = ours.discard_draft(&main, &dev());
        assert_eq!(left, Ok(DiscardedDraft::LeftToAnotherSession), "{number}");
        let there = theirs.load_draft(&main, &dev()).unwrap().unwrap();
        assert_eq!(there.draft.document, environment("theirs"));
        assert_eq!(there.secrets, secret("blue-horse-7"), "{number}");
        let kept = ours.save_draft(&of_ours, &secret("green-owl-99")).unwrap();
        assert!(kept.is_some(), "{number}");
        assert_eq!(ours.save_draft(&of_ours, &secret("green-owl-99")), Ok(None));
    }

    for number in 1..=4 {
        let (folder, _theirs) = ours_and_theirs();
        let disk = Arc::new(FailingFolderSync::default());
        let ours = open_on(folder.path(), disk.clone()).documents;
        let save = |value: &str, secret_value: &str| {
            ours.save_draft(&draft("branch:main", value), &secret(secret_value))
        };
        disk.fail_at(number);
        assert!(save("ours", "green-owl-99").is_err(), "{number}");
        let kept = save("ours and more", "green-owl-99").unwrap();
        let kept = kept.expect("the caller hears of it");
        let copy = folder.path().join(format!("{}.secret", kept.file));
        let its_secret = fs::read_to_string(copy).unwrap();
        assert!(
            its_secret.contains("blue-horse-7"),
            "{number}: {its_secret}"
        );

        disk.fail_at(number);
        let is_failed = save("ours again", "white-crow-5").is_err();
        assert_eq!(is_failed, number <= 2, "{number}");
        disk.fail_at(0);
        assert_eq!(save("ours at last", "red-fox-11"), Ok(None), "{number}");
        let copies = snapshot(&folder.path().join("pirap/drafts")).len();
        assert_eq!(copies, 4, "{number}");
        let removed = ours.discard_draft(&main, &dev());
        assert_eq!(removed, Ok(DiscardedDraft::Removed));
    }
    let (folder, earlier) = ours_and_theirs();
    drop(earlier);
    let disk = Arc::new(FailingFolderSync::default());
    let ours = open_on(folder.path(), disk.clone()).documents;
    ours.load_draft(&main, &dev()).unwrap();
    disk.fail_at(1);
    let failed = ours.save_draft(&of_ours, &secret("green-owl-99"));
    assert!(failed.is_err());
    let saved = ours.save_draft(&of_ours, &secret("green-owl-99"));
    assert_eq!(saved, Ok(None), "what it showed is not of another");
}

#[test]
fn the_servers_a_value_came_from_are_kept_and_a_file_without_them_is_still_read() {
    let folder = temporary();
    let documents = open(folder.path()).documents;
    documents.save(save("a", None)).unwrap();
    let file = folder.path().join("pirap/environments/dev.local");
    let older = "pirap: 1\nvalues:\n  made: \"1\"\n  older: \"1\"\nharmless:\n- made\n";
    fs::write(&file, older).unwrap();
    let reach_of = |name: &str| {
        let locals = open(folder.path()).documents.load(&dev()).unwrap().locals;
        locals[&VarName::parse(name).unwrap()].reach.clone()
    };
    assert_eq!(reach_of("older"), Reach::Unknown);
    assert_eq!(reach_of("made"), Reach::NothingPrivate);

    let origins = ["https://api.test/me", "http://127.0.0.1:9200/"];
    let learned = Reach::From(origins.iter().map(|url| url.parse().unwrap()).collect());
    let changes = LocalChanges {
        set: [(
            VarName::parse("learned").unwrap(),
            LocalValue {
                value: ScriptValue::from("1"),
                reach: learned.clone(),
            },
        )]
        .into(),
        ..LocalChanges::default()
    };
    documents.change_locals(&dev(), changes).unwrap();
    assert_eq!(
        fs::read_to_string(&file).unwrap(),
        "pirap: 1\nvalues:\n  learned: \"1\"\n  made: \"1\"\n  older: \"1\"\nharmless:\n- made\nfrom:\n  learned:\n  - http://127.0.0.1:9200\n  - https://api.test:443\n"
    );
    assert_eq!(reach_of("learned"), learned);
    assert_eq!(reach_of("older"), Reach::Unknown);

    for unclear in ["[]", "[\"api.test\"]", "[\"https://api.test\", \"\"]"] {
        let text = format!("{older}from:\n  older: {unclear}\n");
        fs::write(&file, text).unwrap();
        assert_eq!(reach_of("older"), Reach::Private, "{unclear}");
    }
    let both = format!("{older}private:\n- made\nfrom:\n  made: [\"https://api.test\"]\n");
    fs::write(&file, both).unwrap();
    assert_eq!(reach_of("made"), Reach::Private);
}
