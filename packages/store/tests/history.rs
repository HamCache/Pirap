#![expect(clippy::unwrap_used, reason = "a failed step of a test should stop it")]

mod files;

use std::collections::BTreeSet;
use std::fs::{self, File, OpenOptions, Permissions};
use std::io::{self, ErrorKind, Write};
use std::num::{NonZeroU32, NonZeroUsize};
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use files::{
    FullDisk, READY, Running, StallAtWrite, branch, dev, mode, new_repository, open, open_on, path,
    private_files_in_index, role, root, say, snapshot, temporary, write,
};
use pirap_application::ports::{
    Appended, HistoryError, HistoryQuery, HistoryStore, MenuCounts, PruneReport, PruneRule,
    TextSearch,
};
use pirap_domain::history::{ActorFilter, Change};
use pirap_domain::{
    Actor, BranchKey, ClientName, EntryId, Event, EventStamp, HistoryEntry, HistoryFilter,
    HistoryLimits, HistoryMenu, LoggedEvent, Redactor, SecretValue, StoredEntry, Timestamp,
    VarName,
};
use pirap_store::{Disk, FileHistory, FileOptions, RealDisk, WorkspaceFiles};

const DAY: i64 = 24 * 60 * 60 * 1000;
const NOW: i64 = 20_000 * DAY + 1_000;
const ENTRIES_OF_ONE_PROCESS: u128 = 250;

type IsMatch = fn(u128) -> bool;

#[test]
fn child() {
    let Some((role, folder)) = role() else {
        return;
    };
    let (role, first) = role.split_once(' ').unwrap();
    let first: u128 = first.parse().unwrap();
    match role {
        "append" => {
            let history = small_segments(&folder);
            say(READY);
            for number in first..first + ENTRIES_OF_ONE_PROCESS {
                assert_eq!(history.append(entry(number, NOW)), Ok(Appended::Written));
            }
        }
        "append-forever" => {
            let history = open(&folder).history;
            say(READY);
            for number in first.. {
                assert_eq!(history.append(entry(number, NOW)), Ok(Appended::Written));
                say(&format!("wrote {number}"));
            }
        }
        "stall" => {
            let history = open_on(&folder, StallAtWrite::number(1)).history;
            let _ = history.append(entry(first, NOW));
        }
        other => panic!("no role {other}"),
    }
}

fn small_segments(folder: &Path) -> FileHistory {
    let options = FileOptions {
        history_segment_bytes: 10_000,
        ..FileOptions::default()
    };
    WorkspaceFiles::open(&root(folder), options)
        .unwrap()
        .history
}

fn stamp(number: u128, at: i64) -> EventStamp {
    EventStamp {
        id: EntryId::new(number),
        at: Timestamp::from_millis(at),
        actor: Actor::User,
        branch: branch("branch:main"),
        commit: None,
    }
}

fn changed(from: &str, to: &str) -> Event {
    let text = |value: &str| Some(Redactor::default().redact(value));
    Event::VariableChanged {
        document: dev(),
        name: VarName::parse("base_url").unwrap(),
        from: text(from),
        to: text(to),
    }
}

fn entry(number: u128, at: i64) -> HistoryEntry {
    HistoryEntry {
        stamp: stamp(number, at),
        event: changed("a", "b"),
        bodies: None,
    }
}

fn append(history: &dyn HistoryStore, entry: HistoryEntry) {
    assert_eq!(history.append(entry), Ok(Appended::Written));
}

fn query(limit: usize) -> HistoryQuery {
    HistoryQuery {
        menu: HistoryMenu::Workspace,
        filter: HistoryFilter::default(),
        older_than: None,
        limit: NonZeroUsize::new(limit).unwrap(),
    }
}

fn all(history: &dyn HistoryStore) -> Vec<StoredEntry> {
    let page = history.query(&query(1_000_000)).unwrap();
    assert_eq!(page.next, None);
    page.newest_first
}

fn ids(entries: &[StoredEntry]) -> Vec<EntryId> {
    entries.iter().map(|entry| entry.stamp.id).collect()
}

fn numbers(numbers: impl IntoIterator<Item = u128>) -> Vec<EntryId> {
    numbers.into_iter().map(EntryId::new).collect()
}

fn known(entry: StoredEntry) -> Event {
    match entry.redact(&Redactor::default()).event {
        LoggedEvent::Known(event) => event,
        LoggedEvent::Unknown { name } => panic!("unknown event {name}"),
    }
}

fn history_folder(folder: &Path) -> PathBuf {
    folder.join("pirap/history")
}

fn files_ending(folder: &Path, ending: &str) -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = fs::read_dir(history_folder(folder))
        .map(|entries| entries.map(|entry| entry.unwrap().path()).collect())
        .unwrap_or_default();
    files.retain(|file| file.extension().is_some_and(|found| found == ending));
    files.sort();
    files
}

fn lines(folder: &Path) -> Vec<String> {
    files_ending(folder, "jsonl")
        .iter()
        .flat_map(|file| {
            let text = fs::read_to_string(file).unwrap();
            assert!(text.is_empty() || text.ends_with('\n'));
            text.lines().map(str::to_owned).collect::<Vec<_>>()
        })
        .collect()
}

