use std::path::Path;
use std::process::Command;
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

use pirap_application::RowValue;
use pirap_application::ports::{HistoryQuery, StopSwitch};
use pirap_application::session::{NewName, Notice, Place, WorkspaceSession};
use pirap_domain::{Actor, DocPath, Document, HistoryFilter, HistoryMenu, WorkspacePath};

use crate::fixture::{
    CHANGED_FILES, Fixture, LAST_DOCUMENT, RARE_TEXT, REQUESTS, document, request,
};
use crate::sending::{script, send_overhead};
use crate::support::{git, save_now, set};

type Measure = fn(&Fixture) -> Vec<f64>;

pub const HOLD: &str = "hold";

pub const ROWS: [(&str, Measure); 17] = [
    ("open_workspace", open_workspace),
    ("branch_switch", branch_switch),
    ("history_first_page", history_first_page),
    ("history_page_in_session", history_page_in_session),
    ("history_search", history_search),
    ("git_graph", git_graph),
    ("git_changes", git_changes),
    ("git_changes_many", git_changes_many),
    ("stage_and_unstage_many", stage_and_unstage_many),
    ("save_with_secret", save_with_secret),
    ("edit_and_read", edit_and_read),
    ("search_requests", search_requests),
    ("tree_of_requests", tree_of_requests),
    ("move_many_requests", move_many_requests),
    ("session_memory", session_memory),
    ("script", script),
    ("send_overhead", send_overhead),
];

const SWITCH_ROUNDS: usize = 20;
const LONGEST_SWITCH: Duration = Duration::from_secs(30);

fn millis(duration: Duration) -> f64 {
    duration.as_secs_f64() * 1000.0
}

pub fn timed<T>(task: impl FnOnce() -> T) -> (f64, T) {
    let start = Instant::now();
    let result = task();
    (millis(start.elapsed()), result)
}

pub fn repeat(times: usize, mut sample: impl FnMut(usize) -> f64) -> Vec<f64> {
    (0..times).map(&mut sample).collect()
}

pub fn silent(fixture: &Fixture) -> Arc<WorkspaceSession> {
    fixture.open(Arc::new(|_| {}))
}

fn first_page() -> HistoryQuery {
    HistoryQuery {
        menu: HistoryMenu::Workspace,
        filter: HistoryFilter::default(),
        older_than: None,
        limit: 100.try_into().unwrap(),
    }
}

fn open_workspace(fixture: &Fixture) -> Vec<f64> {
    repeat(20, |_| {
        let app = fixture.app();
        let (took, session) = timed(|| app.open(&fixture.root(), Arc::new(|_| {})).unwrap());
        assert!(session.document(&document(LAST_DOCUMENT)).is_some());
        took
    })
}

fn branch_switch(fixture: &Fixture) -> Vec<f64> {
    let (send, switched) = mpsc::channel();
    let session = fixture.open(Arc::new(move |notice| {
        if matches!(notice, Notice::BranchSwitched { .. }) {
            let _ = send.send(());
        }
    }));
    set(&session, &document(0), "variable_1", "typed on main");
    session.flush().unwrap();
    let root = fixture.root();
    let took = repeat(2 * SWITCH_ROUNDS, |number| {
        let branch = ["feature", "main"][number % 2];
        git(root.as_path(), &["switch", "-q", branch]);
        let (took, seen) = timed(|| switched.recv_timeout(LONGEST_SWITCH));
        seen.unwrap();
        let view = session.document(&document(LAST_DOCUMENT)).unwrap();
        let expected = format!("{branch}-{LAST_DOCUMENT}-1");
        assert_eq!(view.rows[1].value, RowValue::Plain(expected));
        took
    });
    session.discard_draft(&document(0), &Actor::User).unwrap();
    took
}

fn history_first_page(fixture: &Fixture) -> Vec<f64> {
    repeat(30, |_| {
        let history = fixture.open_store().history;
        let (took, (page, counts)) = timed(|| {
            let page = history.query(&first_page()).unwrap();
            (page, history.counts(&HistoryFilter::default()).unwrap())
        });
        assert_eq!(page.newest_first.len(), 100);
        assert!(counts.workspace >= 10_000);
        took
    })
}

fn history_page_in_session(fixture: &Fixture) -> Vec<f64> {
    let session = silent(fixture);
    repeat(30, |_| {
        let (took, page) = timed(|| {
            let counts = session.history_counts(&HistoryFilter::default(), "");
            assert!(counts.unwrap().workspace >= 10_000);
            session.history(&first_page(), "").unwrap()
        });
        assert_eq!(page.newest_first.len(), 100);
        took
    })
}

fn history_search(fixture: &Fixture) -> Vec<f64> {
    let session = silent(fixture);
    repeat(10, |_| {
        let (took, (page, counts)) = timed(|| {
            let page = session.history(&first_page(), RARE_TEXT).unwrap();
            let counts = session.history_counts(&HistoryFilter::default(), RARE_TEXT);
            (page, counts.unwrap())
        });
        assert_eq!((page.newest_first.len(), counts.workspace), (1, 1));
        took
    })
}

fn git_graph(fixture: &Fixture) -> Vec<f64> {
    repeat(10, |_| {
        let git = fixture.open_store().git;
        let (took, page) = timed(|| git.commits(0, 200.try_into().unwrap()).unwrap());
        assert_eq!(page.commits.len(), 200);
        took
    })
}

