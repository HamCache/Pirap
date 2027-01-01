#![cfg(feature = "testing")]

use std::num::{NonZeroU32, NonZeroUsize};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use pirap_application::ports::{
    AppStore, Appended, Clock, DocumentStore, EditorError, EditorOpener, GitReader, HistoryQuery,
    HistoryStore, IdSource, LocalChanges, PruneRule, SaveRequest, SecretChanges, StoreError,
    WatchEvent, Watcher, Workspaces,
};
use pirap_application::save_guard;
use pirap_application::testing::{
    CountingIds, ManualClock, ManualWatcher, MemoryApp, MemoryDocuments, MemoryGit, MemoryHistory,
    MemoryWorkspace, MemoryWorkspaces, RecordingEditor,
};
use pirap_domain::{
    Actor, BranchKey, CommitId, CommitInfo, ContentHash, DocPath, Document, Draft, Environment,
    Event, EventStamp, Head, HistoryEntry, HistoryFilter, HistoryLimits, HistoryMenu, SecretMap,
    SecretSlot, SecretValue, Timestamp, VarName, Variable, WorkspaceRoot,
};

fn dev() -> DocPath {
    "environments/dev.yaml".parse().expect("a valid path")
}

fn environment(value: &str) -> Document {
    let name = VarName::parse("base_url").expect("a valid name");
    Document::Environment(Environment {
        variables: vec![Variable::plain(name, value)],
        ..Environment::default()
    })
}

fn save(value: &str, base: Option<ContentHash>) -> SaveRequest {
    SaveRequest {
        path: dev(),
        document: save_guard::clear(environment(value)),
        secrets: SecretChanges::default(),
        base,
    }
}

fn token() -> SecretSlot {
    SecretSlot::parse("variables/token").expect("a valid slot")
}

#[test]
fn a_save_needs_the_hash_that_was_read() {
    let store = MemoryDocuments::default();
    let first = store.save(save("a", None)).unwrap();
    assert_eq!(
        store.save(save("b", None)),
        Err(StoreError::Conflict {
            path: dev(),
            on_disk: Some(first)
        })
    );
    let second = store.save(save("b", Some(first))).unwrap();
    assert_ne!(first, second);

    store.edit_outside(dev(), environment("theirs"));
    let theirs = store.load(&dev()).unwrap().hash;
    assert_eq!(
        store.save(save("mine", Some(second))),
        Err(StoreError::Conflict {
            path: dev(),
            on_disk: Some(theirs)
        })
    );
    assert_eq!(store.load(&dev()).unwrap().document, environment("theirs"));

    store.delete_outside(&dev());
    assert_eq!(
        store.save(save("mine", Some(theirs))),
        Err(StoreError::Conflict {
            path: dev(),
            on_disk: None
        })
    );
}

#[test]
fn secrets_and_locals_change_without_touching_the_document() {
    let store = MemoryDocuments::with([(dev(), environment("a"))]);
    let before = store.load(&dev()).unwrap();
    let name = VarName::parse("order_id").unwrap();
    store
        .change_secrets(
            &dev(),
            SecretChanges {
                set: SecretMap::from([(token(), SecretValue::new("s"))]),
                ..SecretChanges::default()
            },
        )
        .unwrap();
    store
        .change_locals(
            &dev(),
            LocalChanges {
                set: [(name.clone(), "1042".into())].into(),
                ..LocalChanges::default()
            },
        )
        .unwrap();
    let hash = store.save(save("b", Some(before.hash))).unwrap();
    let loaded = store.load(&dev()).unwrap();
    assert_eq!(loaded.secrets[&token()], SecretValue::new("s"));
    assert_eq!(loaded.locals[&name].text(), "1042");

    let mut request = save("c", Some(hash));
    request.secrets.remove.insert(token());
    store.save(request).unwrap();
    let remove = LocalChanges {
        remove: [name].into(),
        ..LocalChanges::default()
    };
    store.change_locals(&dev(), remove).unwrap();
    let loaded = store.load(&dev()).unwrap();
    assert!(loaded.secrets.is_empty() && loaded.locals.is_empty());
}