fn limits(days: u32, megabytes: u32) -> PruneRule {
    PruneRule::KeepWithin(HistoryLimits {
        days: NonZeroU32::new(days).unwrap(),
        megabytes: NonZeroU32::new(megabytes).unwrap(),
    })
}

#[test]
fn switching_the_environment_is_told_in_full() {
    let folder = temporary();
    let history = open(folder.path()).history;
    let text = |value: &str| Redactor::default().redact(value);
    let entry = HistoryEntry {
        stamp: EventStamp {
            actor: Actor::Mcp {
                client: ClientName::parse("Claude Code").unwrap(),
            },
            branch: branch("branch:feat/checkout"),
            ..stamp(1, NOW)
        },
        event: Event::EnvironmentSwitched {
            from: Some(path("environments/a.yaml")),
            to: Some(path("environments/b.yaml")),
            differences: vec![Change {
                field: text("base_url"),
                from: Some(text("one")),
                to: Some(text("two")),
            }],
        },
        bodies: None,
    };
    append(&history, entry.clone());
    let read = all(&open(folder.path()).history).pop().unwrap();
    assert_eq!(read.stamp, entry.stamp);
    assert_eq!(read.menu, HistoryMenu::Workspace);
    assert_eq!(read.cut_from, None);
    assert_eq!(known(read), entry.event);
    let file = files_ending(folder.path(), "jsonl").pop().unwrap();
    assert_eq!(mode(&file), 0o600);
    assert_eq!(mode(&history_folder(folder.path())), 0o700);
}

#[test]
fn an_empty_history_is_read_without_making_files() {
    let folder = temporary();
    let history = open(folder.path()).history;
    assert_eq!(all(&history), []);
    assert_eq!(history.size_in_bytes(), Ok(0));
    assert_eq!(
        history.counts(&HistoryFilter::default()),
        Ok(MenuCounts::default())
    );
    assert!(!history_folder(folder.path()).exists());
}

#[test]
fn an_entry_over_one_megabyte_is_cut_and_marked() {
    let folder = temporary();
    let history = open(folder.path()).history;
    let large = "ก\n\"".repeat(1_000_000);
    append(
        &history,
        HistoryEntry {
            stamp: stamp(1, NOW),
            event: changed(&large, "short"),
            bodies: None,
        },
    );
    let line = lines(folder.path()).pop().unwrap();
    assert!((900_000..1_000_000).contains(&line.len()), "{}", line.len());
    let read = all(&history).pop().unwrap();
    assert!(read.cut_from.is_some_and(|bytes| bytes > 5_000_000));
    let Event::VariableChanged { from, to, .. } = known(read) else {
        panic!("a changed variable");
    };
    assert!(large.starts_with(from.unwrap().as_str()));
    assert_eq!(to.unwrap().as_str(), "short");
}

#[test]
fn an_entry_of_very_many_changes_is_cut_too() {
    let folder = temporary();
    let history = open(folder.path()).history;
    let text = Redactor::default().redact(&"x".repeat(200));
    let changes = vec![
        Change {
            field: text,
            from: None,
            to: None,
        };
        30_000
    ];
    let event = Event::Saved {
        document: dev(),
        changes,
    };
    append(
        &history,
        HistoryEntry {
            stamp: stamp(1, NOW),
            event,
            bodies: None,
        },
    );
    let line = lines(folder.path()).pop().unwrap();
    assert!((900_000..1_000_000).contains(&line.len()), "{}", line.len());
    assert!(all(&history)[0].cut_from.is_some());
}

