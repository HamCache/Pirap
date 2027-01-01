#![expect(clippy::unwrap_used, reason = "a failed step of a test should stop it")]

mod files;

use std::fs;
use std::num::{NonZeroU32, NonZeroUsize};
use std::os::unix::fs::symlink;
use std::path::Path;
use std::process::Command;

use files::{
    dev, environment, git, is_in_index, mode, new_repository, open, path, root, save,
    save_with_secret, secret, snapshot, temporary, write,
};
use pirap_application::ports::{
    AppStore, AsRead, CertificateFiles, CertificatePaths, DocumentStore, ExposedFile, HistoryError,
    HistoryQuery, HistoryStore, LocalChanges, ManyChanges, NewContent, NewText,
    NotPrivate::{self, NotIgnored, TrackedByGit},
    PageAnswer, PageHost, PageScript, PrivateFiles, PrivateValues, PruneRule, SaveRequest,
    ScriptMoment, SecretChanges, StoreError, VaultValues,
};
use pirap_application::save_guard;
use pirap_domain::{
    Actor, BranchKey, CertificateId, ContentHash, DocPath, Document, Draft, EntryId, Event,
    EventStamp, Group, HistoryEntry, HistoryFilter, HistoryMenu, LocalMap, SecretMap, SecretValue,
    Timestamp, VarName, WorkspaceState,
};
use pirap_store::AppFolder;

const VAULT: &str = "pirap/vault.secret";

fn put_in_the_vault(
    documents: &dyn DocumentStore,
    name: &str,
    value: &str,
) -> Result<VaultValues, StoreError> {
    documents.change_vault(&|values| {
        values.insert(name.to_owned(), SecretValue::new(value));
    })
}

fn refused(file: &str, reason: NotPrivate) -> StoreError {
    StoreError::NotPrivate {
        file: file.to_owned(),
        reason,
    }
}

fn track(folder: &Path, file: &str) {
    write(&folder.join(file), "");
    git(folder, &["add", "--force", file]);
    git(folder, &["commit", "--quiet", "-m", file]);
}

fn entry(number: u128) -> HistoryEntry {
    entry_at(number, 1_000)
}

fn entry_at(number: u128, at: i64) -> HistoryEntry {
    HistoryEntry {
        stamp: EventStamp {
            id: EntryId::new(number),
            at: Timestamp::from_millis(at),
            actor: Actor::User,
            branch: BranchKey::NoGit,
            commit: None,
        },
        event: Event::DraftDiscarded { document: dev() },
        bodies: None,
    }
}

fn draft() -> Draft {
    Draft {
        path: dev(),
        branch: BranchKey::NoGit,
        base: None,
        changed_at: Timestamp::from_millis(1_000),
        typed_over_scripts: Default::default(),
        scripts_wrote_last: Default::default(),
        document: environment("a"),
    }
}

fn locals() -> LocalChanges {
    LocalChanges {
        set: [(VarName::parse("order").unwrap(), "7".into())].into(),
        ..LocalChanges::default()
    }
}

#[test]
fn a_secret_file_that_git_tracks_gets_no_secret_and_the_yaml_stays() {
    let folder = temporary();
    new_repository(folder.path());
    let file = "pirap/environments/dev.secret";
    let documents = open(folder.path()).documents;
    let base = documents.save(save("a", None)).unwrap();
    track(folder.path(), file);
    let before = snapshot(&folder.path().join("pirap"));
    let saved = documents.save(save_with_secret("b", "hunter2", Some(base)));
    assert_eq!(saved, Err(refused(file, TrackedByGit)));
    let changes = SecretChanges {
        set: secret("hunter2"),
        ..SecretChanges::default()
    };
    let changed = documents.change_secrets(&dev(), changes);
    assert_eq!(changed, Err(refused(file, TrackedByGit)));
    assert_eq!(snapshot(&folder.path().join("pirap")), before);

    let base = documents.save(save("without secrets", Some(base))).unwrap();
    git(folder.path(), &["rm", "--quiet", "--cached", file]);
    documents
        .save(save_with_secret("b", "hunter2", Some(base)))
        .unwrap();
    git(folder.path(), &["add", "-A"]);
    assert_eq!(git(folder.path(), &["ls-files", "--", file]), "");
}