#[test]
fn a_draft_belongs_to_its_branch() {
    let store = MemoryDocuments::default();
    let main: BranchKey = "branch:main".parse().unwrap();
    let draft = Draft {
        path: dev(),
        branch: main.clone(),
        base: None,
        changed_at: Timestamp::from_millis(5),
        typed_over_scripts: Default::default(),
        scripts_wrote_last: Default::default(),
        document: environment("draft"),
    };
    store.save_draft(&draft, &SecretMap::new()).unwrap();
    assert_eq!(store.list_drafts().unwrap().len(), 1);
    assert_eq!(store.load_draft(&BranchKey::NoGit, &dev()), Ok(None));
    let loaded = store.load_draft(&main, &dev()).unwrap().unwrap();
    assert_eq!(loaded.draft, draft);
    store.discard_draft(&main, &dev()).unwrap();
    assert_eq!(store.load_draft(&main, &dev()), Ok(None));
}

#[test]
fn a_planned_failure_happens_once() {
    let store = MemoryDocuments::default();
    store.fail_next(StoreError::DiskFull);
    assert_eq!(store.save(save("a", None)), Err(StoreError::DiskFull));
    assert!(store.save(save("a", None)).is_ok());
}

fn entry(ids: &CountingIds, clock: &ManualClock) -> HistoryEntry {
    HistoryEntry {
        stamp: stamp(ids, clock),
        event: Event::Deleted { document: dev() },
        bodies: None,
    }
}

fn stamp(ids: &CountingIds, clock: &ManualClock) -> EventStamp {
    let now = clock.now();
    EventStamp {
        id: ids.next_id(now),
        at: now,
        actor: Actor::User,
        branch: BranchKey::NoGit,
        commit: None,
    }
}

#[test]
fn history_pages_from_the_newest_without_gaps() {
    let (history, ids) = (MemoryHistory::default(), CountingIds::default());
    let clock = ManualClock::at(Timestamp::from_millis(0));
    for index in 0..5 {
        clock.advance_millis(index % 2);
        assert_eq!(history.append(entry(&ids, &clock)), Ok(Appended::Written));
    }
    let mut query = HistoryQuery {
        menu: HistoryMenu::Workspace,
        filter: HistoryFilter::default(),
        older_than: None,
        limit: NonZeroUsize::new(2).unwrap(),
    };
    let mut seen = Vec::new();
    loop {
        let page = history.query(&query).unwrap();
        seen.extend(page.newest_first.iter().map(|entry| entry.stamp.id));
        query.older_than = page.next;
        if page.next.is_none() {
            break;
        }
    }
    let mut written: Vec<_> = history.written().iter().map(|e| e.stamp.id).collect();
    written.reverse();
    assert_eq!(seen, written);
    let counts = history.counts(&HistoryFilter::default()).unwrap();
    assert_eq!(counts.of(HistoryMenu::Workspace), 5);
    assert_eq!(counts.of(HistoryMenu::Request), 0);
}

#[test]
fn events_wait_while_the_disk_is_full() {
    let (history, ids) = (MemoryHistory::default(), CountingIds::default());
    let clock = ManualClock::at(Timestamp::from_millis(10));
    history.set_disk_full(true);
    let since = clock.now();
    for entries in 1..=2 {
        assert_eq!(
            history.append(entry(&ids, &clock)),
            Ok(Appended::WaitingForSpace {
                entries,
                since,
                dropped: 0
            })
        );
        clock.advance_millis(1);
    }
    assert!(history.written().is_empty());
    history.set_disk_full(false);
    assert_eq!(history.write_waiting(), Ok(Appended::Written));
    assert_eq!(history.written().len(), 2);
}