#[test]
fn pages_filters_and_counts_agree() {
    let folder = temporary();
    let history = small_segments(folder.path());
    let mcp = |name: &str| Actor::Mcp {
        client: ClientName::parse(name).unwrap(),
    };
    for number in 0..200_u128 {
        let at = NOW + i64::try_from(number / 3).unwrap() * DAY / 20;
        let event = if number % 5 == 0 {
            Event::Deleted {
                document: path("collections/orders/collection.yaml"),
            }
        } else {
            changed("a", &format!("value {number}"))
        };
        let stamp = EventStamp {
            actor: match number % 4 {
                0 => mcp("Claude Code"),
                1 => mcp("Codex"),
                2 => Actor::Git,
                _ => Actor::User,
            },
            branch: if number % 2 == 0 {
                branch("branch:main")
            } else {
                BranchKey::NoGit
            },
            ..stamp(number, at)
        };
        append(
            &history,
            HistoryEntry {
                stamp,
                event,
                bodies: None,
            },
        );
    }
    assert!(files_ending(folder.path(), "jsonl").len() > 4);
    let history = open(folder.path()).history;

    let mut asked = query(7);
    let mut seen = Vec::new();
    loop {
        let page = history.query(&asked).unwrap();
        seen.extend(ids(&page.newest_first));
        asked.older_than = page.next;
        if page.next.is_none() {
            break;
        }
        assert_eq!(page.newest_first.len(), 7);
    }
    assert_eq!(seen, numbers((0..200).rev().filter(|n| n % 5 != 0)));

    let filters: [(HistoryFilter, IsMatch); 6] = [
        (HistoryFilter::default(), |_| true),
        (
            HistoryFilter {
                actor: Some(ActorFilter::AnyMcp),
                ..HistoryFilter::default()
            },
            |n| n % 4 < 2,
        ),
        (
            HistoryFilter {
                actor: Some(ActorFilter::Mcp(ClientName::parse("Codex").unwrap())),
                ..HistoryFilter::default()
            },
            |n| n % 4 == 1,
        ),
        (
            HistoryFilter {
                branch: Some(BranchKey::NoGit),
                ..HistoryFilter::default()
            },
            |n| n % 2 == 1,
        ),
        (
            HistoryFilter {
                since: Some(Timestamp::from_millis(NOW + DAY)),
                until: Some(Timestamp::from_millis(NOW + 2 * DAY)),
                ..HistoryFilter::default()
            },
            |n| (20..=40).contains(&(n / 3)),
        ),
        (
            HistoryFilter {
                actor: Some(ActorFilter::User),
                branch: Some(branch("branch:main")),
                ..HistoryFilter::default()
            },
            |_| false,
        ),
    ];
    for (filter, is_match) in filters {
        for (menu, is_in_menu) in [
            (HistoryMenu::Workspace, (|n| n % 5 != 0) as IsMatch),
            (HistoryMenu::Request, |n| n % 5 == 0),
        ] {
            let expected = numbers((0..200).rev().filter(|n| is_match(*n) && is_in_menu(*n)));
            let asked = HistoryQuery {
                menu,
                filter: filter.clone(),
                ..query(1_000)
            };
            assert_eq!(ids(&history.query(&asked).unwrap().newest_first), expected);
            let counts = history.counts(&filter).unwrap();
            assert_eq!(counts.of(menu), expected.len());
        }
    }
}

#[test]
fn a_search_finds_text_and_never_a_hidden_value() {
    let folder = temporary();
    let history = open(folder.path()).history;
    for (number, value) in ["Alpha hunter2", "beta", "alphabet"]
        .into_iter()
        .enumerate()
    {
        append(
            &history,
            HistoryEntry {
                stamp: stamp(u128::try_from(number).unwrap(), NOW),
                event: changed("from", value),
                bodies: None,
            },
        );
    }
    let secret = SecretValue::new("hunter2");
    let search = |text: &str| TextSearch::new(text, Redactor::new([&secret]));
    let find = |text: &str, limit: usize| history.search(&query(limit), &search(text)).unwrap();
    assert_eq!(ids(&find("ALPHA", 10).newest_first), numbers([2, 0]));
    let first = find("alpha", 1);
    assert_eq!(ids(&first.newest_first), numbers([2]));
    assert!(first.next.is_some());
    assert_eq!(find("hunter2", 10).newest_first, []);
    let counts = history
        .search_counts(&HistoryFilter::default(), &search("alpha"))
        .unwrap();
    assert_eq!(counts.workspace, 2);
}

#[test]
fn entries_over_the_day_limit_go_and_the_removal_is_told() {
    let folder = temporary();
    let history = open(folder.path()).history;
    for age in (0..100_u32).rev() {
        append(&history, entry(age.into(), NOW - i64::from(age) * DAY));
    }
    let before = history.size_in_bytes().unwrap();
    let now = Timestamp::from_millis(NOW);
    let preview = history.preview_prune(limits(90, 500), now).unwrap();
    assert_eq!((preview.removed, preview.remaining), (9, 91));
    assert_eq!(history.size_in_bytes(), Ok(before));

    let record = stamp(1_000, NOW);
    let report = history.prune(limits(90, 500), record.clone()).unwrap();
    assert_eq!(report, preview);
    let left = all(&history);
    assert_eq!(ids(&left)[1..], numbers(0..=90));
    assert_eq!(left[0].stamp, record);
    assert_eq!(
        known(left[0].clone()),
        Event::HistoryPruned {
            removed: 9,
            remaining: 91,
            freed_bytes: report.freed_bytes,
        }
    );
    let line = u64::try_from(lines(folder.path()).last().unwrap().len()).unwrap();
    let after = history.size_in_bytes().unwrap();
    assert!(after + report.freed_bytes > before + line);
    assert!(after + report.freed_bytes < before + 3 * line);

    let nothing = history.prune(limits(90, 500), stamp(1_001, NOW)).unwrap();
    assert_eq!(nothing.removed, 0);
    assert_eq!(all(&history).len(), 92);

    let report = history.prune(limits(30, 500), stamp(1_002, NOW)).unwrap();
    assert_eq!((report.removed, report.remaining), (60, 32));
    assert_eq!(all(&open(folder.path()).history).len(), 33);
}