#[test]
fn a_secret_that_would_be_removed_later_is_checked_before_the_yaml() {
    let folder = temporary();
    new_repository(folder.path());
    let documents = open(folder.path()).documents;
    let base = documents
        .save(save_with_secret("a", "hunter2", None))
        .unwrap();
    git(folder.path(), &["add", "--force", "pirap"]);
    let before = snapshot(&folder.path().join("pirap"));
    let mut request = save("b", Some(base));
    request.secrets.remove = secret("").into_keys().collect();
    let refused = refused("pirap/environments/dev.secret", TrackedByGit);
    assert_eq!(documents.save(request), Err(refused));
    assert_eq!(snapshot(&folder.path().join("pirap")), before);
}

#[test]
fn a_line_that_git_reads_differently_does_not_count_as_a_rule() {
    let folder = temporary();
    new_repository(folder.path());
    let rules = [
        "*.secret",
        "*.local",
        "/history/",
        "/drafts/",
        "/.state/",
        "/.gitignore",
    ];
    for ending in ["\t", "\u{b}", "\u{c}", " \t", "\\ ", "\r\r"] {
        let exceptions = rules.map(|rule| format!("!{rule}\n")).concat();
        let lines = rules.map(|rule| format!("{rule}{ending}\n")).concat();
        write(
            &folder.path().join("pirap/.gitignore"),
            &(exceptions + &lines),
        );
        let documents = open(folder.path()).documents;
        let base = documents.load(&dev()).ok().map(|loaded| loaded.hash);
        let saved = documents.save(save_with_secret("a", "hunter2", base));
        assert!(saved.is_ok(), "{ending:?}: {saved:?}");
        let taken = files::private_files_in_index(folder.path());
        assert_eq!(taken, Vec::<String>::new(), "{ending:?}");
    }
}

#[test]
fn a_secret_is_not_written_through_a_temporary_file_that_git_could_take() {
    let folder = temporary();
    new_repository(folder.path());
    let documents = open(folder.path()).documents;
    let base = documents.save(save("a", None)).unwrap();
    let state = folder.path().join("pirap/.state");
    git(&state, &["init", "--quiet"]);
    let before = snapshot(&folder.path().join("pirap"));
    let refused = refused("pirap/.state/tmp", NotIgnored);
    let saved = documents.save(save_with_secret("b", "hunter2", Some(base)));
    assert_eq!(saved, Err(refused.clone()));
    let drafted = documents.save_draft(&draft(), &SecretMap::new());
    assert_eq!(drafted, Err(refused));
    assert_eq!(snapshot(&folder.path().join("pirap")), before);
}

fn exposed(file: &str, reason: NotPrivate) -> ExposedFile {
    ExposedFile {
        file: file.to_owned(),
        reason,
    }
}

#[test]
fn private_files_that_git_could_take_are_named() {
    let folder = temporary();
    let at = |name: &str| folder.path().join(name);
    let shop = at("shop");
    fs::create_dir(&shop).unwrap();
    let files = open(&shop);
    let documents = &files.documents;
    documents
        .save(save_with_secret("a", "hunter2", None))
        .unwrap();
    documents.change_locals(&dev(), locals()).unwrap();
    documents.save_draft(&draft(), &secret("hunter2")).unwrap();
    let _ = files.history.append(entry(1)).unwrap();
    assert_eq!(documents.exposed_files(), Ok(Vec::new()), "no git");
    new_repository(folder.path());
    let outer = at(".gitignore");
    write(&outer, "!*.secret\n!pirap\n");
    write(&shop.join("pirap/history/.gitkeep"), "");
    write(&shop.join("pirap/environments/note.txt"), "");
    symlink("dev.yaml", shop.join("pirap/environments/link.secret")).unwrap();
    git(
        folder.path(),
        &["add", "--force", "shop/pirap/history/.gitkeep"],
    );
    assert_eq!(documents.exposed_files(), Ok(Vec::new()));

    let deeper = shop.join("pirap/environments/.gitignore");
    write(&deeper, "!*.secret\n");
    let secret_file = "pirap/environments/dev.secret";
    let open_secret = exposed(secret_file, NotIgnored);
    assert_eq!(documents.exposed_files(), Ok(vec![open_secret.clone()]));
    write(&shop.join("pirap/.gitignore"), "!*.local\n!/drafts/\n");
    assert_eq!(documents.exposed_files(), Ok(vec![open_secret]));
    assert_eq!(fs::read_to_string(&deeper).unwrap(), "!*.secret\n");
    assert_eq!(fs::read_to_string(&outer).unwrap(), "!*.secret\n!pirap\n");

    fs::remove_file(&deeper).unwrap();
    git(folder.path(), &["add", "--force", "shop/pirap"]);
    let everything = [
        "pirap/.state/tmp/left.secret",
        "pirap/drafts/@nogit/environments/dev.secret",
        "pirap/drafts/@nogit/environments/dev.yaml",
        "pirap/environments/DEV2.SECRET",
        "pirap/environments/dev.local",
        "pirap/environments/dev.secret",
    ];
    for new in [
        "pirap/.state/tmp/left.secret",
        "pirap/environments/DEV2.SECRET",
    ] {
        write(&shop.join(new), "hunter2");
        git(&shop, &["add", "--force", new]);
    }
    let of_history = ["index", "jsonl"].map(|ending| format!("pirap/history/00000001.{ending}"));
    let everything = everything.map(str::to_owned).into_iter().chain(of_history);
    let everything = everything.map(|file| exposed(&file, TrackedByGit));
    assert_eq!(documents.exposed_files(), Ok(everything.collect()));
}

