use std::thread;

use pirap_application::ports::{ChangesError, StopSwitch, StoreError};
use pirap_application::session::{
    CommitOutcome, FindingPlace, NewName, Notice, SecretInCommit, SecretsInCommit,
};
use pirap_domain::{
    Actor, ChangeKind, ChangeSide, Changes, Document, Environment, FileDiff, IndexId, Operation,
    RawText, Variable, WorkspacePath,
};

use crate::lab::{Lab, dev, environment, name};

const DEV: &str = "pirap/environments/dev.yaml";
const NOTES: &str = "pirap/notes.txt";

fn path(text: &str) -> WorkspacePath {
    text.parse().unwrap()
}

fn listed(changes: &Changes, side: ChangeSide) -> Vec<(String, ChangeKind)> {
    let list = match side {
        ChangeSide::Staged => &changes.staged,
        ChangeSide::Unstaged => &changes.unstaged,
    };
    let files = list.files.iter();
    files
        .map(|file| (file.path.to_string(), file.kind.clone()))
        .collect()
}

fn lab_with_a_secret() -> Lab {
    let labelled = Document::Environment(Environment {
        variables: vec![Variable::secret(name("token"))],
        ..Environment::default()
    });
    let lab = Lab::new([(dev(), labelled)]);
    lab.put_secret(&dev(), "token", "hunter2-long");
    lab
}

#[test]
fn files_move_between_the_lists_and_into_a_commit_with_one_notice_each() {
    let lab = Lab::new([]);
    let changes = &lab.workspace.changes;
    changes.put_committed(DEV, "a");
    changes.put_on_disk(DEV, Some("b"));
    changes.put_on_disk(NOTES, Some("new"));
    let session = lab.open();
    lab.take_notices();
    let stop = StopSwitch::default();

    session.stage(&[path(DEV), path(NOTES)], &stop).unwrap();
    assert_eq!(lab.take_notices(), [Notice::WorktreeChanged]);
    let now = session.changes().unwrap().unwrap();
    assert_eq!(listed(&now, ChangeSide::Unstaged), []);
    assert_eq!(
        listed(&now, ChangeSide::Staged),
        [
            (DEV.to_owned(), ChangeKind::Modified),
            (NOTES.to_owned(), ChangeKind::Added)
        ]
    );
    session.unstage(&[path(NOTES)], &stop).unwrap();
    assert_eq!(lab.take_notices(), [Notice::WorktreeChanged]);

    let outcome = session.commit("Change dev\n\nWhy", None, &stop).unwrap();
    let CommitOutcome::Committed { commit, files, .. } = outcome else {
        panic!("{outcome:?}");
    };
    assert_eq!(files, 1);
    assert_eq!(lab.take_notices(), [Notice::WorktreeChanged]);
    let now = session.changes().unwrap().unwrap();
    assert_eq!(now.head.commit, Some(commit));
    assert_eq!(now.last_commit.unwrap().summary, "Change dev");
    assert!(now.staged.is_empty());
    assert_eq!(changes.commit_messages(), ["Change dev\n\nWhy"]);
}

#[test]
fn a_commit_needs_a_message_and_something_staged() {
    let lab = Lab::new([]);
    let session = lab.open();
    let stop = StopSwitch::default();
    assert_eq!(
        session.commit(" \n", None, &stop),
        Err(ChangesError::EmptyMessage)
    );
    assert_eq!(
        session.commit("x", None, &stop),
        Err(ChangesError::NothingStaged)
    );
    lab.workspace.changes.put_staged(NOTES, Some("new"));
    let merge = Some(Operation::Merge);
    lab.workspace.changes.set_operation(merge);
    assert_eq!(
        session.commit("x", None, &stop),
        Err(ChangesError::OperationInProgress(Operation::Merge))
    );
}

#[test]
fn a_private_file_stops_the_commit_and_is_never_shown() {
    let lab = Lab::new([]);
    let changes = &lab.workspace.changes;
    let secret = "pirap/environments/dev.secret";
    changes.put_on_disk(secret, Some("token: x"));
    let session = lab.open();
    let now = session.changes().unwrap().unwrap();
    assert!(now.unstaged.is_empty());

    changes.put_staged(secret, Some("token: x"));
    let stop = StopSwitch::default();
    let refused = session.commit("x", None, &stop);
    let Err(ChangesError::PrivateFiles(files)) = refused else {
        panic!("{refused:?}");
    };
    assert_eq!(files[0].path, path(secret));
    assert!(!files[0].is_in_last_commit);
    assert_eq!(
        session.diff(&path(secret), ChangeSide::Staged),
        Ok(FileDiff::Private)
    );
}