#[test]
fn entries_over_the_size_limit_go_oldest_first() {
    let folder = temporary();
    let history = open(folder.path()).history;
    let large = "x".repeat(300_000);
    for number in 0..20 {
        append(
            &history,
            HistoryEntry {
                stamp: stamp(number, NOW + i64::try_from(number % 7).unwrap()),
                event: changed(&large, ""),
                bodies: None,
            },
        );
    }
    assert!(files_ending(folder.path(), "jsonl").len() > 1);
    let mut by_age: Vec<u128> = (0..20).collect();
    by_age.sort_by_key(|number| (number % 7, *number));

    let report = history.prune(limits(90, 7), stamp(100, NOW + 9)).unwrap();
    assert_eq!(
        report,
        PruneReport {
            remaining: 20,
            ..PruneReport::default()
        }
    );
    for (megabytes, kept, record) in [(3, 9, 100), (1, 3, 101)] {
        let stamp = stamp(record, NOW + 9);
        let report = history.prune(limits(90, megabytes), stamp).unwrap();
        assert!(history.size_in_bytes().unwrap() <= u64::from(megabytes) * 1_000_000);
        let left: BTreeSet<EntryId> = ids(&all(&history)).into_iter().collect();
        let newest = by_age[20 - kept..].iter().copied();
        assert!(numbers(newest).iter().all(|id| left.contains(id)));
        assert!(!left.contains(&EntryId::new(by_age[19 - kept])));
        assert!(left.contains(&EntryId::new(record)));
        assert!(report.removed > 0);
    }
    append(&history, entry(200, NOW + 10));
    assert_eq!(
        ids(&all(&open(folder.path()).history))[0],
        EntryId::new(200)
    );
}

#[test]
fn a_line_that_cannot_be_read_is_kept() {
    let folder = temporary();
    let history = open(folder.path()).history;
    append(&history, entry(1, NOW - 200 * DAY));
    let file = files_ending(folder.path(), "jsonl").pop().unwrap();
    let mut data = OpenOptions::new().append(true).open(&file).unwrap();
    data.write_all(b"{\"from\":\"another program\"}\n\n")
        .unwrap();
    append(&history, entry(2, NOW - 200 * DAY));
    append(&history, entry(3, NOW));
    assert_eq!(ids(&all(&history)), numbers([3, 2, 1]));
    assert_eq!(ids(&all(&open(folder.path()).history)), numbers([3, 2, 1]));
    let report = history.prune(limits(90, 500), stamp(4, NOW)).unwrap();
    assert_eq!((report.removed, report.remaining), (2, 1));
    assert_eq!(
        fs::read_to_string(&file).unwrap(),
        "{\"from\":\"another program\"}\n\n"
    );
    assert_eq!(ids(&all(&open(folder.path()).history)), numbers([4, 3]));
}

#[test]
fn two_processes_lose_and_tear_nothing_while_a_third_prunes() {
    let folder = temporary();
    let history = small_segments(folder.path());
    for number in 0..300 {
        append(&history, entry(number, NOW - 100 * DAY));
    }
    let mut children =
        [1_000, 2_000].map(|first| Running::start(&format!("append {first}"), folder.path()));
    for child in &mut children {
        child.wait_until_ready();
    }
    let mut seen = 0;
    let mut round = 0;
    while seen < 2 * ENTRIES_OF_ONE_PROCESS {
        round += 1;
        let kept = NonZeroU32::new(99 - (round % 2)).unwrap();
        let limits = HistoryLimits {
            days: kept,
            ..HistoryLimits::default()
        };
        history
            .prune(
                PruneRule::KeepWithin(limits),
                stamp(10_000 + u128::from(round), NOW),
            )
            .unwrap();
        append(&history, entry(20_000 + u128::from(round), NOW - 200 * DAY));
        let now = all(&history)
            .iter()
            .filter(|entry| (1_000..3_000).any(|n| EntryId::new(n) == entry.stamp.id))
            .count();
        let now = u128::try_from(now).unwrap();
        assert!(now >= seen, "an entry disappeared");
        seen = now;
    }
    for child in children {
        child.finish();
    }
    let found = ids(&all(&open(folder.path()).history));
    let expected =
        (1_000..1_000 + ENTRIES_OF_ONE_PROCESS).chain(2_000..2_000 + ENTRIES_OF_ONE_PROCESS);
    for id in numbers(expected) {
        assert_eq!(found.iter().filter(|found| **found == id).count(), 1);
    }
    for line in lines(folder.path()) {
        serde_json::from_str::<StoredEntry>(&line).unwrap();
    }
}

#[test]
fn a_kill_inside_an_entry_loses_only_that_entry() {
    let folder = temporary();
    let history = open(folder.path()).history;
    append(&history, entry(1, NOW));
    let mut child = Running::start("stall 2", folder.path());
    child.wait_until_ready();
    child.kill();
    let file = files_ending(folder.path(), "jsonl").pop().unwrap();
    assert!(!fs::read_to_string(&file).unwrap().ends_with('\n'));
    for history in [&history, &open(folder.path()).history] {
        assert_eq!(ids(&all(history)), numbers([1]));
    }
    append(&history, entry(3, NOW));
    assert_eq!(ids(&all(&open(folder.path()).history)), numbers([3, 1]));
    assert_eq!(lines(folder.path()).len(), 2);
}