const COMPOSED: &str = "caf\u{e9}";
const DECOMPOSED: &str = "cafe\u{301}";

#[test]
fn the_rules_of_a_repository_name_the_folder_as_git_does() {
    let rules = |name: &str| {
        [
            "**/*.secret",
            "**/*.local",
            "history/",
            "drafts/",
            ".state/",
        ]
        .map(|rule| format!("/{name}/pirap/{rule}\n"))
        .concat()
    };
    for (composes, spelling, other) in [
        ("true", COMPOSED, DECOMPOSED),
        ("false", DECOMPOSED, COMPOSED),
    ] {
        let folder = temporary();
        new_repository(folder.path());
        git(
            folder.path(),
            &["config", "core.precomposeunicode", composes],
        );
        let shop = folder.path().join(DECOMPOSED);
        write(&shop.join("pirap/environments/dev.secret"), "hunter2");
        let file = folder.path().join(".gitignore");
        write(&file, &rules(other));
        for _ in 0..2 {
            drop(open(&shop));
            let expected = rules(other) + &rules(spelling);
            assert_eq!(fs::read_to_string(&file).unwrap(), expected, "{composes}");
        }
        fs::remove_file(shop.join("pirap/.gitignore")).unwrap();
        git(folder.path(), &["add", "-A"]);
        assert_eq!(git(folder.path(), &["ls-files"]), ".gitignore\n");
    }
}

#[test]
fn the_rules_cover_both_spellings_when_the_repository_does_not_tell_which() {
    for composes in ["true", "false"] {
        let folder = temporary();
        let config = folder.path().join("gitconfig");
        write(
            &config,
            &format!("[core]\n\tprecomposeunicode = {composes}\n"),
        );
        let repo = folder.path().join("repo");
        let git = |arguments: &[&str]| {
            let output = Command::new("git")
                .args(arguments)
                .current_dir(&repo)
                .env("GIT_CONFIG_GLOBAL", &config)
                .env("GIT_CONFIG_NOSYSTEM", "1")
                .output()
                .unwrap();
            assert!(output.status.success(), "{arguments:?}");
            String::from_utf8(output.stdout).unwrap()
        };
        let shop = repo.join(DECOMPOSED);
        write(&shop.join("pirap/environments/dev.secret"), "hunter2");
        git(&["init", "--quiet"]);
        let set_here = git(&["config", "--local", "--list"]);
        assert!(!set_here.contains("precompose"), "{set_here}");
        let documents = open(&shop).documents;
        assert_eq!(documents.exposed_files(), Ok(Vec::new()));
        fs::remove_file(shop.join("pirap/.gitignore")).unwrap();
        git(&["add", "-A"]);
        assert_eq!(git(&["ls-files"]), ".gitignore\n", "{composes}");
    }
}

