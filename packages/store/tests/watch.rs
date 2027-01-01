#![expect(clippy::unwrap_used, reason = "a failed step of a test should stop it")]

mod git_fixture;

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use git_fixture::{Sandbox, contents, contents_outside_pirap, root, write};
use pirap_application::ports::{
    GitChanges, StopSwitch, WatchError, WatchEvent, WatchHandle, WatchSink, Watcher,
};
use pirap_domain::{
    BranchKey, BranchName, ContentHash, DocPath, Document, Draft, Environment, Timestamp,
};
use pirap_store::watch::{OwnWrites, WorkspaceWatcher};
use pirap_store::{FileOptions, WorkspaceFiles};

const PATIENCE: Duration = Duration::from_secs(20);
const SHORTEST_DEBOUNCE: Duration = Duration::from_millis(100);
const LONGER_THAN_ANY_DEBOUNCE: Duration = Duration::from_millis(1500);

fn promise() -> Duration {
    let is_a_shared_machine = std::env::var_os("CI").is_some();
    Duration::from_secs(if is_a_shared_machine { 10 } else { 1 })
}

struct Watch {
    workspace: PathBuf,
    own_writes: Arc<OwnWrites>,
    events: Receiver<WatchEvent>,
    handle: Box<dyn WatchHandle>,
}

impl Watch {
    fn start(workspace: &Path) -> Self {
        let own_writes = Arc::new(OwnWrites::default());
        let (sender, events) = channel();
        let sink: WatchSink = Arc::new(move |event| {
            let _ = sender.send(event);
        });
        let watcher = WorkspaceWatcher::new(&root(workspace), Arc::clone(&own_writes));
        Self {
            workspace: workspace.to_owned(),
            own_writes,
            events,
            handle: watcher.start(sink).unwrap(),
        }
    }

    fn next(&self) -> WatchEvent {
        loop {
            let event = self.next_of_any_kind();
            if event != WatchEvent::WorktreeChanged {
                return event;
            }
        }
    }

    fn next_of_any_kind(&self) -> WatchEvent {
        self.events
            .recv_timeout(PATIENCE)
            .expect("an event arrives")
    }

    fn until_last_change(&self) -> Vec<WatchEvent> {
        let marker = "environments/marker.yaml";
        let earlier = fs::read_to_string(self.file(marker)).unwrap_or_default();
        self.write(marker, &format!("{earlier}#"));
        let mut seen = Vec::new();
        loop {
            let event = self.next();
            let WatchEvent::DocumentsChanged(mut paths) = event else {
                seen.push(event);
                continue;
            };
            let count = paths.len();
            paths.retain(|path| path.as_str() != marker);
            let is_last = paths.len() < count;
            if !paths.is_empty() {
                seen.push(WatchEvent::DocumentsChanged(paths));
            }
            if is_last {
                return seen;
            }
        }
    }

    fn file(&self, name: &str) -> PathBuf {
        self.workspace.join("pirap").join(name)
    }

    fn write(&self, name: &str, text: &str) {
        write(&self.file(name), text);
    }

    fn save_as_pirap(&self, name: &str, text: &str) {
        self.own_writes
            .record(name, Some(text.as_bytes()), || {
                fs::write(self.file(name), text)
            })
            .unwrap();
    }
}

fn doc(path: &str) -> DocPath {
    path.parse().unwrap()
}

fn documents(paths: &[&str]) -> WatchEvent {
    WatchEvent::DocumentsChanged(paths.iter().map(|path| doc(path)).collect())
}

fn named(name: &str) -> BranchKey {
    BranchKey::Named(BranchName::parse(name).unwrap())
}

fn heads(events: &[WatchEvent]) -> Vec<BranchKey> {
    events
        .iter()
        .filter_map(|event| match event {
            WatchEvent::HeadMoved(head) => Some(head.branch.clone()),
            WatchEvent::DocumentsChanged(_)
            | WatchEvent::RefsChanged
            | WatchEvent::WorktreeChanged
            | WatchEvent::IgnoreRulesChanged
            | WatchEvent::SourceFileChanged(_)
            | WatchEvent::EventsWereLost => None,
        })
        .collect()
}

fn folder_with(files: &[(&str, &str)]) -> (Sandbox, PathBuf) {
    let sandbox = Sandbox::new();
    let folder = sandbox.path().join("งาน shop");
    for (name, text) in files {
        write(&folder.join("pirap").join(name), text);
    }
    (sandbox, folder)
}

