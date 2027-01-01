#![expect(clippy::unwrap_used, reason = "a failed step of a test should stop it")]

mod files;

use std::fs;
use std::io::ErrorKind;
use std::num::{NonZeroU32, NonZeroUsize};
use std::path::{Path, PathBuf};

use files::{branch, dev, open, temporary};
use pirap_application::ports::{
    Appended, HistoryCursor, HistoryError, HistoryQuery, HistoryStore, PruneRule, TextSearch,
};
use pirap_domain::{
    Actor, EntryId, Event, EventStamp, HistoryEntry, HistoryFilter, HistoryLimits, HistoryMenu,
    KeptBodies, KeptBody, KeptContent, RedactedText, Redactor, SecretValue, Timestamp, VarName,
};

const NOW: i64 = 20_000 * 24 * 60 * 60 * 1000 + 1_000;

fn text(value: &str) -> RedactedText {
    Redactor::default().redact(value)
}

fn body(value: &str) -> KeptBody {
    KeptBody {
        media_type: Some(text("text/plain")),
        is_cut: false,
        content: KeptContent::Text { text: text(value) },
    }
}

fn bodies(request: &str, answer: &str) -> KeptBodies {
    KeptBodies {
        written_headers: vec![text("X-Note")],
        request: Some(body(request)),
        answer: Some(body(answer)),
    }
}

fn nothing_was_sent() -> KeptBodies {
    KeptBodies {
        written_headers: Vec::new(),
        request: None,
        answer: None,
    }
}

fn stamp(number: u128) -> EventStamp {
    EventStamp {
        id: EntryId::new(number),
        at: Timestamp::from_millis(NOW),
        actor: Actor::User,
        branch: branch("branch:main"),
        commit: None,
    }
}

fn entry(number: u128, to: &str, bodies: Option<KeptBodies>) -> HistoryEntry {
    HistoryEntry {
        stamp: stamp(number),
        event: Event::VariableChanged {
            document: dev(),
            name: VarName::parse("base_url").unwrap(),
            from: None,
            to: Some(text(to)),
        },
        bodies,
    }
}

fn append(history: &dyn HistoryStore, entry: HistoryEntry) {
    assert_eq!(history.append(entry), Ok(Appended::Written));
}

fn cursor(number: u128) -> HistoryCursor {
    HistoryCursor {
        at: Timestamp::from_millis(NOW),
        id: EntryId::new(number),
    }
}

fn query() -> HistoryQuery {
    HistoryQuery {
        menu: HistoryMenu::Workspace,
        filter: HistoryFilter::default(),
        older_than: None,
        limit: NonZeroUsize::new(100).unwrap(),
    }
}

fn file(folder: &Path, ending: &str) -> PathBuf {
    folder.join(format!("pirap/history/00000001.{ending}"))
}

fn opened(history: &dyn HistoryStore, number: u128) -> Option<KeptBodies> {
    let stored = history.bodies(cursor(number)).unwrap();
    stored.map(|stored| stored.redact(&Redactor::default()))
}

fn listed(history: &dyn HistoryStore) -> usize {
    history.query(&query()).unwrap().newest_first.len()
}

fn spoil_the_bodies(folder: &Path) {
    let path = file(folder, "jsonl");
    let written = fs::read_to_string(&path).unwrap();
    let spoiled = written.lines().map(|line| {
        let (head, bodies) = line.split_once(",\"bodies\":").unwrap();
        format!(
            "{head}{}\n",
            "x".repeat(bodies.len() + ",\"bodies\":".len())
        )
    });
    let spoiled: String = spoiled.collect();
    assert_eq!(spoiled.len(), written.len());
    fs::write(&path, spoiled).unwrap();
}

#[test]
fn bodies_are_read_back_for_the_entry_that_is_opened() {
    let folder = temporary();
    let history = open(folder.path()).history;
    append(&history, entry(1, "a", None));
    append(&history, entry(2, "b", Some(nothing_was_sent())));
    append(&history, entry(3, "c", Some(bodies("sent \"é\"", "came"))));
    for history in [history, open(folder.path()).history] {
        assert_eq!(listed(&history), 3);
        assert_eq!(opened(&history, 1), None);
        assert_eq!(opened(&history, 2), Some(nothing_was_sent()));
        assert_eq!(opened(&history, 3), Some(bodies("sent \"é\"", "came")));
        let gone = history.bodies(cursor(9));
        assert!(
            matches!(
                gone,
                Err(HistoryError::Io {
                    kind: ErrorKind::NotFound,
                    ..
                })
            ),
            "{gone:?}"
        );
    }
}