#[test]
fn a_rule_for_a_file_is_read_in_the_spelling_of_git() {
    for composes in ["true", "false", "unknown"] {
        let folder = temporary();
        new_repository(folder.path());
        let set = ["config", "core.precomposeunicode", composes];
        let unset = ["config", "--unset", "core.precomposeunicode"];
        let is_unknown = composes == "unknown";
        git(folder.path(), if is_unknown { &unset } else { &set });
        let documents = open(folder.path()).documents;
        let environments = folder.path().join("pirap/environments");
        write(
            &environments.join(format!("{DECOMPOSED}.secret")),
            "pirap: 1\n",
        );
        let line = format!("!{COMPOSED}.secret\n");
        write(&environments.join(".gitignore"), &line);
        git(folder.path(), &["add", "-A"]);
        let is_taken = git(folder.path(), &["ls-files"]).contains(".secret");
        git(folder.path(), &["reset", "--quiet"]);
        let found = documents.exposed_files().unwrap();
        assert_eq!(is_taken, composes == "true");
        let could_be_taken = is_taken || is_unknown;
        assert_eq!(!found.is_empty(), could_be_taken, "{composes}: {found:?}");
        let saved = documents.save(SaveRequest {
            path: path(&format!("environments/{COMPOSED}.yaml")),
            ..save_with_secret("a", "hunter2", None)
        });
        assert_eq!(saved.is_err(), could_be_taken, "{composes}: {saved:?}");
    }
}

#[test]
fn a_repository_inside_the_private_folder_exposes_what_is_in_it() {
    let folder = temporary();
    new_repository(folder.path());
    let documents = open(folder.path()).documents;
    documents.save_draft(&draft(), &SecretMap::new()).unwrap();
    git(&folder.path().join("pirap/drafts"), &["init", "--quiet"]);
    let file = "pirap/drafts/@nogit/environments/dev.yaml";
    let open_draft = exposed(file, NotIgnored);
    assert_eq!(documents.exposed_files(), Ok(vec![open_draft]));
}

#[test]
fn every_private_place_is_checked() {
    let folder = temporary();
    new_repository(folder.path());
    let files = open(folder.path());
    files.documents.save(save("a", None)).unwrap();
    let local = "pirap/environments/dev.local";
    let draft_file = "pirap/drafts/@nogit/environments/dev.yaml";
    let draft_secret = "pirap/drafts/@nogit/environments/dev.secret";
    let state = "pirap/.state/state.yaml";
    for file in [local, draft_file, draft_secret, state, VAULT] {
        track(folder.path(), file);
    }
    let documents = &files.documents;
    assert_eq!(
        documents.change_locals(&dev(), locals()),
        Err(refused(local, TrackedByGit))
    );
    assert_eq!(
        documents.save_draft(&draft(), &secret("hunter2")),
        Err(refused(draft_secret, TrackedByGit))
    );
    assert_eq!(
        documents.save_draft(&draft(), &SecretMap::new()),
        Err(refused(draft_file, TrackedByGit))
    );
    assert_eq!(
        documents.save_state(&WorkspaceState::default()),
        Err(refused(state, TrackedByGit))
    );
    assert_eq!(
        put_in_the_vault(documents, "key", "hunter2"),
        Err(refused(VAULT, TrackedByGit))
    );
    for file in [local, draft_file, draft_secret, state, VAULT] {
        assert_eq!(fs::read(folder.path().join(file)).unwrap(), b"", "{file}");
    }
}

fn ids(history: &dyn HistoryStore) -> Vec<u128> {
    let query = HistoryQuery {
        menu: HistoryMenu::Workspace,
        filter: HistoryFilter::default(),
        older_than: None,
        limit: NonZeroUsize::new(10).unwrap(),
    };
    let found = history.query(&query).unwrap().newest_first;
    (0..10)
        .rev()
        .filter(|number| {
            found
                .iter()
                .any(|entry| entry.stamp.id == EntryId::new(*number))
        })
        .collect()
}

#[test]
fn history_that_git_tracks_gets_no_entry() {
    for name in ["00000001.jsonl", "00000001.index"] {
        let folder = temporary();
        new_repository(folder.path());
        let history = open(folder.path()).history;
        let _ = history.append(entry(1)).unwrap();
        let file = format!("pirap/history/{name}");
        git(folder.path(), &["add", "--force", &file]);
        let before = snapshot(&folder.path().join("pirap/history"));
        let refused = HistoryError::NotPrivate {
            file: file.clone(),
            reason: TrackedByGit,
        };
        assert_eq!(history.append(entry(2)), Err(refused.clone()));
        let old = history.prune(PruneRule::Everything, entry(3).stamp);
        assert_eq!(old.map(|_| ()), Err(refused));
        assert_eq!(snapshot(&folder.path().join("pirap/history")), before);
        git(folder.path(), &["rm", "--quiet", "--cached", &file]);
        let _ = history.append(entry(4)).unwrap();
        assert_eq!(ids(&history), [4, 1]);
    }
}