#[test]
fn an_entry_that_only_misses_its_line_end_is_kept() {
    let folder = temporary();
    let history = open(folder.path()).history;
    append(&history, entry(1, NOW));
    append(&history, entry(2, NOW));
    let file = files_ending(folder.path(), "jsonl").pop().unwrap();
    let text = fs::read_to_string(&file).unwrap();
    fs::write(&file, text.trim_end()).unwrap();
    append(&history, entry(3, NOW));
    assert_eq!(ids(&all(&history)), numbers([3, 2, 1]));
    assert_eq!(lines(folder.path()).len(), 3);
}

#[test]
fn a_kill_at_any_moment_keeps_every_entry_that_was_told() {
    let folder = temporary();
    let history = open(folder.path()).history;
    let mut told = BTreeSet::new();
    for round in 0..8_u128 {
        let role = format!("append-forever {}", (round + 1) * 1_000_000);
        let mut child = Running::start(&role, folder.path());
        child.wait_until_ready();
        let mut output = Vec::new();
        while output.len() < 20 {
            output.extend(child.line().filter(|line| line.starts_with("wrote")));
        }
        output.extend(child.kill());
        told.extend(output.iter().filter_map(|line| {
            let number = line.strip_prefix("wrote ")?.parse().ok()?;
            Some(EntryId::new(number))
        }));
    }
    append(&history, entry(1, NOW));
    let found = ids(&all(&history));
    let kept: BTreeSet<EntryId> = found.iter().copied().collect();
    assert_eq!(kept.len(), found.len());
    assert!(told.len() >= 160 && told.is_subset(&kept));
    assert!(kept.len() <= told.len() + 9);
    assert_eq!(ids(&all(&open(folder.path()).history)), found);
}

#[test]
fn events_wait_for_space_and_are_written_when_there_is_some() {
    let folder = temporary();
    let disk = Arc::new(FullDisk::default());
    let history = open_on(folder.path(), disk.clone()).history;
    append(&history, entry(1, NOW));
    let before = lines(folder.path());
    disk.set_full(true);
    let since = Timestamp::from_millis(NOW + 1);
    for (number, entries) in [(2, 1), (3, 2)] {
        let at = NOW + i64::try_from(number).unwrap() - 1;
        assert_eq!(
            history.append(entry(number, at)),
            Ok(Appended::WaitingForSpace {
                entries,
                since,
                dropped: 0
            })
        );
        assert_eq!(lines(folder.path()), before);
    }
    assert_eq!(
        history.write_waiting(),
        Ok(Appended::WaitingForSpace {
            entries: 2,
            since,
            dropped: 0
        })
    );
    assert_eq!(ids(&all(&history)), numbers([1]));
    let another = open(folder.path()).history;
    append(&another, entry(4, NOW + 3));
    disk.set_full(false);
    assert_eq!(history.write_waiting(), Ok(Appended::Written));
    for history in [&history, &another, &open(folder.path()).history] {
        assert_eq!(ids(&all(history)), numbers([4, 3, 2, 1]));
    }
}

#[test]
fn a_prune_makes_room_on_a_full_disk_and_is_told_later() {
    let folder = temporary();
    let disk = Arc::new(FullDisk::default());
    let history = open_on(folder.path(), disk.clone()).history;
    append(&history, entry(1, NOW - 100 * DAY));
    append(&history, entry(2, NOW));
    disk.set_full(true);
    let report = history.prune(limits(90, 500), stamp(3, NOW)).unwrap();
    assert_eq!((report.removed, report.remaining), (1, 1));
    assert_eq!(ids(&all(&history)), numbers([2]));
    disk.set_full(false);
    assert_eq!(history.write_waiting(), Ok(Appended::Written));
    assert_eq!(ids(&all(&history)), numbers([3, 2]));
}

#[test]
fn the_index_is_made_again_from_the_entries() {
    let folder = temporary();
    let history = open(folder.path()).history;
    for number in 1..=5 {
        append(&history, entry(number, NOW));
    }
    let expected = numbers((1..=5).rev());
    let index = files_ending(folder.path(), "index").pop().unwrap();
    let whole = fs::read_to_string(&index).unwrap();
    assert_eq!(whole.lines().count(), 5);
    let without_the_second: String = whole
        .split_inclusive('\n')
        .enumerate()
        .filter_map(|(number, line)| (number != 1).then_some(line))
        .collect();
    let wrong_ids = whole.replace("00000003\"", "00000009\"");
    for damaged in [
        "",
        "nonsense\n",
        &whole[..whole.len() / 2],
        &without_the_second,
        &wrong_ids,
    ] {
        fs::write(&index, damaged).unwrap();
        assert_eq!(ids(&all(&open(folder.path()).history)), expected);
    }
    fs::write(&index, &without_the_second).unwrap();
    append(&open(folder.path()).history, entry(6, NOW));
    let again = fs::read_to_string(&index).unwrap();
    assert!(again.starts_with(&whole));
    assert_eq!(again.lines().count(), 6);
}

