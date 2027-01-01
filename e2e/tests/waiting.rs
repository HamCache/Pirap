mod support;

use std::fmt::Write as _;
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use pirap_application::save_guard::{Answer, Answers};
use pirap_application::session::{SaveOutcome, SourceState, WorkspaceSession};
use pirap_domain::{Actor, ImportKind};

use support::{TestFolder, environment, open, save, set, start, write};

const EMPTY: &str = "pirap: 1\nvariables: []\n";

fn many_lines(count: usize) -> String {
    (0..count).fold(String::new(), |mut text, number| {
        writeln!(text, "NAME_{number}=some value of line number {number}").expect("it is memory");
        text
    })
}

fn assert_nobody_waits_for(
    session: &Arc<WorkspaceSession>,
    work: impl FnOnce(&WorkspaceSession) + Send + 'static,
) {
    let working = session.clone();
    let worker = thread::spawn(move || {
        let started = Instant::now();
        work(&working);
        started.elapsed()
    });
    let mut longest = Duration::ZERO;
    while !worker.is_finished() {
        let asked = Instant::now();
        let _ = session.overview();
        longest = longest.max(asked.elapsed());
        thread::sleep(Duration::from_millis(1));
    }
    let took = worker.join().expect("the work is done");
    assert!(longest * 5 < took, "waited {longest:?} of {took:?}");
}

#[test]
fn a_preview_of_a_large_import_keeps_nobody_waiting() {
    let (app_folder, folder) = (TestFolder::new("app"), TestFolder::new("preview"));
    let root = folder.path();
    write(root, "pirap/environments/dev.yaml", EMPTY);
    write(root, "big.env", &many_lines(20_000));
    let session = open(&start(app_folder.path()), root);
    let file = root.join("big.env");
    assert_nobody_waits_for(&session, move |session| {
        let preview = session
            .preview_import(&environment("dev"), &ImportKind::Dotenv, &file, None)
            .expect("the file is readable");
        assert_eq!(preview.rows.len(), 20_000);
    });
}

#[test]
fn a_check_of_a_large_source_keeps_nobody_waiting() {
    let (app_folder, folder) = (TestFolder::new("app"), TestFolder::new("source"));
    let root = folder.path();
    let dev = format!("{EMPTY}sources:\n- kind: dotenv\n  path: big.env\n");
    write(root, "pirap/environments/dev.yaml", &dev);
    write(root, "big.env", "X=1\n");
    let session = open(&start(app_folder.path()), root);
    let source = |session: &WorkspaceSession| {
        let view = session.document(&environment("dev"));
        view.expect("it is open").sources.remove(0)
    };
    let confirmed = session.confirm_source(&environment("dev"), &source(&session).key);
    confirmed.expect("it is in the document");
    write(root, "big.env", &many_lines(20_000));
    assert_nobody_waits_for(&session, WorkspaceSession::refresh);
    let changed = SourceState::Changed { variables: 20_000 };
    assert_eq!(source(&session).state, changed);
}

#[test]
fn a_value_marked_not_secret_keeps_nobody_waiting() {
    let (app_folder, folder) = (TestFolder::new("app"), TestFolder::new("not-secret"));
    let root = folder.path();
    for file in 0..30 {
        let values = (0..300).fold("pirap: 1\nvariables:\n".to_owned(), |mut text, number| {
            let value = format!("https://host-{file}.example.test/path/{number}");
            writeln!(text, "- name: name_{number}\n  value: {value}").expect("it is memory");
            text
        });
        write(root, &format!("pirap/environments/e{file}.yaml"), &values);
    }
    let session = open(&start(app_folder.path()), root);
    let first = environment("e0");
    set(&session, &first, "name_1", "sk_test_abcdefghij0123456789");
    let SaveOutcome::NeedsAnswer(findings) = save(&session, &first) else {
        panic!("the guard asks first");
    };
    let answers = Answers::the_same_for(&findings, Answer::NotASecret);
    assert_nobody_waits_for(&session, move |session| {
        let saved = session.save(&first, &answers, &Actor::User);
        assert!(matches!(saved, Ok(SaveOutcome::Saved { .. })), "{saved:?}");
    });
}