#[test]
fn a_tracked_segment_is_not_repaired_and_not_made_again() {
    let folder = temporary();
    new_repository(folder.path());
    let history = open(folder.path()).history;
    let _ = history.append(entry(1)).unwrap();
    let file = "pirap/history/00000001.jsonl";
    let refused = HistoryError::NotPrivate {
        file: file.to_owned(),
        reason: TrackedByGit,
    };
    let torn = fs::read_to_string(folder.path().join(file)).unwrap() + "{\"torn";
    write(&folder.path().join(file), &torn);
    git(folder.path(), &["add", "--force", file]);
    assert_eq!(history.append(entry(2)), Err(refused.clone()));
    let left = fs::read_to_string(folder.path().join(file)).unwrap();
    assert_eq!(left, torn);
    fs::remove_dir_all(folder.path().join("pirap/history")).unwrap();
    assert_eq!(history.append(entry(2)), Err(refused));
    assert!(!folder.path().join(file).exists());
}

#[test]
fn a_prune_that_git_forbids_changes_and_tells_nothing() {
    const DAY: i64 = 24 * 60 * 60 * 1000;
    for tracked in ["00000001.jsonl", "00000002.jsonl"] {
        let folder = temporary();
        new_repository(folder.path());
        let history = open(folder.path()).history;
        let _ = history.append(entry_at(1, 0)).unwrap();
        let _ = history.append(entry_at(2, 100 * DAY)).unwrap();
        let file = format!("pirap/history/{tracked}");
        git(folder.path(), &["add", "--force", &file]);
        let before = snapshot(&folder.path().join("pirap/history"));
        let days = NonZeroU32::new(10).unwrap();
        let rule = PruneRule::OlderThan { days };
        let refused = Err(HistoryError::NotPrivate {
            file: file.clone(),
            reason: TrackedByGit,
        });
        let pruned = history.prune(rule, entry_at(3, 100 * DAY).stamp);
        assert_eq!(pruned.map(|_| ()), refused);
        assert_eq!(snapshot(&folder.path().join("pirap/history")), before);
        git(folder.path(), &["rm", "--quiet", "--cached", &file]);
        let _ = history.append(entry_at(4, 100 * DAY)).unwrap();
        assert_eq!(ids(&history), [4, 2, 1]);
    }
}

#[test]
fn a_rule_deeper_in_the_folder_cannot_open_the_private_files() {
    let folder = temporary();
    new_repository(folder.path());
    let documents = open(folder.path()).documents;
    let first = documents
        .save(save_with_secret("a", "hunter1", None))
        .unwrap();
    let rules = folder.path().join("pirap/environments/.gitignore");
    let secret_file = "pirap/environments/dev.secret";
    for text in ["!*.secret\n", "!dev.secret\n", "*\n!/dev.*\n"] {
        write(&rules, text);
        let before = snapshot(&folder.path().join("pirap"));
        let saved = documents.save(save_with_secret("b", "hunter2", Some(first)));
        assert_eq!(saved, Err(refused(secret_file, NotIgnored)), "{text}");
        assert_eq!(snapshot(&folder.path().join("pirap")), before);
        assert!(git(folder.path(), &["status", "--porcelain", "-uall"]).contains("dev.secret"));
    }
    write(&rules, "!*.yaml\n");
    documents
        .save(save_with_secret("b", "hunter2", Some(first)))
        .unwrap();
}

#[test]
fn rules_behind_a_link_do_not_count_because_git_does_not_read_them() {
    let folder = temporary();
    let outside = temporary();
    new_repository(folder.path());
    let rules = folder.path().join("pirap/environments/.gitignore");
    fs::create_dir_all(rules.parent().unwrap()).unwrap();
    write(&outside.path().join("rules"), "!*.secret\n");
    symlink(outside.path().join("rules"), &rules).unwrap();
    let documents = open(folder.path()).documents;
    documents
        .save(save_with_secret("a", "hunter2", None))
        .unwrap();
    assert!(!git(folder.path(), &["status", "--porcelain", "-uall"]).contains("dev.secret"));
}

#[test]
fn another_spelling_of_the_same_file_counts_as_tracked() {
    let folder = temporary();
    new_repository(folder.path());
    write(&folder.path().join("probe"), "");
    if !folder.path().join("PROBE").exists() {
        return;
    }
    let documents = open(folder.path()).documents;
    track(folder.path(), "pirap/environments/DEV.Secret");
    let saved = documents.save(save_with_secret("a", "hunter2", None));
    let refused = refused("pirap/environments/dev.secret", TrackedByGit);
    assert_eq!(saved, Err(refused));
}