fn repository_with_two_branches() -> (Sandbox, PathBuf) {
    let (sandbox, repo) = Sandbox::with_repository();
    write(&repo.join("src/main.rs"), "fn main() {}");
    for number in 0..40 {
        let file = format!("pirap/collections/orders/r{number}.yaml");
        write(&repo.join(file), "main");
    }
    write(&repo.join("pirap/environments/dev.yaml"), "main");
    write(&repo.join(".gitignore"), "pirap/drafts/\n");
    sandbox.commit(&repo, "first");
    sandbox.git(&repo, &["switch", "--quiet", "--create", "feat/x"]);
    for number in 0..40 {
        let file = format!("pirap/collections/orders/r{number}.yaml");
        write(&repo.join(file), "feat/x");
    }
    write(&repo.join("pirap/environments/dev.yaml"), "feat/x");
    write(&repo.join("pirap/environments/new.yaml"), "feat/x");
    write(&repo.join("src/main.rs"), "fn main() { x() }");
    sandbox.commit(&repo, "on x");
    sandbox.git(&repo, &["switch", "--quiet", "main"]);
    (sandbox, repo)
}

#[test]
fn a_file_changed_outside_without_a_draft_is_reported_within_a_second() {
    let (sandbox, folder) = folder_with(&[("environments/dev.yaml", "old")]);
    let watch = Watch::start(&folder);
    let started = Instant::now();
    watch.write("environments/dev.yaml", "new");
    let before = contents(&sandbox.path());
    assert_eq!(watch.next(), documents(&["environments/dev.yaml"]));
    assert!(started.elapsed() < promise(), "{:?}", started.elapsed());
    assert_eq!(contents(&sandbox.path()), before);
}

#[test]
fn a_file_changed_outside_with_a_draft_leaves_the_draft_and_conflicts() {
    let (sandbox, folder) = folder_with(&[("environments/dev.yaml", "old")]);
    let draft = Draft {
        path: doc("environments/dev.yaml"),
        branch: BranchKey::NoGit,
        base: Some(ContentHash::of(b"old")),
        changed_at: Timestamp::from_millis(1),
        typed_over_scripts: Default::default(),
        scripts_wrote_last: Default::default(),
        document: Document::Environment(Environment::default()),
    };
    let watch = Watch::start(&folder);
    watch.write("drafts/@nogit/environments/dev.yaml", "typed by the user");
    watch.write("history/2026-12-30.jsonl", "{}");
    watch.write(".state/tmp/x", "half");
    watch.write("environments/dev.yaml", "new");
    let before = contents(&sandbox.path());
    assert_eq!(watch.next(), documents(&["environments/dev.yaml"]));
    assert_eq!(contents(&sandbox.path()), before);
    let on_disk = ContentHash::of(&fs::read(watch.file("environments/dev.yaml")).unwrap());
    assert!(draft.conflicts_with(Some(&on_disk)));
    assert_eq!(watch.until_last_change(), []);
}

#[test]
fn what_pirap_writes_itself_is_not_reported() {
    let (_sandbox, folder) = folder_with(&[
        ("environments/dev.yaml", "old"),
        ("environments/gone.yaml", "old"),
    ]);
    let watch = Watch::start(&folder);
    watch.save_as_pirap("environments/dev.yaml", "saved");
    watch.save_as_pirap("environments/dev.secret", "token: x");
    watch.save_as_pirap("environments/fresh.yaml", "saved");
    let gone = watch.file("environments/gone.yaml");
    watch
        .own_writes
        .record("environments/gone.yaml", None, || fs::remove_file(gone))
        .unwrap();
    assert_eq!(watch.until_last_change(), []);
}

#[test]
fn a_failed_write_of_pirap_hides_nothing() {
    let (_sandbox, folder) = folder_with(&[("environments/dev.yaml", "old")]);
    let watch = Watch::start(&folder);
    let failed: Result<(), &str> =
        watch
            .own_writes
            .record("environments/dev.yaml", Some(b"typed"), || Err("disk full"));
    assert_eq!(failed, Err("disk full"));
    watch.write("environments/dev.yaml", "typed");
    assert_eq!(watch.next(), documents(&["environments/dev.yaml"]));
}

#[test]
fn a_change_from_outside_counts_even_when_pirap_once_wrote_the_same() {
    let (_sandbox, folder) = folder_with(&[("environments/dev.yaml", "a")]);
    let watch = Watch::start(&folder);
    watch.save_as_pirap("environments/dev.yaml", "b");
    watch.write("environments/dev.yaml", "a");
    assert_eq!(watch.next(), documents(&["environments/dev.yaml"]));
    watch.write("environments/dev.yaml", "b");
    assert_eq!(watch.next(), documents(&["environments/dev.yaml"]));
}

#[test]
fn a_file_that_is_written_again_with_the_same_text_is_not_reported() {
    let (_sandbox, folder) = folder_with(&[("environments/dev.yaml", "same")]);
    let watch = Watch::start(&folder);
    watch.write("environments/dev.yaml", "same");
    assert_eq!(watch.until_last_change(), []);
}