fn save_with_secret(fixture: &Fixture) -> Vec<f64> {
    let session = silent(fixture);
    let path = document(1);
    let took = repeat(50, |number| {
        set(&session, &path, "variable_1", &format!("saved {number}"));
        set(
            &session,
            &path,
            "api_key",
            &format!("typed-secret-{number}"),
        );
        timed(|| save_now(&session, &path)).0
    });
    git(fixture.root().as_path(), &["checkout", "-q", "--", "pirap"]);
    took
}

fn git_changes(fixture: &Fixture) -> Vec<f64> {
    let session = fixture.open_beside_many_files();
    repeat(20, |_| {
        let (took, changes) = timed(|| session.changes().unwrap().unwrap());
        assert_eq!((changes.staged.total, changes.unstaged.total), (0, 1));
        took
    })
}

fn git_changes_many(fixture: &Fixture) -> Vec<f64> {
    let session = fixture.open_with_many_changes();
    repeat(20, |_| {
        let (took, changes) = timed(|| session.changes().unwrap().unwrap());
        assert_eq!(changes.unstaged.total, CHANGED_FILES);
        took
    })
}

fn stage_and_unstage_many(fixture: &Fixture) -> Vec<f64> {
    let session = fixture.open_with_many_changes();
    let changes = session.changes().unwrap().unwrap();
    let files: Vec<WorkspacePath> = changes.unstaged.files.into_iter().map(|f| f.path).collect();
    assert_eq!(files.len(), CHANGED_FILES);
    let stop = StopSwitch::default();
    let stage_and_unstage = |_| {
        let (staging, staged) = timed(|| session.stage(&files, &stop));
        let (unstaging, unstaged) = timed(|| session.unstage(&files, &stop));
        assert_eq!((staged, unstaged), (Ok(()), Ok(())));
        staging.max(unstaging)
    };
    let _git_writes_every_file_once = stage_and_unstage(0);
    let took = repeat(5, stage_and_unstage);
    assert_eq!(session.changes().unwrap().unwrap().staged.total, 0);
    took
}

fn edit_and_read(fixture: &Fixture) -> Vec<f64> {
    let session = silent(fixture);
    let path = document(2);
    let took = repeat(200, |number| {
        let value = format!("typed {number}");
        let (took, shown) = timed(|| {
            set(&session, &path, "variable_1", &value);
            (session.document(&path).unwrap(), session.overview())
        });
        assert_eq!(shown.0.rows[1].value, RowValue::Plain(value));
        took
    });
    session.discard_draft(&path, &Actor::User).unwrap();
    took
}

fn search_requests(fixture: &Fixture) -> Vec<f64> {
    let session = fixture.open_with_many_requests();
    let texts = ["", "request", "items/19", "request 1999", "none of these"];
    repeat(100, |round| {
        rename_a_request_in_its_draft(&session, round);
        let (millis, found) = timed(|| session.search(texts[round % texts.len()], 50));
        assert!(found.len() <= 50);
        millis
    })
}

fn tree_of_requests(fixture: &Fixture) -> Vec<f64> {
    let session = fixture.open_with_many_requests();
    repeat(100, |round| {
        rename_a_request_in_its_draft(&session, round);
        let (millis, items) = timed(|| session.tree());
        assert!(items.len() > REQUESTS);
        millis
    })
}

fn rename_a_request_in_its_draft(session: &WorkspaceSession, round: usize) {
    let edit = |document: &mut Document| {
        if let Document::Request(request) = document {
            request.name = format!("Renamed {round}");
        }
    };
    session.edit_document(&request(REQUESTS / 2), edit).unwrap();
}

fn move_many_requests(fixture: &Fixture) -> Vec<f64> {
    let session = fixture.open_with_many_requests();
    let folder: DocPath = "collections/team-0/folder-0/folder.yaml".parse().unwrap();
    let place = Place::at_the_end_of(&"collections/team-1/collection.yaml".parse().unwrap());
    repeat(5, |_| {
        let name = NewName::parse("Moved").unwrap();
        session
            .rename_in_tree(&folder, &name, &Actor::User)
            .unwrap();
        let (millis, moved) = timed(|| session.move_in_tree(&folder, &place, &Actor::User));
        let undo = moved.unwrap().undo.unwrap();
        session.undo_move(&undo, &Actor::User).unwrap();
        millis
    })
}

fn session_memory(fixture: &Fixture) -> Vec<f64> {
    repeat(3, |_| {
        let program = std::env::current_exe().unwrap();
        let root = fixture.root();
        let folder = root.as_path().parent().unwrap();
        let output = Command::new(program).arg(HOLD).arg(folder).output();
        let output = output.unwrap();
        assert!(output.status.success());
        String::from_utf8(output.stdout)
            .unwrap()
            .trim()
            .parse()
            .unwrap()
    })
}

pub fn memory_of_a_session(folder: &str) -> f64 {
    let session = silent(&Fixture::at(Path::new(folder)));
    session.history(&first_page(), RARE_TEXT).unwrap();
    session.commits(0, 200.try_into().unwrap()).unwrap();
    let process = std::process::id().to_string();
    let resident = Command::new("ps")
        .args(["-o", "rss=", "-p", &process])
        .output()
        .unwrap();
    let kibibytes: f64 = String::from_utf8(resident.stdout)
        .unwrap()
        .trim()
        .parse()
        .unwrap();
    kibibytes * 1024.0 / 1_000_000.0
}