#[test]
fn a_repository_inside_the_workspace_answers_for_its_own_files() {
    let folder = temporary();
    new_repository(folder.path());
    let pirap = folder.path().join("pirap");
    new_repository(&pirap);
    track(&pirap, "environments/dev.secret");
    let documents = open(folder.path()).documents;
    let saved = documents.save(save_with_secret("a", "hunter2", None));
    let refused = refused("pirap/environments/dev.secret", TrackedByGit);
    assert_eq!(saved, Err(refused));
}

#[test]
fn a_file_that_a_sparse_checkout_hides_counts_as_tracked() {
    let folder = temporary();
    new_repository(folder.path());
    track(folder.path(), "pirap/environments/dev.secret");
    track(folder.path(), "src/main.rs");
    let sparse = ["sparse-checkout", "set", "--cone", "--sparse-index", "src"];
    git(folder.path(), &sparse);
    assert!(!folder.path().join("pirap").exists());
    let documents = open(folder.path()).documents;
    let saved = documents.save(save_with_secret("a", "hunter2", None));
    let refused = refused("pirap/environments/dev.secret", TrackedByGit);
    assert_eq!(saved, Err(refused));
}

#[test]
fn a_folder_without_git_keeps_secrets_as_before() {
    let folder = temporary();
    let documents = open(folder.path()).documents;
    documents
        .save(save_with_secret("a", "hunter2", None))
        .unwrap();
    new_repository(folder.path());
    let base = documents.load(&dev()).unwrap().hash;
    documents
        .save(save_with_secret("b", "hunter3", Some(base)))
        .unwrap();
}

#[test]
fn values_of_the_vault_come_back_from_a_file_that_only_the_owner_reads() {
    let folder = temporary();
    let (one, two) = (open(folder.path()), open(folder.path()));
    assert_eq!(one.documents.load_vault(), Ok(VaultValues::new()));
    put_in_the_vault(&one.documents, "a key: #1", "007").unwrap();
    let all = put_in_the_vault(&two.documents, "other", "two\nlines").unwrap();
    assert_eq!(all.get("a key: #1"), Some(&SecretValue::new("007")));
    assert_eq!(one.documents.load_vault(), Ok(all));
    assert_eq!(mode(&folder.path().join(VAULT)), 0o600);
    one.documents.change_vault(&VaultValues::clear).unwrap();
    assert!(!folder.path().join(VAULT).exists());
}

#[test]
fn a_value_of_the_vault_stays_out_of_the_index_when_everything_is_added() {
    let folder = temporary();
    new_repository(folder.path());
    let documents = open(folder.path()).documents;
    documents.save(save("a", None)).unwrap();
    put_in_the_vault(&documents, "key", "hunter2").unwrap();
    git(folder.path(), &["add", "--all"]);
    assert!(is_in_index(folder.path(), "pirap:"));
    assert!(!is_in_index(folder.path(), "hunter2"));
    assert_eq!(git(folder.path(), &["ls-files", VAULT]), "");
}

#[test]
fn a_broken_vault_is_kept_aside_and_its_error_tells_no_value() {
    let folder = temporary();
    let documents = open(folder.path()).documents;
    write(&folder.path().join(VAULT), "values: [hunter2");
    let error = documents.load_vault().unwrap_err();
    assert!(matches!(error, StoreError::Parse { .. }));
    assert!(!format!("{error:?} {error}").contains("hunter2"));
    put_in_the_vault(&documents, "key", "new").unwrap();
    let aside = folder.path().join("pirap/vault.unreadable-1.secret");
    assert_eq!(fs::read_to_string(&aside).unwrap(), "values: [hunter2");
    assert_eq!(mode(&aside), 0o600);
}

#[test]
fn a_vault_that_breaks_twice_keeps_both_old_texts() {
    let folder = temporary();
    let documents = open(folder.path()).documents;
    let broken = ["values: [first", "values: [second"];
    for text in broken {
        write(&folder.path().join(VAULT), text);
        put_in_the_vault(&documents, "key", "new").unwrap();
    }
    let files = fs::read_dir(folder.path().join("pirap")).unwrap();
    let texts: Vec<String> = files
        .filter_map(|file| fs::read_to_string(file.unwrap().path()).ok())
        .collect();
    for text in broken {
        assert!(texts.iter().any(|kept| kept == text), "{text} is lost");
    }
}