#[test]
fn an_editor_that_saves_through_a_rename_is_one_change() {
    let (_sandbox, folder) = folder_with(&[("collections/orders/pay.yaml", "old")]);
    let watch = Watch::start(&folder);
    let target = watch.file("collections/orders/pay.yaml");
    let backup = watch.file("collections/orders/pay.yaml~");
    let temporary = watch.file("collections/orders/.pay.yaml.swp");
    fs::write(&temporary, "new").unwrap();
    fs::rename(&target, &backup).unwrap();
    fs::rename(&temporary, &target).unwrap();
    fs::remove_file(&backup).unwrap();
    assert_eq!(
        watch.until_last_change(),
        [documents(&["collections/orders/pay.yaml"])]
    );
}

#[test]
fn secret_and_local_files_and_moved_folders_report_their_documents() {
    let (_sandbox, folder) = folder_with(&[
        ("environments/dev.yaml", "x"),
        ("collections/orders/collection.yaml", "x"),
        ("collections/orders/refunds/create.yaml", "x"),
    ]);
    let watch = Watch::start(&folder);
    watch.write("environments/dev.secret", "token: x");
    assert_eq!(watch.next(), documents(&["environments/dev.yaml"]));
    watch.write("environments/dev.local", "token: x");
    assert_eq!(watch.next(), documents(&["environments/dev.yaml"]));
    fs::rename(
        watch.file("collections/orders"),
        watch.file("collections/sales"),
    )
    .unwrap();
    assert_eq!(
        watch.next(),
        documents(&[
            "collections/orders/collection.yaml",
            "collections/orders/refunds/create.yaml",
            "collections/sales/collection.yaml",
            "collections/sales/refunds/create.yaml",
        ])
    );
}

#[test]
fn a_thousand_files_changed_at_once_all_arrive_in_few_events() {
    let name = |number: usize| format!("collections/bulk/r{number:04}.yaml");
    let (_sandbox, folder) = folder_with(&[]);
    for number in 0..1000 {
        write(&folder.join("pirap").join(name(number)), "old");
    }
    let watch = Watch::start(&folder);
    let started = Instant::now();
    for number in 0..1000 {
        watch.write(&name(number), "new");
    }
    let mut waiting: BTreeSet<String> = (0..1000).map(name).collect();
    let mut events = 0;
    while !waiting.is_empty() {
        let WatchEvent::DocumentsChanged(paths) = watch.next() else {
            panic!("only documents changed");
        };
        events += 1;
        for path in paths {
            waiting.remove(path.as_str());
        }
    }
    let took = started.elapsed();
    println!("all reported after {took:?} in {events} events");
    let most = 1 + took.as_millis() / SHORTEST_DEBOUNCE.as_millis();
    assert!(events <= most, "{events} events in {took:?}");
}

#[test]
fn a_branch_switch_is_one_answer_with_the_branch_first() {
    let (sandbox, repo) = repository_with_two_branches();
    write(&repo.join("pirap/drafts/main/environments/dev.yaml"), "d");
    let watch = Watch::start(&repo);
    let mut slowest = Duration::ZERO;
    for round in 0..20 {
        let branch = if round % 2 == 0 { "feat/x" } else { "main" };
        sandbox.git(&repo, &["switch", "--quiet", branch]);
        let switched = Instant::now();
        let after_git = contents(&repo);
        let WatchEvent::HeadMoved(head) = watch.next() else {
            panic!("the branch comes first");
        };
        assert_eq!(head.branch, named(branch));
        assert_eq!(
            head.commit.unwrap().as_str(),
            sandbox.rev(&repo, branch).as_str()
        );
        let WatchEvent::DocumentsChanged(paths) = watch.next() else {
            panic!("the documents come second");
        };
        slowest = slowest.max(switched.elapsed());
        assert_eq!(paths.len(), 42, "round {round}");
        assert_eq!(contents(&repo), after_git);
    }
    println!("slowest answer {slowest:?}");
    assert!(slowest < promise(), "{slowest:?}");
    assert_eq!(watch.until_last_change(), []);
}

#[test]
fn a_checkout_that_is_still_running_is_not_reported() {
    let (sandbox, repo) = repository_with_two_branches();
    let watch = Watch::start(&repo);
    let lock = repo.join(".git/index.lock");
    write(&lock, "");
    let a_while_ago = std::time::SystemTime::now() - Duration::from_secs(20);
    let file = fs::File::options().write(true).open(&lock).unwrap();
    file.set_modified(a_while_ago).unwrap();
    watch.write("environments/dev.yaml", "feat/x");
    let early = watch.events.recv_timeout(LONGER_THAN_ANY_DEBOUNCE);
    assert!(early.is_err(), "{early:?}");
    watch.write("environments/new.yaml", "feat/x");
    fs::remove_file(&lock).unwrap();
    sandbox.git(&repo, &["symbolic-ref", "HEAD", "refs/heads/feat/x"]);
    let released = Instant::now();
    assert_eq!(heads(&[watch.next()]), [named("feat/x")]);
    assert_eq!(
        watch.next(),
        documents(&["environments/dev.yaml", "environments/new.yaml"])
    );
    assert!(released.elapsed() < promise(), "{:?}", released.elapsed());
}