#[test]
fn one_open_history_sees_what_another_wrote_and_pruned() {
    let folder = temporary();
    let (one, two) = (open(folder.path()).history, open(folder.path()).history);
    for number in 1..=4 {
        let writer = if number % 2 == 0 { &one } else { &two };
        append(
            writer,
            entry(number, NOW - 100 * DAY + i64::try_from(number).unwrap()),
        );
    }
    assert_eq!(ids(&all(&one)), numbers([4, 3, 2, 1]));
    assert_eq!(ids(&all(&two)), numbers([4, 3, 2, 1]));
    let now = stamp(5, NOW - 10 * DAY + 3);
    assert_eq!(one.prune(limits(90, 500), now).unwrap().removed, 2);
    append(&one, entry(6, NOW));
    append(&one, entry(7, NOW));
    assert_eq!(ids(&all(&two)), numbers([7, 6, 5, 4, 3]));
    let index: usize = files_ending(folder.path(), "index")
        .iter()
        .map(|file| fs::read_to_string(file).unwrap().lines().count())
        .sum();
    assert_eq!(index, 5);
}

#[test]
fn a_segment_that_was_rewritten_elsewhere_is_read_again() {
    let of_size = |number: u128, at: i64, bytes: usize| HistoryEntry {
        stamp: stamp(number, at),
        event: changed(&"x".repeat(bytes), ""),
        bodies: None,
    };
    let after_the_prune = HistoryFilter {
        since: Some(Timestamp::from_millis(NOW + 5)),
        ..HistoryFilter::default()
    };
    for is_longer in [false, true] {
        let folder = temporary();
        let (one, two) = (open(folder.path()).history, open(folder.path()).history);
        for number in 0..4 {
            append(&one, of_size(number, NOW, 300_000));
        }
        assert_eq!(two.counts(&after_the_prune).unwrap().workspace, 0);
        let file = files_ending(folder.path(), "jsonl").pop().unwrap();
        let length = || usize::try_from(fs::metadata(&file).unwrap().len()).unwrap();
        let before = length();
        let around_the_text = before / 4 - 300_000;
        let report = one.prune(limits(90, 1), stamp(50, NOW + 5)).unwrap();
        assert_eq!(report.removed, 1);
        let text = before - length() - around_the_text;
        append(&one, of_size(100, NOW + 5, text));
        assert_eq!(length(), before);
        let mut expected = 2;
        if is_longer {
            append(&one, of_size(101, NOW + 5, 10));
            expected = 3;
        }
        let counts = two.counts(&after_the_prune).unwrap();
        assert_eq!(counts.workspace, expected);
    }
}

#[test]
fn the_record_of_a_prune_fits_under_the_limit_too() {
    let folder = temporary();
    let history = open(folder.path()).history;
    for (first, count) in [(0, 3_500), (10_000, 20)] {
        for number in first..first + count {
            let event = Event::Deleted { document: dev() };
            let stamp = stamp(number, NOW);
            append(
                &history,
                HistoryEntry {
                    stamp,
                    event,
                    bodies: None,
                },
            );
        }
        let record = stamp(first + count, NOW);
        let report = history.prune(limits(90, 1), record).unwrap();
        assert!(report.removed > 0);
        let size = history.size_in_bytes().unwrap();
        assert!((990_000..=1_000_000).contains(&size), "{size}");
    }
}

#[test]
fn history_stays_out_of_git() {
    let folder = temporary();
    new_repository(folder.path());
    append(&open(folder.path()).history, entry(1, NOW));
    write(&folder.path().join("a"), "a");
    assert_eq!(private_files_in_index(folder.path()), [""; 0]);
}

#[test]
fn ten_thousand_entries_open_fast() {
    let folder = temporary();
    let history = open(folder.path()).history;
    for number in 0..10_000_u32 {
        append(&history, entry(number.into(), NOW + i64::from(number)));
    }
    let most = if cfg!(debug_assertions) {
        Duration::from_secs(1)
    } else {
        Duration::from_millis(50)
    };
    let timed = |name: &str, most: Duration| {
        let history = open(folder.path()).history;
        let start = Instant::now();
        let page = history.query(&query(100)).unwrap();
        let counts = history.counts(&HistoryFilter::default()).unwrap();
        let took = start.elapsed();
        assert_eq!((page.newest_first.len(), counts.workspace), (100, 10_000));
        println!("first page of 10,000 entries, {name}: {took:?}");
        assert!(took < most, "{name}: {took:?}");
    };
    timed("with an index", most);
    for index in files_ending(folder.path(), "index") {
        fs::remove_file(index).unwrap();
    }
    timed("without an index", 10 * most);
}

#[test]
fn the_user_removes_by_age_or_everything() {
    let folder = temporary();
    let history = open(folder.path()).history;
    for age in [40, 20, 5, 0] {
        append(
            &history,
            entry(age, NOW - i64::try_from(age).unwrap() * DAY),
        );
    }
    let now = Timestamp::from_millis(NOW);
    let older_than = |days| PruneRule::OlderThan {
        days: NonZeroU32::new(days).unwrap(),
    };
    let would_remove = |rule| history.preview_prune(rule, now).unwrap().removed;
    let rules = [60, 30, 7].map(older_than);
    assert_eq!(rules.map(would_remove), [0, 1, 2]);
    assert_eq!(would_remove(PruneRule::Everything), 4);
    history.prune(older_than(7), stamp(100, NOW)).unwrap();
    assert_eq!(ids(&all(&history)), numbers([100, 0, 5]));
    let report = history
        .prune(PruneRule::Everything, stamp(101, NOW))
        .unwrap();
    assert_eq!((report.removed, report.remaining), (3, 0));
    assert_eq!(ids(&all(&history)), numbers([101]));
}