#[test]
fn a_collection_keeps_the_vault_in_its_own_workspace_until_it_is_taken_back() {
    let folder = temporary();
    let (shop, pay) = (root(Path::new("/work/shop")), root(Path::new("/work/pay")));
    let orders = path("collections/orders/collection.yaml");
    let bills = path("collections/bills/collection.yaml");
    let app = || AppFolder::at(folder.path());
    app().allow_the_vault(&shop, &orders).unwrap();
    app().allow_the_vault(&shop, &bills).unwrap();
    let both = [orders.clone(), bills.clone()].into();
    assert_eq!(app().collections_with_the_vault(&shop), Ok(both));
    assert_eq!(app().collections_with_the_vault(&pay), Ok([].into()));
    app().forbid_the_vault(&shop, &orders).unwrap();
    app().forbid_the_vault(&shop, &orders).unwrap();
    assert_eq!(app().collections_with_the_vault(&shop), Ok([bills].into()));
}

#[test]
fn the_hosts_of_a_page_stay_in_their_own_workspace_until_taken_back_or_drawn_anew() {
    let folder = temporary();
    let (shop, pay) = (root(Path::new("/work/shop")), root(Path::new("/work/pay")));
    let app = || AppFolder::at(folder.path());
    let answer = |template: &str, host: &str, moment| PageAnswer {
        script: PageScript {
            document: orders(),
            moment,
        },
        template: ContentHash::of(template.as_bytes()),
        host: PageHost::of(host).unwrap(),
        is_allowed: true,
    };
    let (before, after) = (ScriptMoment::BeforeRequest, ScriptMoment::AfterAnswer);
    let cdn = answer("one", "https://cdn.test", after);
    let maps = answer("one", "http://maps.test:8080", after);
    let other = answer("other", "https://cdn.test", before);
    for one in [&cdn, &maps, &other] {
        app().answer_for_a_page(&shop, one.clone()).unwrap();
    }
    let all = [cdn.clone(), maps.clone(), other.clone()].into();
    assert_eq!(app().page_answers(&shop), Ok(all));
    assert_eq!(app().page_answers(&pay), Ok([].into()));
    app()
        .take_back_a_page_answer(&shop, &cdn.script, &cdn.host)
        .unwrap();
    assert_eq!(app().page_answers(&shop), Ok([maps, other.clone()].into()));
    let anew = answer("two", "https://cdn.test", after);
    app().answer_for_a_page(&shop, anew.clone()).unwrap();
    assert_eq!(app().page_answers(&shop), Ok([anew, other].into()));
}

fn orders() -> DocPath {
    path("collections/orders/collection.yaml")
}

const PATHS: &str = "pirap/collections/orders/certificates.local";

fn choose_a_file(documents: &dyn DocumentStore, collection: &DocPath) {
    let row = CertificateId::parse("c1").unwrap();
    let files = CertificateFiles::Pem {
        certificate: "/keys/made-up.pem".to_owned(),
        key: "/keys/made-up.key".to_owned(),
    };
    let change = |paths: &mut CertificatePaths| {
        paths.insert(row.clone(), files.clone());
    };
    let changed = documents.change_certificates(collection, &change).unwrap();
    assert_eq!(documents.load_certificates(collection), Ok(changed));
}

#[test]
fn the_files_of_certificates_stay_on_this_computer_until_the_collection_is_deleted() {
    let folder = temporary();
    new_repository(folder.path());
    let documents = open(folder.path()).documents;
    let saved = documents.save(SaveRequest {
        path: orders(),
        document: save_guard::clear(Document::Collection(Group::default())),
        secrets: SecretChanges::default(),
        base: None,
    });
    let hash = saved.unwrap();
    choose_a_file(&documents, &orders());
    assert_eq!(mode(&folder.path().join(PATHS)), 0o600);
    git(folder.path(), &["add", "--all"]);
    assert!(!is_in_index(folder.path(), "made-up"));
    assert_eq!(documents.list().unwrap().without_yaml, []);
    let refused = documents.load_certificates(&dev());
    assert!(matches!(refused, Err(StoreError::UnsupportedKind(_))));
    documents
        .delete(&orders(), &hash, PrivateFiles::Remove)
        .unwrap();
    assert!(!folder.path().join("pirap/collections/orders").exists());
}