#[test]
fn a_lock_that_a_crashed_git_left_behind_does_not_block() {
    let (_sandbox, repo) = repository_with_two_branches();
    let lock = repo.join(".git/index.lock");
    write(&lock, "");
    let an_hour_ago = std::time::SystemTime::now() - Duration::from_secs(3600);
    let file = fs::File::options().write(true).open(&lock).unwrap();
    file.set_modified(an_hour_ago).unwrap();
    let watch = Watch::start(&repo);
    let started = Instant::now();
    watch.write("environments/dev.yaml", "edited");
    assert_eq!(watch.next(), documents(&["environments/dev.yaml"]));
    assert!(started.elapsed() < promise(), "{:?}", started.elapsed());
}

#[test]
fn a_rebase_is_reported_once_it_is_done() {
    let (sandbox, repo) = repository_with_two_branches();
    write(&repo.join("pirap/environments/base.yaml"), "main");
    sandbox.commit(&repo, "main moves on");
    sandbox.git(&repo, &["switch", "--quiet", "feat/x"]);
    for number in 0..4 {
        write(
            &repo.join("pirap/environments/new.yaml"),
            &format!("{number}"),
        );
        sandbox.commit(&repo, &format!("step {number}"));
    }
    let watch = Watch::start(&repo);
    let slow_step = ["rebase", "--quiet", "--exec=sleep 0.9", "main"];
    sandbox.git(&repo, &slow_step);
    let events = watch.until_last_change();
    assert_eq!(heads(&events), [named("feat/x")], "{events:?}");
    let WatchEvent::HeadMoved(head) = &events[0] else {
        panic!("the branch comes first");
    };
    let tip = sandbox.rev(&repo, "feat/x");
    assert_eq!(head.commit.as_ref().unwrap().as_str(), tip);
    assert_eq!(
        events[1..],
        [
            WatchEvent::RefsChanged,
            documents(&["environments/base.yaml"])
        ]
    );
}

#[test]
fn a_rebase_that_stops_at_a_break_is_reported_soon() {
    let (sandbox, repo) = repository_with_two_branches();
    write(&repo.join("pirap/environments/base.yaml"), "main");
    sandbox.commit(&repo, "main moves on");
    sandbox.git(&repo, &["switch", "--quiet", "feat/x"]);
    let watch = Watch::start(&repo);
    let started = Instant::now();
    let stopped = sandbox
        .command(&repo, &["rebase", "--quiet", "--interactive", "main"])
        .env("GIT_SEQUENCE_EDITOR", "echo break >>")
        .output()
        .unwrap();
    assert!(stopped.status.success(), "{stopped:?}");
    let WatchEvent::HeadMoved(head) = watch.next() else {
        panic!("the head moved");
    };
    assert!(matches!(head.branch, BranchKey::Detached(_)));
    assert!(started.elapsed() < Duration::from_secs(20));
    sandbox.git(&repo, &["rebase", "--continue"]);
    assert_eq!(heads(&watch.until_last_change()), [named("feat/x")]);
}

#[test]
fn a_rebase_that_stops_shows_where_it_stopped_and_then_the_branch_again() {
    let (sandbox, repo) = repository_with_two_branches();
    write(&repo.join("src/main.rs"), "fn main() { conflict() }");
    sandbox.commit(&repo, "main moves on");
    let onto = sandbox.rev(&repo, "main");
    sandbox.git(&repo, &["switch", "--quiet", "feat/x"]);
    let watch = Watch::start(&repo);
    let stopped = sandbox
        .command(&repo, &["rebase", "--quiet", "main"])
        .output()
        .unwrap();
    assert!(!stopped.status.success());
    let WatchEvent::HeadMoved(head) = watch.next() else {
        panic!("the head moved");
    };
    assert_eq!(head.branch, BranchKey::Detached(onto.parse().unwrap()));
    sandbox.git(&repo, &["rebase", "--abort"]);
    let events = watch.until_last_change();
    assert_eq!(heads(&events), [named("feat/x")]);
}

#[test]
fn commits_and_new_refs_are_told_apart() {
    let (sandbox, repo) = repository_with_two_branches();
    let watch = Watch::start(&repo);
    sandbox.commit(&repo, "empty");
    let tip = sandbox.rev(&repo, "main");
    let WatchEvent::HeadMoved(head) = watch.next() else {
        panic!("the head moved");
    };
    assert_eq!(head.commit.unwrap().as_str(), tip);
    assert_eq!(watch.next(), WatchEvent::RefsChanged);
    sandbox.git(&repo, &["branch", "later"]);
    assert_eq!(watch.next(), WatchEvent::RefsChanged);
    sandbox.git(&repo, &["pack-refs", "--all"]);
    sandbox.git(&repo, &["status"]);
    assert_eq!(watch.until_last_change(), []);
    sandbox.git(&repo, &["update-ref", "-d", "refs/heads/later"]);
    assert_eq!(watch.next(), WatchEvent::RefsChanged);
}