#[test]
fn a_prune_records_itself() {
    let (history, ids) = (MemoryHistory::default(), CountingIds::default());
    let day = 24 * 60 * 60 * 1000;
    let clock = ManualClock::at(Timestamp::from_millis(0));
    for _ in 0..3 {
        let _ = history.append(entry(&ids, &clock)).unwrap();
        clock.advance_millis(day);
    }
    let limits = HistoryLimits {
        days: NonZeroU32::new(1).unwrap(),
        ..HistoryLimits::default()
    };
    let report = history
        .prune(PruneRule::KeepWithin(limits), stamp(&ids, &clock))
        .unwrap();
    assert_eq!((report.removed, report.remaining), (2, 1));
    let last = history.written().pop().unwrap();
    assert!(matches!(
        last.event,
        Event::HistoryPruned { removed: 2, .. }
    ));
    let report = history
        .prune(PruneRule::KeepWithin(limits), stamp(&ids, &clock))
        .unwrap();
    assert_eq!(report.removed, 0);
    assert_eq!(history.written().len(), 2);
}

#[test]
fn a_dropped_watch_stops_and_a_live_one_gets_events() {
    let watcher = ManualWatcher::default();
    let seen = Arc::new(Mutex::new(Vec::new()));
    let sink = seen.clone();
    let handle = watcher
        .start(Arc::new(move |event| sink.lock().unwrap().push(event)))
        .unwrap();
    let files = [PathBuf::from("/work/.env")];
    handle.watch_source_files(&files).unwrap();
    assert_eq!(watcher.source_files(), files);
    assert_eq!(watcher.send(&WatchEvent::RefsChanged), 1);
    drop(handle);
    assert_eq!(watcher.send(&WatchEvent::RefsChanged), 0);
    assert_eq!(*seen.lock().unwrap(), [WatchEvent::RefsChanged]);
}

#[test]
fn commits_come_in_pages() {
    let git = MemoryGit::without_repository();
    let commit = |number: u8| CommitInfo {
        id: CommitId::parse(&format!("{number:040x}")).unwrap(),
        parents: Vec::new(),
        author: String::new(),
        committed_at: Timestamp::default(),
        summary: String::new(),
        refs: Vec::new(),
    };
    git.set_history(Vec::new(), (0..3).map(commit).collect());
    let limit = NonZeroUsize::new(2).unwrap();
    let first = git.commits(0, limit).unwrap();
    assert_eq!((first.commits.len(), first.has_more), (2, true));
    let last = git.commits(2, limit).unwrap();
    assert_eq!((last.commits.len(), last.has_more), (1, false));
}

#[test]
fn a_workspace_opens_only_where_a_folder_is() {
    let workspaces = MemoryWorkspaces::default();
    let root = WorkspaceRoot::new("/work/shop").unwrap();
    let missing = StoreError::NotFound(PathBuf::from("/work/shop"));
    assert_eq!(workspaces.inspect(&root), Err(missing.clone()));
    let git = MemoryGit::at(Head {
        branch: "branch:main".parse().unwrap(),
        commit: None,
    });
    let workspace = MemoryWorkspace::new(MemoryDocuments::default(), git);
    workspaces.add(root.clone(), workspace.clone());
    let inspection = workspaces.inspect(&root).unwrap();
    assert_eq!(inspection.branch.to_string(), "branch:main");
    let open = workspaces.open(&root).unwrap();
    workspace.documents.edit_outside(dev(), environment("a"));
    assert_eq!(open.documents.list().unwrap().documents, [dev()]);
    workspaces.remove(&root);
    assert_eq!(workspaces.open(&root).err(), Some(missing));
}

#[test]
fn the_other_fakes_keep_what_they_are_given() {
    let app = MemoryApp::default();
    let root = WorkspaceRoot::new("/work/shop").unwrap();
    let other = WorkspaceRoot::new("/work/pay").unwrap();
    let hash = ContentHash::of(b"demo");
    app.remember_not_secret(&root, hash).unwrap();
    assert!(
        app.values_that_are_not_secret(&root)
            .unwrap()
            .contains(&hash)
    );
    assert!(app.values_that_are_not_secret(&other).unwrap().is_empty());

    let editor = RecordingEditor::default();
    editor.open_folder(&root).unwrap();
    assert_eq!(editor.opened(), std::slice::from_ref(&root));
    let absent = RecordingEditor::that_fails(EditorError::NotInstalled);
    assert_eq!(absent.open_folder(&root), Err(EditorError::NotInstalled));
    assert!(absent.opened().is_empty());
}