#[test]
fn a_list_a_search_and_the_counts_read_no_body() {
    for is_index_made_again in [false, true] {
        let folder = temporary();
        let history = open(folder.path()).history;
        for number in 1..=3 {
            append(
                &history,
                entry(number, "green", Some(bodies("sent", "came"))),
            );
        }
        let history = if is_index_made_again {
            drop(history);
            fs::remove_file(file(folder.path(), "index")).unwrap();
            open(folder.path()).history
        } else {
            history
        };
        assert_eq!(listed(&history), 3);
        spoil_the_bodies(folder.path());
        assert_eq!(listed(&history), 3);
        let find = |words| TextSearch::new(words, Redactor::default());
        let found = |words| {
            let page = history.search(&query(), &find(words)).unwrap();
            page.newest_first.len()
        };
        assert_eq!([found("green"), found("came")], [3, 0]);
        let filter = HistoryFilter::default();
        let counted = history.search_counts(&filter, &find("green")).unwrap();
        assert_eq!(counted, history.counts(&filter).unwrap());
    }
}

#[test]
fn an_index_from_before_bodies_were_kept_still_works() {
    let folder = temporary();
    let history = open(folder.path()).history;
    append(&history, entry(1, "a", Some(bodies("sent", "came"))));
    drop(history);
    let index = file(folder.path(), "index");
    let written = fs::read_to_string(&index).unwrap();
    let (start, _) = written.split_once(",\"head\":").unwrap();
    fs::write(&index, format!("{start}}}\n")).unwrap();
    let history = open(folder.path()).history;
    assert_eq!(listed(&history), 1);
    assert_eq!(opened(&history, 1), Some(bodies("sent", "came")));
}

#[test]
fn a_whole_entry_stays_under_one_megabyte_and_the_answer_is_cut_first() {
    let (small, large) = ("r".repeat(300_000), "\"".repeat(900_000));
    let huge = "h".repeat(2_000_000);
    for (to, request, answer, is_cut) in [
        ("a", &small, &large, [false, true]),
        ("a", &large, &small, [true, true]),
        (huge.as_str(), &small, &small, [true, true]),
    ] {
        let folder = temporary();
        let history = open(folder.path()).history;
        append(&history, entry(1, to, Some(bodies(request, answer))));
        let length = fs::metadata(file(folder.path(), "jsonl")).unwrap().len();
        assert!((990_000..=1_000_000).contains(&length), "{length}");
        assert_eq!(listed(&history), 1);
        let kept = opened(&history, 1).unwrap();
        let marks = [&kept.request, &kept.answer];
        let marks = marks.map(|body| body.as_ref().unwrap().is_cut);
        assert_eq!(marks, is_cut);
    }
}

#[test]
fn the_limit_in_megabytes_counts_the_bodies() {
    let folder = temporary();
    let history = open(folder.path()).history;
    for number in 1..=4 {
        let long = "a".repeat(400_000);
        append(&history, entry(number, "a", Some(bodies(&long, "came"))));
    }
    assert!(history.size_in_bytes().unwrap() > 1_600_000);
    let rule = PruneRule::KeepWithin(HistoryLimits {
        days: NonZeroU32::new(90).unwrap(),
        megabytes: NonZeroU32::new(1).unwrap(),
    });
    let report = history.prune(rule, stamp(9)).unwrap();
    assert_eq!((report.removed, report.remaining), (2, 2));
    assert_eq!(opened(&history, 4).unwrap().answer, Some(body("came")));
}

#[test]
fn a_body_is_hidden_again_with_what_is_secret_now() {
    let folder = temporary();
    let history = open(folder.path()).history;
    append(&history, entry(1, "a", Some(bodies("say horse", "came"))));
    let stored = history.bodies(cursor(1)).unwrap().unwrap();
    assert!(!format!("{stored:?}").contains("horse"));
    let now = Redactor::new([&SecretValue::new("horse")]);
    assert_eq!(stored.redact(&now), bodies("say ***", "came"));
}