#[test]
fn a_worktree_follows_its_own_head_and_sees_refs_of_the_others() {
    let (sandbox, repo) = repository_with_two_branches();
    let linked = sandbox.path().join("linked");
    let place = linked.to_str().unwrap();
    sandbox.git(&repo, &["worktree", "add", "--quiet", "-b", "side", place]);
    let watch = Watch::start(&linked);
    sandbox.git(&linked, &["switch", "--quiet", "feat/x"]);
    let events = [watch.next(), watch.next()];
    assert_eq!(heads(&events), [named("feat/x")]);
    assert!(matches!(&events[1], WatchEvent::DocumentsChanged(paths) if paths.len() == 42));

    sandbox.commit(&repo, "in the main worktree");
    assert_eq!(watch.next(), WatchEvent::RefsChanged);
    assert_eq!(watch.until_last_change(), []);
}

#[test]
fn the_first_worktree_of_a_repository_is_noticed_without_a_branch() {
    let (sandbox, repo) = repository_with_two_branches();
    let linked = sandbox.path().join("linked");
    let watch = Watch::start(&repo);
    let place = linked.to_str().unwrap();
    assert_eq!(watch.until_last_change(), []);
    sandbox.git(&repo, &["worktree", "add", "--quiet", "--detach", place]);
    assert_eq!(watch.next(), WatchEvent::RefsChanged);
    assert_eq!(watch.until_last_change(), []);
    sandbox.commit(&linked, "in the new worktree");
    assert_eq!(watch.next(), WatchEvent::RefsChanged);
}

#[test]
fn a_workspace_inside_a_larger_repository_follows_its_branch() {
    let (sandbox, repo) = Sandbox::with_repository();
    let service = repo.join("services/shop");
    write(&service.join("pirap/environments/dev.yaml"), "main");
    sandbox.commit(&repo, "first");
    sandbox.git(&repo, &["switch", "--quiet", "--create", "side"]);
    write(&service.join("pirap/environments/dev.yaml"), "side");
    sandbox.commit(&repo, "second");
    let watch = Watch::start(&service);
    sandbox.git(&repo, &["switch", "--quiet", "main"]);
    let events = [watch.next(), watch.next()];
    assert_eq!(heads(&events), [named("main")]);
    assert_eq!(events[1], documents(&["environments/dev.yaml"]));
}

#[test]
fn git_and_the_folder_of_pirap_may_arrive_later() {
    let sandbox = Sandbox::new();
    let folder = sandbox.path().join("shop");
    fs::create_dir(&folder).unwrap();
    let watch = Watch::start(&folder);
    watch.write("environments/dev.yaml", "first");
    assert_eq!(watch.next(), documents(&["environments/dev.yaml"]));
    watch.write("environments/dev.yaml", "second");
    assert_eq!(watch.next(), documents(&["environments/dev.yaml"]));

    fs::create_dir(folder.join(".git")).unwrap();
    assert_eq!(watch.next(), WatchEvent::EventsWereLost);
    sandbox.git(&folder, &["init", "--quiet", "--initial-branch=trunk"]);
    assert_eq!(heads(&[watch.next()]), [named("trunk")]);
    assert_eq!(watch.next(), WatchEvent::RefsChanged);
    sandbox.commit(&folder, "first");
    assert_eq!(heads(&[watch.next()]), [named("trunk")]);
    assert_eq!(watch.next(), WatchEvent::RefsChanged);

    fs::remove_dir_all(watch.file("")).unwrap();
    assert_eq!(watch.next(), documents(&["environments/dev.yaml"]));
    watch.write("environments/dev.yaml", "third");
    assert_eq!(watch.next(), documents(&["environments/dev.yaml"]));

    fs::remove_dir_all(folder.join(".git")).unwrap();
    assert_eq!(heads(&[watch.next()]), [BranchKey::NoGit]);
}

#[test]
fn a_repository_seen_half_made_is_followed_once_it_is_complete() {
    let sandbox = Sandbox::new();
    let folder = sandbox.path().join("shop");
    write(&folder.join("pirap/environments/dev.yaml"), "x");
    let watch = Watch::start(&folder);
    let settled = || {
        let mut seen = watch.until_last_change();
        seen.extend(watch.until_last_change());
        seen
    };
    fs::create_dir(folder.join(".git")).unwrap();
    assert_eq!(settled(), [WatchEvent::EventsWereLost]);
    write(&folder.join(".git/info/exclude"), "");
    assert_eq!(settled(), []);
    let init = ["init", "--quiet", "--initial-branch=trunk"];
    sandbox.git(&folder, &init);
    assert_eq!(heads(&[watch.next()]), [named("trunk")]);
    assert_eq!(watch.next(), WatchEvent::RefsChanged);
    assert_eq!(settled(), []);

    fs::remove_dir_all(folder.join(".git")).unwrap();
    assert_eq!(heads(&settled()), [BranchKey::NoGit]);
    sandbox.git(&folder, &init);
    let seen = settled();
    assert_eq!(heads(&seen), [named("trunk")]);
    assert!(!seen.contains(&WatchEvent::IgnoreRulesChanged), "{seen:?}");
}