#[test]
fn a_secret_is_asked_about_and_the_answer_counts_for_that_content_only() {
    let lab = lab_with_a_secret();
    let changes = &lab.workspace.changes;
    changes.put_committed(NOTES, "one\n");
    changes.put_staged(NOTES, Some("one\nuse hunter2-long here\n"));
    let session = lab.open();
    let stop = StopSwitch::default();

    let ask = session.commit("x", None, &stop).unwrap();
    let CommitOutcome::NeedsAnswer { index, secrets } = ask else {
        panic!("{ask:?}");
    };
    let [
        SecretInCommit {
            file,
            place,
            copy_of,
        },
    ] = secrets.found.as_slice()
    else {
        panic!("{secrets:?}");
    };
    assert_eq!((file, place), (&path(NOTES), &FindingPlace::Line(2)));
    assert_eq!(copy_of.as_ref().unwrap().variable, name("token"));
    assert!(!format!("{secrets:?}").contains("hunter2"));

    changes.put_staged(NOTES, Some("one\nand hunter2-long there\n"));
    let again = session.commit("x", Some(&index), &stop).unwrap();
    let CommitOutcome::NeedsAnswer { index, .. } = again else {
        panic!("{again:?}");
    };
    let done = session.commit("x", Some(&index), &stop).unwrap();
    assert!(matches!(done, CommitOutcome::Committed { .. }));

    changes.put_staged(NOTES, Some("two\nand hunter2-long there\n"));
    let known_already = session.commit("x", None, &stop).unwrap();
    assert!(matches!(known_already, CommitOutcome::Committed { .. }));
}

#[test]
fn a_document_is_searched_field_by_field() {
    let lab = lab_with_a_secret();
    let changes = &lab.workspace.changes;
    let staged = environment(&[
        ("api_key", "sk-live-4242424242424242"),
        ("copy", "hunter2-long"),
    ]);
    changes.read_as_a_document("staged", staged);
    changes.put_staged(DEV, Some("staged"));
    let session = lab.open();
    let ask = session.commit("x", None, &StopSwitch::default()).unwrap();
    let CommitOutcome::NeedsAnswer { secrets, .. } = ask else {
        panic!("{ask:?}");
    };
    let variables: Vec<_> = secrets
        .found
        .iter()
        .map(|found| match &found.place {
            FindingPlace::Field { place, .. } => (format!("{place:?}"), found.copy_of.is_some()),
            FindingPlace::Line(line) => (line.to_string(), false),
        })
        .collect();
    assert_eq!(
        variables,
        [
            ("Variable(\"api_key\")".to_owned(), false),
            ("Variable(\"copy\")".to_owned(), true)
        ]
    );
}

#[test]
fn what_a_hook_prints_hides_known_secrets() {
    let lab = lab_with_a_secret();
    let changes = &lab.workspace.changes;
    changes.put_staged(NOTES, Some("new"));
    changes.fail_next_write(ChangesError::HookRefused {
        hook: "pre-commit".to_owned(),
        output: RawText::new("found hunter2-long in notes"),
    });
    let session = lab.open();
    let refused = session.commit("x", None, &StopSwitch::default());
    let Err(ChangesError::HookRefused { hook, output }) = refused else {
        panic!("{refused:?}");
    };
    assert_eq!(hook, "pre-commit");
    assert_eq!(output.as_str(), "found *** in notes");
}

#[test]
fn a_long_hook_can_be_stopped_and_nothing_else_writes_meanwhile() {
    let lab = Lab::new([]);
    let changes = &lab.workspace.changes;
    changes.put_staged(NOTES, Some("new"));
    changes.start_a_long_hook();
    let session = lab.open();
    let stop = StopSwitch::default();
    thread::scope(|scope| {
        let commit = scope.spawn(|| session.commit("x", None, &stop));
        while !changes.waits_for_the_hook() {
            assert!(!commit.is_finished());
            thread::yield_now();
        }
        let meanwhile = session.stage(&[], &StopSwitch::default());
        assert_eq!(meanwhile, Err(ChangesError::Busy));
        session
            .create_environment(&NewName::parse("other").unwrap(), &Actor::User)
            .unwrap();
        stop.stop();
        assert_eq!(commit.join().unwrap(), Err(ChangesError::Stopped));
    });
    assert_eq!(changes.commit_messages(), Vec::<String>::new());
}

fn asked(outcome: CommitOutcome) -> (IndexId, SecretsInCommit) {
    let CommitOutcome::NeedsAnswer { index, secrets } = outcome else {
        panic!("{outcome:?}");
    };
    (index, secrets)
}