#[test]
fn events_that_wait_have_a_cap_and_a_close_writes_them() {
    let folder = temporary();
    let disk = Arc::new(FullDisk::default());
    let history = open_on(folder.path(), disk.clone()).history;
    disk.set_full(true);
    let most = u128::try_from(FileHistory::MOST_WAITING).unwrap();
    for number in 0..most {
        let _ = history.append(entry(number, NOW)).unwrap();
    }
    let since = Timestamp::from_millis(NOW);
    let entries = FileHistory::MOST_WAITING;
    for dropped in [1, 2] {
        assert_eq!(
            history.append(entry(most + u128::from(dropped), NOW)),
            Ok(Appended::WaitingForSpace {
                entries,
                since,
                dropped
            })
        );
    }
    disk.set_full(false);
    drop(history);
    let history = open(folder.path()).history;
    let counts = history.counts(&HistoryFilter::default()).unwrap();
    assert_eq!(counts.workspace, entries);
    let page = history.query(&query(1)).unwrap();
    assert_eq!(ids(&page.newest_first), numbers([most - 1]));
}

#[test]
fn large_events_that_wait_are_capped_by_size() {
    let folder = temporary();
    let disk = Arc::new(FullDisk::default());
    let history = open_on(folder.path(), disk.clone()).history;
    disk.set_full(true);
    let text = "x".repeat(990_000);
    let waiting = |number| {
        history.append(HistoryEntry {
            stamp: stamp(number, NOW),
            event: changed("", &text),
            bodies: None,
        })
    };
    let last = (0..60).map(waiting).last().unwrap();
    let Ok(Appended::WaitingForSpace {
        entries, dropped, ..
    }) = last
    else {
        panic!("the disk is full");
    };
    assert_eq!((entries, dropped), (50, 10));
    disk.set_full(false);
}

fn files_outside_seen_through_links(leave_links: impl Fn(&Path, &Path)) {
    let folder = temporary();
    let outside = temporary();
    let whole = serde_json::to_string(&entry(900, NOW)).unwrap();
    for name in ["notes", "notes.index"] {
        write(
            &outside.path().join(name),
            &format!("{whole}\ntheir last line"),
        );
    }
    let before = snapshot(outside.path());
    fs::create_dir_all(history_folder(folder.path())).unwrap();
    leave_links(&history_folder(folder.path()), outside.path());
    let history = small_segments(folder.path());
    assert_eq!(all(&history), []);
    for number in 1..=60 {
        append(&history, entry(number, NOW));
    }
    assert_eq!(ids(&all(&history)), numbers((1..=60).rev()));
    let removed = history
        .prune(PruneRule::Everything, stamp(61, NOW))
        .unwrap();
    assert_eq!(removed.removed, 60);
    append(&history, entry(62, NOW));
    drop(history);
    let again = small_segments(folder.path());
    assert_eq!(ids(&all(&again)), numbers([62, 61]));
    assert_eq!(snapshot(outside.path()), before);
}

#[test]
fn history_never_leaves_the_workspace_through_a_link() {
    files_outside_seen_through_links(|history, outside| {
        symlink(outside.join("notes"), history.join("00000001.jsonl")).unwrap();
        symlink(outside.join("notes.index"), history.join("00000001.index")).unwrap();
    });
    files_outside_seen_through_links(|history, outside| {
        symlink(outside.join("new"), history.join("00000001.jsonl")).unwrap();
        symlink(outside.join("new.index"), history.join("00000002.index")).unwrap();
    });
}

#[test]
fn an_index_that_is_a_link_is_not_used_beside_real_entries() {
    let folder = temporary();
    let outside = temporary();
    append(&open(folder.path()).history, entry(1, NOW));
    append(&open(folder.path()).history, entry(2, NOW + DAY / 2));
    let index = history_folder(folder.path()).join("00000001.index");
    let theirs = outside.path().join("theirs");
    let other_menu = fs::read_to_string(&index)
        .unwrap()
        .replace("\"menu\":\"workspace\"", "\"menu\":\"request\"");
    fs::write(&theirs, other_menu).unwrap();
    fs::remove_file(&index).unwrap();
    symlink(&theirs, &index).unwrap();
    let before = snapshot(outside.path());
    let history = open(folder.path()).history;
    append(&history, entry(3, NOW + DAY / 2 + 1));
    assert_eq!(ids(&all(&history)), numbers([3, 2, 1]));
    let days = NonZeroU32::new(10).unwrap();
    let later = NOW + 10 * DAY + DAY / 4;
    let removed = history.prune(PruneRule::OlderThan { days }, stamp(4, later));
    assert_eq!(removed.unwrap().removed, 1);
    assert_eq!(ids(&all(&history)), numbers([4, 3, 2]));
    assert_eq!(snapshot(outside.path()), before);
    assert!(index.is_symlink());
}