#[test]
fn source_files_outside_pirap_are_followed_one_by_one() {
    let (sandbox, folder) = folder_with(&[("environments/dev.yaml", "x")]);
    let env = folder.join(".env");
    let far = folder.join("config/real.env");
    let link = folder.join("linked.env");
    write(&env, "PORT=1");
    write(&far, "PORT=1");
    std::os::unix::fs::symlink(&far, &link).unwrap();
    let watch = Watch::start(&folder);
    let changed = |file: &Path| WatchEvent::SourceFileChanged(file.to_owned());
    watch
        .handle
        .watch_source_files(&[env.clone(), link.clone()])
        .unwrap();

    write(&env, "PORT=2");
    assert_eq!(watch.next(), changed(&env));
    let temporary = folder.join(".env.tmp");
    write(&temporary, "PORT=3");
    fs::rename(&temporary, &env).unwrap();
    assert_eq!(watch.next(), changed(&env));
    fs::remove_file(&env).unwrap();
    assert_eq!(watch.next(), changed(&env));
    write(&env, "PORT=3");
    assert_eq!(watch.next(), changed(&env));
    write(&far, "PORT=2");
    assert_eq!(watch.next(), changed(&link));
    write(&env, "PORT=3");
    write(&folder.join("other.env"), "PORT=3");
    assert_eq!(watch.until_last_change(), []);

    let nowhere = sandbox.path().join("missing/x.env");
    assert_eq!(
        watch
            .handle
            .watch_source_files(&[nowhere.clone(), env.clone()]),
        Err(WatchError::Unwatchable(nowhere.clone()))
    );
    write(&far, "PORT=9");
    write(&env, "PORT=4");
    assert_eq!(watch.next(), changed(&env));

    watch
        .handle
        .watch_source_files(std::slice::from_ref(&link))
        .unwrap();
    write(&env, "PORT=5");
    assert_eq!(watch.until_last_change(), []);
}

#[test]
fn a_source_file_that_leads_outside_is_not_followed() {
    let (sandbox, folder) = folder_with(&[("environments/dev.yaml", "x")]);
    let env = folder.join(".env");
    let below = folder.join("folder/.env");
    let far = sandbox.path().join("elsewhere/.env");
    write(&env, "PORT=1");
    write(&far, "KEY=1");
    std::os::unix::fs::symlink(far.parent().unwrap(), folder.join("folder")).unwrap();
    let watch = Watch::start(&folder);
    let changed = |file: &Path| WatchEvent::SourceFileChanged(file.to_owned());
    watch
        .handle
        .watch_source_files(&[env.clone(), below])
        .unwrap();
    fs::remove_file(&env).unwrap();
    std::os::unix::fs::symlink(&far, &env).unwrap();
    assert_eq!(watch.next(), changed(&env));
    write(&far, "KEY=2");
    let mut later = watch.until_last_change();
    later.extend(watch.until_last_change());
    assert_eq!(later, []);
    watch
        .handle
        .watch_source_files(std::slice::from_ref(&env))
        .unwrap();
    assert_eq!(watch.until_last_change(), []);
    fs::remove_file(&env).unwrap();
    write(&env, "PORT=1");
    assert_eq!(watch.next(), changed(&env));
}

#[test]
fn a_source_file_is_followed_inside_the_repository_and_not_out_of_it() {
    let sandbox = Sandbox::new();
    let repo = sandbox.path().join("shop");
    let workspace = repo.join("api");
    write(&workspace.join("pirap/environments/dev.yaml"), "x");
    sandbox.git(&repo, &["init", "--quiet", "--initial-branch=main"]);
    let far = sandbox.path().join("elsewhere/.env");
    let real = repo.join("config/real.env");
    write(&far, "KEY=1");
    write(&real, "PORT=1");
    let (out, shared) = (repo.join("config/.env"), workspace.join("shared.env"));
    std::os::unix::fs::symlink(&far, &out).unwrap();
    std::os::unix::fs::symlink("../config/real.env", &shared).unwrap();
    let watch = Watch::start(&workspace);
    let changed = |file: &Path| WatchEvent::SourceFileChanged(file.to_owned());
    watch
        .handle
        .watch_source_files(&[out.clone(), shared.clone()])
        .unwrap();
    write(&far, "KEY=2");
    let mut later = watch.until_last_change();
    later.extend(watch.until_last_change());
    assert_eq!(later, []);
    write(&real, "PORT=2");
    assert_eq!(watch.next(), changed(&shared));
    fs::remove_file(&out).unwrap();
    write(&out, "PORT=1");
    assert_eq!(watch.next(), changed(&out));
}