#[test]
fn every_new_line_of_every_file_is_searched() {
    let key = "-----BEGIN PRIVATE KEY-----\nabc\ndef\n-----END PRIVATE KEY-----\n";
    for (file, before, now, lines) in [
        (NOTES, "", "one\npassword: hunter3\n", vec![2]),
        (
            NOTES,
            "password: hunter3\n",
            "password: hunter3\n\nx\n",
            vec![],
        ),
        (NOTES, "a\n", key, vec![1]),
        (NOTES, key, &format!("a\n{key}")[..], vec![]),
        (
            NOTES,
            "",
            "use hunter2-long\nor password: hunter3\n",
            vec![1, 2],
        ),
        (NOTES, "", "\u{0}\u{1}password: hunter3\n", vec![]),
        (NOTES, "", "\u{0}\u{1}hunter2-long\n", vec![1]),
        (".gitignore", "", "*.secret\n# password: hunter3\n", vec![2]),
        (
            "pirap/environments/other.yaml",
            "",
            "pirap: 1\n<<<\npassword: hunter3\n",
            vec![3],
        ),
    ] {
        let lab = lab_with_a_secret();
        let changes = &lab.workspace.changes;
        changes.put_committed(file, before);
        changes.put_staged(file, Some(now));
        let session = lab.open();
        let outcome = session
            .commit("feat: x", None, &StopSwitch::default())
            .unwrap();
        if lines.is_empty() {
            assert!(
                matches!(outcome, CommitOutcome::Committed { .. }),
                "{now:?}"
            );
            continue;
        }
        let found = asked(outcome).1.found;
        let places: Vec<_> = found.iter().map(|found| found.place.clone()).collect();
        let expected: Vec<_> = lines.into_iter().map(FindingPlace::Line).collect();
        assert_eq!(places, expected, "{now:?}");
    }
}

#[test]
fn a_comment_in_a_document_is_searched_and_a_field_is_told_once() {
    let api_key = "sk-live-4242424242424242";
    let staged = format!(
        "pirap: 1\nvariables:\n- name: api_key\n  value: \"{api_key}\"\n\
         - name: commit\n  value: 3f786850e387550fdab836ed7e6dc881de23001b\n\
         - name: copy\n  value: hunter2-long\n# old password: hunter3\n\
         # it was hunter2-long\n\nx_unknown: blue-horse-7\n"
    );
    let lab = lab_with_a_secret();
    lab.put_secret(&dev(), "pin", "blue-horse-7");
    let changes = &lab.workspace.changes;
    let document = environment(&[
        ("api_key", api_key),
        ("commit", "3f786850e387550fdab836ed7e6dc881de23001b"),
        ("copy", "hunter2-long"),
    ]);
    changes.read_as_a_document(&staged, document);
    changes.put_staged(DEV, Some(&staged));
    let session = lab.open();
    let outcome = session.commit("feat: x", None, &StopSwitch::default());
    let found = asked(outcome.unwrap()).1.found;
    let places: Vec<String> = found
        .iter()
        .map(|found| match &found.place {
            FindingPlace::Field { place, .. } => format!("{place:?}"),
            FindingPlace::Line(line) => format!("{line} {}", found.copy_of.is_some()),
        })
        .collect();
    assert_eq!(
        places,
        [
            "Variable(\"api_key\")",
            "Variable(\"copy\")",
            "9 false",
            "10 true",
            "12 true"
        ]
    );
}

#[test]
fn the_message_is_searched_and_the_answer_counts_for_that_message() {
    let lab = lab_with_a_secret();
    lab.workspace.changes.put_staged(NOTES, Some("new"));
    let session = lab.open();
    let stop = StopSwitch::default();
    let message = "feat: x\n\nuse hunter2-long\npassword: hunter3\n";
    let commit =
        |message: &str, answer: Option<&IndexId>| session.commit(message, answer, &stop).unwrap();
    let (index, secrets) = asked(commit(message, None));
    assert_eq!(secrets.found, []);
    let lines: Vec<_> = secrets
        .in_message
        .iter()
        .map(|found| (found.line, found.copy_of.is_some()))
        .collect();
    assert_eq!(lines, [(3, true), (4, false)]);
    assert!(!format!("{secrets:?}").contains("hunter"));

    let (other, _) = asked(commit("feat: y\n\npassword: hunter4", Some(&index)));
    assert_ne!(other, index);
    lab.workspace.changes.put_staged(NOTES, Some("newer"));
    let (newer, _) = asked(commit(message, Some(&index)));
    assert_ne!(newer, index);
    let made = commit(message, Some(&newer));
    assert!(matches!(made, CommitOutcome::Committed { .. }));
}

#[test]
fn what_git_prints_is_hidden_while_not_every_secret_is_known() {
    let lab = lab_with_a_secret();
    lab.workspace.changes.put_on_disk(NOTES, Some("new"));
    let unreadable = StoreError::Parse {
        file: "environments/dev.secret".to_owned(),
        line: None,
    };
    let documents = &lab.workspace.documents;
    documents.break_private_values(&dev(), Some(unreadable));
    let session = lab.open();
    lab.workspace.changes.fail_next_write(ChangesError::Failed {
        output: RawText::new("the filter read hunter9"),
    });
    let failed = session.stage(&[path(NOTES)], &StopSwitch::default());
    let Err(ChangesError::Failed { output }) = failed else {
        panic!("{failed:?}");
    };
    assert_eq!(output.as_str(), "***");
}
