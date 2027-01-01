use std::sync::Arc;

use pirap_application::save_guard::{Answer, Answers};
use pirap_application::session::{HeaderSetAt, SaveOutcome, SessionError, WorkspaceSession};
use pirap_domain::{Actor, DocPath, Document, Globals, HeaderEntry, HeaderSet, Workspace};

use crate::lab::Lab;

const CREDENTIAL: &str = "Bearer made-up-8Jq2LxV0pRz7TnW4";

fn header(name: &str, value: &str) -> HeaderEntry {
    HeaderEntry::new(name, value)
}

fn set_of(name: &str, headers: Vec<HeaderEntry>) -> HeaderSet {
    HeaderSet {
        name: name.to_owned(),
        headers,
        extra: Default::default(),
    }
}

fn workspace(header_sets: Vec<HeaderSet>) -> Document {
    Document::Workspace(Workspace {
        header_sets,
        ..Workspace::default()
    })
}

fn lab_with(header_sets: Vec<HeaderSet>) -> Lab {
    Lab::new([
        (DocPath::workspace(), workspace(header_sets)),
        (DocPath::globals(), Document::Globals(Globals::default())),
    ])
}

fn saved_sets(lab: &Lab) -> Vec<HeaderSet> {
    let (Document::Workspace(workspace), _) = lab.on_disk(&DocPath::workspace()).unwrap() else {
        panic!("workspace.yaml holds the workspace");
    };
    workspace.header_sets
}

fn json_set() -> HeaderSet {
    set_of("JSON API", vec![header("Accept", "application/json")])
}

fn at(position: usize, name: &str) -> HeaderSetAt {
    HeaderSetAt {
        position,
        name: name.to_owned(),
    }
}

fn save(
    session: &WorkspaceSession,
    name: &str,
    headers: Vec<HeaderEntry>,
) -> Result<SaveOutcome, SessionError> {
    session.save_header_set(name, headers, &Answers::default(), &Actor::User)
}

fn is_saved(outcome: &Result<SaveOutcome, SessionError>) -> bool {
    matches!(outcome, Ok(SaveOutcome::Saved { .. }))
}

#[test]
fn rows_are_saved_as_a_new_set_under_a_trimmed_name() {
    let lab = lab_with(vec![json_set()]);
    let session: Arc<WorkspaceSession> = lab.open();

    let outcome = save(&session, "  No cache ", vec![header("Pragma", "no-cache")]);

    assert!(is_saved(&outcome), "{outcome:?}");
    assert_eq!(
        saved_sets(&lab),
        [
            json_set(),
            set_of("No cache", vec![header("Pragma", "no-cache")])
        ]
    );
}

#[test]
fn a_set_needs_a_name_that_no_other_set_has() {
    let lab = lab_with(vec![json_set(), set_of("Other", Vec::new())]);
    let session = lab.open();
    let answers = Answers::default();

    let empty = save(&session, "  ", Vec::new());
    let taken = save(&session, " JSON API ", Vec::new());
    let renamed = session.rename_header_set(&at(1, "Other"), "JSON API", &answers, &Actor::User);
    let blank = session.rename_header_set(&at(1, "Other"), "", &answers, &Actor::User);
    let absent = session.delete_header_set(&at(0, "Nothing"), &answers, &Actor::User);

    assert_eq!(empty, Err(SessionError::HeaderSetNameEmpty));
    assert_eq!(taken, Err(SessionError::HeaderSetNameTaken));
    assert_eq!(renamed, Err(SessionError::HeaderSetNameTaken));
    assert_eq!(blank, Err(SessionError::HeaderSetNameEmpty));
    assert_eq!(absent, Err(SessionError::NoSuchHeaderSet));
    assert_eq!(saved_sets(&lab), [json_set(), set_of("Other", Vec::new())]);
}

#[test]
fn a_set_is_renamed_and_deleted() {
    let lab = lab_with(vec![json_set(), set_of("Other", Vec::new())]);
    let session = lab.open();
    let answers = Answers::default();

    let renamed = session.rename_header_set(&at(0, "JSON API"), " API ", &answers, &Actor::User);

    assert!(is_saved(&renamed), "{renamed:?}");
    assert_eq!(saved_sets(&lab)[0].name, "API");

    let deleted = session.delete_header_set(&at(0, "API"), &answers, &Actor::User);

    assert!(is_saved(&deleted), "{deleted:?}");
    assert_eq!(saved_sets(&lab), [set_of("Other", Vec::new())]);
}