#[test]
fn a_change_of_the_ignore_rules_is_told() {
    let sandbox = Sandbox::new();
    let repo = sandbox.path().join("shop");
    let workspace = repo.join("api/service");
    write(&workspace.join("pirap/environments/dev.yaml"), "x");
    sandbox.git(&repo, &["init", "--quiet", "--initial-branch=main"]);
    sandbox.commit(&repo, "first");
    let watch = Watch::start(&workspace);
    for file in [
        workspace.join("pirap/environments/.gitignore"),
        workspace.join("pirap/.gitignore"),
        workspace.join(".gitignore"),
        repo.join("api/.gitignore"),
        repo.join(".gitignore"),
        repo.join(".git/info/exclude"),
    ] {
        write(&file, "!*.secret\n");
        assert_eq!(watch.next(), WatchEvent::IgnoreRulesChanged, "{file:?}");
        fs::remove_file(&file).unwrap();
        assert_eq!(watch.next(), WatchEvent::IgnoreRulesChanged, "{file:?}");
    }
    write(&repo.join("web/.gitignore"), "dist\n");
    write(&repo.join("api/notes.txt"), "x");
    assert_eq!(watch.until_last_change(), []);

    sandbox.git(&repo, &["switch", "--quiet", "--create", "other"]);
    write(&repo.join(".gitignore"), "!*.secret\n");
    let _ = watch.until_last_change();
    sandbox.commit(&repo, "second");
    while watch.next() != WatchEvent::RefsChanged {}
    sandbox.git(&repo, &["switch", "--quiet", "main"]);
    assert_eq!(heads(&[watch.next()]), [named("main")]);
    let mut later = watch.until_last_change();
    later.extend(watch.until_last_change());
    assert_eq!(later, []);
}

#[test]
fn a_dropped_watch_is_silent_and_its_thread_is_gone() {
    let (_sandbox, folder) = folder_with(&[("environments/dev.yaml", "x")]);
    let (sender, events) = channel();
    let sink: WatchSink = Arc::new(move |event| {
        let _ = sender.send(event);
    });
    let watcher = WorkspaceWatcher::new(&root(&folder), Arc::default());
    let handle = watcher.start(Arc::clone(&sink)).unwrap();
    write(&folder.join("pirap/environments/dev.yaml"), "y");
    drop(handle);
    assert_eq!(Arc::strong_count(&sink), 1);
    drop(sink);
    let after: Vec<WatchEvent> = events.iter().collect();
    assert!(after.len() <= 1, "{after:?}");
}

#[test]
fn a_missing_workspace_cannot_be_watched() {
    let sandbox = Sandbox::new();
    let missing = sandbox.path().join("gone");
    let watcher = WorkspaceWatcher::new(&root(&missing), Arc::default());
    let answer = watcher.start(Arc::new(|_| {})).err();
    assert_eq!(answer, Some(WatchError::Unwatchable(missing)));
}

#[test]
fn the_files_of_the_user_keep_every_byte() {
    let (sandbox, repo) = repository_with_two_branches();
    sandbox.git(&repo, &["switch", "--quiet", "feat/x"]);
    let before: BTreeMap<_, _> = contents_outside_pirap(&repo);
    let watch = Watch::start(&repo);
    for number in 0..5 {
        watch.write("environments/dev.yaml", &format!("edit {number}"));
        assert_eq!(watch.next(), documents(&["environments/dev.yaml"]));
    }
    drop(watch);
    assert_eq!(contents_outside_pirap(&repo), before);
}

#[test]
fn a_repository_that_breaks_is_told_once_and_followed_again_when_it_heals() {
    let (_sandbox, repo) = repository_with_two_branches();
    let watch = Watch::start(&repo);
    let head = repo.join(".git/HEAD");
    write(&head, "?");
    assert_eq!(watch.next(), WatchEvent::EventsWereLost);
    assert_eq!(watch.until_last_change(), []);
    write(&head, "ref: refs/heads/feat/x\n");
    assert_eq!(heads(&[watch.next()]), [named("feat/x")]);
}

#[test]
fn nothing_outside_is_read_or_reported_through_a_link() {
    let (sandbox, folder) = folder_with(&[("environments/dev.yaml", "x")]);
    let outside = sandbox.path().join("elsewhere");
    write(&outside.join("staging.yaml"), "theirs");
    write(&outside.join("folder/orders/create.yaml"), "theirs");
    let pirap = folder.join("pirap");
    let link = |to: &str, from: &str| {
        std::os::unix::fs::symlink(outside.join(to), pirap.join(from)).unwrap();
    };
    link("staging.yaml", "environments/staging.yaml");
    link("folder", "collections");
    let pipe = pirap.join("environments/pipe.yaml");
    let made = Command::new("mkfifo").arg(&pipe).status().unwrap();
    assert!(made.success());
    let watch = Watch::start(&folder);
    assert_eq!(watch.until_last_change(), []);
    write(&outside.join("staging.yaml"), "changed");
    write(&outside.join("folder/orders/create.yaml"), "changed");
    assert_eq!(watch.until_last_change(), []);
    fs::remove_file(folder.join("pirap/environments/dev.yaml")).unwrap();
    link("staging.yaml", "environments/dev.yaml");
    assert_eq!(watch.next(), documents(&["environments/dev.yaml"]));
}