#[test]
fn a_file_of_history_that_turns_into_a_link_is_left_alone() {
    let folder = temporary();
    let outside = temporary();
    let theirs = outside.path().join("theirs");
    let history = open(folder.path()).history;
    append(&history, entry(1, NOW));
    let data = history_folder(folder.path()).join("00000001.jsonl");
    fs::rename(&data, &theirs).unwrap();
    symlink(&theirs, &data).unwrap();
    let before = snapshot(outside.path());
    assert_eq!(all(&history), []);
    append(&history, entry(2, NOW));
    assert_eq!(ids(&all(&history)), numbers([2]));
    assert_eq!(snapshot(outside.path()), before);
}

#[test]
fn something_that_is_not_a_file_does_not_stop_history() {
    let folder = temporary();
    let history_folder = history_folder(folder.path());
    fs::create_dir_all(history_folder.join("00000001.jsonl")).unwrap();
    let fifo = Command::new("mkfifo")
        .arg(history_folder.join("00000002.jsonl"))
        .status()
        .unwrap();
    assert!(fifo.success());
    let history = open(folder.path()).history;
    append(&history, entry(1, NOW));
    assert_eq!(ids(&all(&history)), numbers([1]));
}

#[test]
fn the_highest_number_taken_by_a_link_is_an_error_and_not_a_crash() {
    let folder = temporary();
    let last = history_folder(folder.path()).join(format!("{}.jsonl", u64::MAX));
    fs::create_dir_all(last.parent().unwrap()).unwrap();
    symlink("nowhere", &last).unwrap();
    let history = open(folder.path()).history;
    let appended = history.append(entry(1, NOW));
    assert!(
        matches!(appended, Err(HistoryError::Io { .. })),
        "{appended:?}"
    );
}

#[test]
fn a_history_folder_that_is_a_link_is_refused() {
    let folder = temporary();
    let outside = temporary();
    write(&outside.path().join("00000001.jsonl"), "their last line");
    let before = snapshot(outside.path());
    let history = open(folder.path()).history;
    symlink(outside.path(), history_folder(folder.path())).unwrap();
    let refused = Err(HistoryError::Permission(history_folder(
        &folder.path().canonicalize().unwrap(),
    )));
    assert_eq!(history.append(entry(1, NOW)), refused);
    assert_eq!(
        history.query(&query(10)).map(|_| Appended::Written),
        refused
    );
    assert_eq!(
        history
            .prune(PruneRule::Everything, stamp(2, NOW))
            .map(|_| Appended::Written),
        refused
    );
    assert_eq!(snapshot(outside.path()), before);
}

#[test]
fn entries_stay_when_removing_them_cannot_reach_the_limit() {
    let folder = temporary();
    let history = open(folder.path()).history;
    append(&history, entry(1, NOW - 100 * DAY));
    for number in 2..=5 {
        append(&history, entry(number, NOW));
    }
    let file = files_ending(folder.path(), "jsonl").pop().unwrap();
    let mut data = OpenOptions::new().append(true).open(file).unwrap();
    writeln!(data, "{}", "x".repeat(2_000_000)).unwrap();
    let report = history.prune(limits(90, 1), stamp(6, NOW)).unwrap();
    assert_eq!((report.removed, report.remaining), (1, 4));
    assert_eq!(ids(&all(&history)), numbers([6, 5, 4, 3, 2]));
}

#[derive(Debug)]
struct ClosesAfterWrite {
    file: PathBuf,
    is_full: AtomicBool,
}

impl Disk for ClosesAfterWrite {
    fn write_all(&self, file: &mut File, bytes: &[u8]) -> io::Result<()> {
        if self.is_full.load(Ordering::SeqCst) {
            return Err(ErrorKind::StorageFull.into());
        }
        RealDisk.write_all(file, bytes)?;
        if self.file.exists() {
            fs::set_permissions(&self.file, Permissions::from_mode(0o000))?;
        }
        Ok(())
    }
}

#[test]
fn an_entry_is_written_once_when_a_later_step_fails() {
    let folder = temporary();
    let file = history_folder(folder.path()).join("00000001.jsonl");
    let disk = Arc::new(ClosesAfterWrite {
        file: file.clone(),
        is_full: AtomicBool::new(true),
    });
    let history = open_on(folder.path(), disk.clone()).history;
    assert!(matches!(
        history.append(entry(1, NOW)),
        Ok(Appended::WaitingForSpace { entries: 1, .. })
    ));
    disk.is_full.store(false, Ordering::SeqCst);
    assert_eq!(history.write_waiting(), Ok(Appended::Written));
    for number in [2, 3] {
        fs::set_permissions(&file, Permissions::from_mode(0o600)).unwrap();
        assert_eq!(history.append(entry(number, NOW)), Ok(Appended::Written));
    }
    fs::set_permissions(&file, Permissions::from_mode(0o600)).unwrap();
    assert_eq!(ids(&all(&history)), numbers([3, 2, 1]));
    assert_eq!(lines(folder.path()).len(), 3);
}