#[test]
fn a_broken_list_of_certificate_files_is_kept_aside_and_its_error_tells_no_path() {
    let folder = temporary();
    new_repository(folder.path());
    let documents = open(folder.path()).documents;
    let collection = path("collections/app.local.dev/collection.yaml");
    let beside = folder.path().join("pirap/collections/app.local.dev");
    let broken = [
        "certificates: [/keys/made-up-1",
        "certificates: [/keys/made-up-2",
    ];
    for text in broken {
        write(&beside.join("certificates.local"), text);
        let error = documents.load_certificates(&collection).unwrap_err();
        assert!(matches!(error, StoreError::Parse { .. }));
        assert!(!format!("{error:?} {error}").contains("made-up"));
        choose_a_file(&documents, &collection);
    }
    for (number, text) in (1..).zip(broken) {
        let aside = beside.join(format!("certificates.unreadable-{number}.local.local"));
        assert_eq!(fs::read_to_string(&aside).unwrap(), text);
        assert_eq!(mode(&aside), 0o600);
    }
    assert_eq!(documents.list().unwrap().without_yaml, []);
    git(folder.path(), &["add", "--all"]);
    assert!(!is_in_index(folder.path(), "made-up"));
}

fn orders_as(
    documents: &dyn DocumentStore,
    copy: &DocPath,
    removals: Vec<(DocPath, PrivateFiles)>,
) -> ManyChanges {
    ManyChanges {
        as_read: vec![AsRead {
            path: orders(),
            hash: documents.load(&orders()).unwrap().hash,
            private: PrivateValues::default(),
        }],
        writes: vec![NewContent {
            path: copy.clone(),
            text: NewText::CopyOf(orders()),
            secrets: SecretMap::new(),
            locals: LocalMap::new(),
            as_open_as: Some(orders()),
            beside: PrivateValues::default(),
        }],
        removals,
    }
}

#[test]
fn a_copy_of_a_collection_takes_the_certificate_files_along_and_its_undo_removes_them() {
    let folder = temporary();
    write(
        &folder.path().join("pirap").join(orders().as_str()),
        "pirap: 1\n",
    );
    let documents = open(folder.path()).documents;
    choose_a_file(&documents, &orders());
    let before = snapshot(folder.path());
    let copy = path("collections/orders-copy/collection.yaml");
    let undo = documents.change_many(orders_as(&documents, &copy, Vec::new()));
    let undo = undo.unwrap();
    let known = documents.load_certificates(&orders()).unwrap();
    assert_eq!(documents.load_certificates(&copy), Ok(known));
    undo.put_back().unwrap();
    assert_eq!(snapshot(folder.path()), before);
}

const A_BROKEN_LIST: &str = "certificates: [/keys/made-up";

fn write_orders_with_a_broken_list(folder: &Path) {
    write(&folder.join("pirap").join(orders().as_str()), "pirap: 1\n");
    write(&folder.join(PATHS), A_BROKEN_LIST);
}

#[test]
fn a_copy_of_a_collection_with_a_broken_list_of_certificate_files_has_no_list() {
    let folder = temporary();
    write_orders_with_a_broken_list(folder.path());
    let documents = open(folder.path()).documents;
    let before = snapshot(folder.path());
    let copy = path("collections/orders-copy/collection.yaml");
    let undo = documents.change_many(orders_as(&documents, &copy, Vec::new()));
    let undo = undo.unwrap();
    assert!(documents.load(&copy).is_ok());
    let copied = folder.path().join("pirap/collections/orders-copy");
    assert!(!copied.join("certificates.local").exists());
    assert_eq!(
        documents.load_certificates(&copy),
        Ok(CertificatePaths::new())
    );
    let kept = fs::read_to_string(folder.path().join(PATHS)).unwrap();
    assert_eq!(kept, A_BROKEN_LIST);
    undo.put_back().unwrap();
    assert_eq!(snapshot(folder.path()), before);
}

#[test]
fn a_collection_that_moves_takes_a_broken_list_of_certificate_files_along_as_it_is() {
    let folder = temporary();
    write_orders_with_a_broken_list(folder.path());
    let documents = open(folder.path()).documents;
    let before = snapshot(folder.path());
    let moved = path("collections/sales/collection.yaml");
    let removals = vec![(orders(), PrivateFiles::Remove)];
    let undo = documents.change_many(orders_as(&documents, &moved, removals));
    let undo = undo.unwrap();
    let list = folder
        .path()
        .join("pirap/collections/sales/certificates.local");
    assert_eq!(fs::read_to_string(&list).unwrap(), A_BROKEN_LIST);
    assert!(!folder.path().join(PATHS).exists());
    undo.put_back().unwrap();
    assert_eq!(snapshot(folder.path()), before);
}