#[test]
fn a_pirap_folder_that_is_a_link_is_not_followed() {
    let sandbox = Sandbox::new();
    let outside = sandbox.path().join("elsewhere");
    write(&outside.join("environments/dev.yaml"), "theirs");
    let folder = sandbox.path().join("shop");
    fs::create_dir(&folder).unwrap();
    std::os::unix::fs::symlink(&outside, folder.join("pirap")).unwrap();
    let watch = Watch::start(&folder);
    write(&outside.join("environments/dev.yaml"), "changed");
    fs::remove_file(folder.join("pirap")).unwrap();
    watch.write("environments/real.yaml", "x");
    assert_eq!(watch.next(), documents(&["environments/real.yaml"]));
}

struct Worktree {
    sandbox: Sandbox,
    repo: PathBuf,
    files: WorkspaceFiles,
    events: Receiver<WatchEvent>,
    _handle: Box<dyn WatchHandle>,
}

impl Worktree {
    fn watched() -> Self {
        let (sandbox, repo) = Sandbox::with_repository();
        write(&repo.join("pirap/environments/dev.yaml"), "pirap: 1\n");
        write(&repo.join("src/a"), "1");
        let files = WorkspaceFiles::open(&root(&repo), FileOptions::default()).unwrap();
        sandbox.commit(&repo, "first");
        let (sender, events) = channel();
        let sink: WatchSink = Arc::new(move |event| {
            let _ = sender.send(event);
        });
        let handle = files.watcher.start(sink).unwrap();
        let worktree = Self {
            sandbox,
            repo,
            files,
            events,
            _handle: handle,
        };
        worktree.settle();
        worktree
    }

    fn settle(&self) -> Vec<WatchEvent> {
        let mut seen = Vec::new();
        while let Ok(event) = self.events.recv_timeout(LONGER_THAN_ANY_DEBOUNCE) {
            seen.push(event);
        }
        seen
    }

    fn worktree_changes(&self) -> usize {
        let seen = self.settle();
        let changed = seen.iter().filter(|e| **e == WatchEvent::WorktreeChanged);
        changed.count()
    }
}

#[test]
fn a_change_of_the_index_or_of_a_file_by_another_tool_is_told_once() {
    let worktree = Worktree::watched();
    let (sandbox, repo) = (&worktree.sandbox, &worktree.repo);
    write(&repo.join("pirap/notes.txt"), "new");
    assert_eq!(worktree.settle(), [WatchEvent::WorktreeChanged]);
    sandbox.git(repo, &["add", "pirap/notes.txt"]);
    assert_eq!(worktree.settle(), [WatchEvent::WorktreeChanged]);
    write(&repo.join("src/a"), "2");
    assert_eq!(worktree.settle(), []);
    sandbox.git(repo, &["add", "src/a"]);
    assert_eq!(worktree.settle(), [WatchEvent::WorktreeChanged]);
    fs::write(repo.join(".gitignore"), "*.x\n").unwrap();
    assert_eq!(worktree.worktree_changes(), 1);
    sandbox.git(repo, &["bisect", "start"]);
    assert_eq!(worktree.worktree_changes(), 1);
}

#[test]
fn what_pirap_keeps_for_itself_or_stages_is_not_a_change_of_another_tool() {
    let worktree = Worktree::watched();
    let repo = &worktree.repo;
    let kept = [
        "drafts/main/environments/dev.yaml",
        "history/2026-12.jsonl",
        ".state/state.yaml",
        "environments/dev.secret",
        "environments/dev.local",
    ];
    for text in ["x: 1\n", "x: 2\n"] {
        for name in kept {
            write(&repo.join("pirap").join(name), text);
        }
        let told = worktree.worktree_changes();
        assert!(told == 0 || text == "x: 1\n");
    }
    write(&repo.join("pirap/notes.txt"), "new");
    worktree.settle();
    let notes = ["pirap/notes.txt".parse().unwrap()];
    let stop = StopSwitch::default();
    worktree.files.changes.stage(&notes, &stop).unwrap();
    let staged = worktree.files.changes.read().unwrap().unwrap().staged;
    assert_eq!(staged.total, 1);
    assert_eq!(worktree.settle(), []);
    worktree
        .sandbox
        .git(repo, &["reset", "--quiet", "--", "pirap/notes.txt"]);
    assert_eq!(worktree.settle(), [WatchEvent::WorktreeChanged]);
}