#[test]
fn a_set_is_found_by_its_place_and_name_together() {
    let second = set_of("JSON API", vec![header("X-Second", "2")]);
    let lab = lab_with(vec![json_set(), second.clone()]);
    let session = lab.open();
    let answers = Answers::default();

    let moved = session.delete_header_set(&at(1, "Other"), &answers, &Actor::User);
    let past = session.delete_header_set(&at(2, "JSON API"), &answers, &Actor::User);
    let deleted = session.delete_header_set(&at(1, "JSON API"), &answers, &Actor::User);

    assert_eq!(moved, Err(SessionError::NoSuchHeaderSet));
    assert_eq!(past, Err(SessionError::NoSuchHeaderSet));
    assert!(is_saved(&deleted), "{deleted:?}");
    assert_eq!(saved_sets(&lab), [json_set()]);
}

#[test]
fn replacing_rows_keeps_what_pirap_does_not_know() {
    let mut old = header("Accept", "text/plain");
    old.extra.insert("of_the_header".into(), 1.into());
    let mut set = set_of("JSON API", vec![old]);
    set.extra.insert("of_the_set".into(), 2.into());
    let mut before = Workspace {
        header_sets: vec![set],
        ..Workspace::default()
    };
    before.extra.insert("of_the_workspace".into(), 3.into());
    let lab = Lab::new([(DocPath::workspace(), Document::Workspace(before))]);
    let session = lab.open();

    let outcome = session.replace_header_set(
        &at(0, "JSON API"),
        vec![header("Accept", "application/json")],
        &Answers::default(),
        &Actor::User,
    );

    assert!(is_saved(&outcome), "{outcome:?}");
    let (Document::Workspace(after), _) = lab.on_disk(&DocPath::workspace()).unwrap() else {
        panic!("workspace.yaml holds the workspace");
    };
    assert_eq!(after.extra["of_the_workspace"], 3);
    assert_eq!(after.header_sets[0].extra["of_the_set"], 2);
    assert_eq!(after.header_sets[0].headers[0].value, "application/json");
    assert_eq!(after.header_sets[0].headers[0].extra["of_the_header"], 1);
}

#[test]
fn a_value_that_looks_like_a_credential_is_asked_about_and_can_move_to_a_secret() {
    let lab = lab_with(Vec::new());
    let session = lab.open();
    let headers = vec![header("Authorization", CREDENTIAL)];

    let asked = save(&session, "Admin", headers.clone());

    let Ok(SaveOutcome::NeedsAnswer(findings)) = asked else {
        panic!("the guard asks first: {asked:?}");
    };
    assert!(saved_sets(&lab).is_empty());

    let answers = Answers::the_same_for(&findings, Answer::KeepSecret);
    let outcome = session.save_header_set("Admin", headers, &answers, &Actor::User);

    assert!(is_saved(&outcome), "{outcome:?}");
    let value = &saved_sets(&lab)[0].headers[0].value;
    assert!(
        value.contains("{{") && !value.contains("made-up"),
        "{value}"
    );
    assert!(!lab.history_text().contains("made-up"));
}

#[test]
fn a_value_already_in_the_file_is_not_asked_about_again() {
    let admin = set_of("Admin", vec![header("Authorization", CREDENTIAL)]);
    let lab = lab_with(vec![admin.clone()]);
    let session = lab.open();

    let outcome = save(&session, "JSON API", json_set().headers);

    assert!(is_saved(&outcome), "{outcome:?}");
    assert_eq!(saved_sets(&lab), [admin, json_set()]);
}

#[test]
fn a_file_changed_on_disk_is_not_written_over() {
    let lab = lab_with(Vec::new());
    let session = lab.open();
    let theirs = workspace(vec![set_of("Theirs", Vec::new())]);
    lab.workspace
        .documents
        .edit_outside(DocPath::workspace(), theirs);

    let outcome = save(&session, "Mine", Vec::new());

    assert_eq!(outcome, Ok(SaveOutcome::Conflict));
    assert_eq!(saved_sets(&lab), [set_of("Theirs", Vec::new())]);
}

#[test]
fn a_folder_without_workspace_yaml_gets_one_with_its_first_set() {
    let lab = Lab::new([(DocPath::globals(), Document::Globals(Globals::default()))]);
    let session = lab.open();

    let outcome = save(&session, "JSON API", json_set().headers);

    assert!(is_saved(&outcome), "{outcome:?}");
    assert_eq!(saved_sets(&lab), [json_set()]);
}

#[test]
fn a_change_pressed_on_another_branch_leaves_the_sets_alone() {
    let lab = lab_with(vec![json_set()]);
    let session = lab.open();
    let pressed_on = session.current_branch();
    lab.switch_git_to("feature");
    let (answers, actor) = (Answers::default(), Actor::User);
    let changed = session.pressed_on(&pressed_on, |session| {
        [
            save(session, "Second", vec![header("Accept", "text/plain")]),
            session.rename_header_set(&at(0, "JSON API"), "Other", &answers, &actor),
            session.delete_header_set(&at(0, "JSON API"), &answers, &actor),
        ]
    });
    for refused in changed {
        assert_eq!(refused, Err(SessionError::BranchMoved));
    }
    assert_eq!(saved_sets(&lab), [json_set()]);
}
