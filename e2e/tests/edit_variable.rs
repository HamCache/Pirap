mod support;

use std::collections::BTreeMap;
use std::fs::{self, Permissions};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use pirap_application::ports::StoreError;
use pirap_application::save_guard::Answer;
use pirap_application::session::{
    CardSlot, SessionError, ShownValue, VariableSaved, VariableUndo, VariableUndone, WhyAsk,
    WorkspaceSession,
};
use pirap_domain::{Actor, DocPath, SecretValue, VarName};

use support::{
    TestFolder, assert_index_is_clean, assert_only_in_secret_files, commit_all, environment,
    files_that_hold, git, hashes_below, name, open, save_now, set, start, write,
};

const PIN: &str = "4711-made-up";
const COLLECTION: &str = "pirap/collections/orders/collection.yaml";
const DEV: &str = "pirap/environments/dev.yaml";

fn shop(root: &Path) {
    git(root, &["init", "-q", "-b", "main"]);
    write(
        root,
        COLLECTION,
        "# ours\npirap: 1\nname: Orders\nvariables: [{name: base_url, value: http://vars.test}]\n",
    );
    write(
        root,
        DEV,
        "pirap: 1\nvariables:\n  - name: base_url\n    value: 'http://dev.test'\n  - name: other\n    value: o\n",
    );
    write(
        root,
        "pirap/environments/dev.local",
        "pirap: 1\nvalues: {base_url: 'http://script.test'}\n",
    );
    write(
        root,
        "pirap/environments/staging.yaml",
        "pirap: 1\nvariables: [{name: refund_pin, secret: true}]\n",
    );
}

fn on_dev(app_folder: &Path, root: &Path) -> Arc<WorkspaceSession> {
    let session = open(&start(app_folder), root);
    session
        .switch_environment(Some(&environment("dev")), &Actor::User)
        .expect("dev is there");
    session
}

fn slots(session: &WorkspaceSession, variable: &VarName) -> [CardSlot; 2] {
    let request: DocPath = "collections/orders/create.yaml".parse().expect("a path");
    let card = session.variable_card(&request, variable, &BTreeMap::new());
    [card.collection.expect("the Collection"), card.environment]
}

fn save_in(
    session: &WorkspaceSession,
    slot: &CardSlot,
    variable: &VarName,
    value: &str,
    answer: Option<Answer>,
) -> Result<VariableSaved, SessionError> {
    let value = SecretValue::new(value);
    session.save_variable(&slot.place, variable, &value, answer, &Actor::User)
}

fn saved(outcome: Result<VariableSaved, SessionError>) -> VariableUndo {
    match outcome {
        Ok(VariableSaved::Saved(undo)) => undo,
        other => panic!("it is not saved: {other:?}"),
    }
}

fn documents(root: &Path) -> BTreeMap<PathBuf, pirap_domain::ContentHash> {
    let mut files = hashes_below(&root.join("pirap/environments"));
    files.extend(hashes_below(&root.join("pirap/collections")));
    let private = ["globals.yaml", "globals.secret", "globals.local"];
    let private = private.map(|file| root.join("pirap").join(file));
    let there = private.into_iter().filter(|file| file.exists());
    files.extend(there.map(|file| {
        let bytes = fs::read(&file).expect("a file of the test is readable");
        (file, pirap_domain::ContentHash::of(&bytes))
    }));
    files
}

#[test]
fn one_variable_is_saved_and_undone_byte_for_byte() {
    let (app_folder, folder) = (TestFolder::new("app"), TestFolder::new("one-variable"));
    let root = folder.path();
    shop(root);
    let session = on_dev(app_folder.path(), root);
    let before = documents(root);
    let mut undoing = Vec::new();
    for (variable, place, value) in [
        ("base_url", 0, "http://new.test"),
        ("base_url", 1, "http://new.test"),
        ("coupon", 0, "SUMMER"),
        ("refund_pin", 0, PIN),
        ("refund_pin", 1, PIN),
    ] {
        let variable = name(variable);
        let slot = &slots(&session, &variable)[place];
        undoing.push(saved(save_in(&session, slot, &variable, value, None)));
    }
    session
        .switch_environment(None, &Actor::User)
        .expect("no Environment");
    let slot = &slots(&session, &name("refund_pin"))[1];
    undoing.push(saved(save_in(
        &session,
        slot,
        &name("refund_pin"),
        PIN,
        None,
    )));

    assert_only_in_secret_files(root, PIN);
    let holders = files_that_hold(&root.join("pirap"), PIN);
    assert_eq!(holders.len(), 3, "{holders:?}");
    git(root, &["add", "-A"]);
    assert_index_is_clean(root, &[PIN]);
    assert!(!root.join("pirap/environments/dev.local").exists());

    let reopened = on_dev(app_folder.path(), root);
    for slot in slots(&reopened, &name("base_url")) {
        assert_eq!(
            slot.value,
            Some(ShownValue::Plain("http://new.test".to_owned()))
        );
    }
    drop(reopened);

    for undo in undoing.iter().rev() {
        let undone = session.undo_variable(undo, &Actor::User);
        assert_eq!(undone, Ok(VariableUndone::Undone));
    }
    assert_eq!(documents(root), before);
    assert_only_in_secret_files(root, PIN);
}

#[test]
fn a_draft_and_another_window_keep_their_work() {
    let (app_folder, folder) = (TestFolder::new("app"), TestFolder::new("two-windows"));
    let root = folder.path();
    shop(root);
    let one = on_dev(app_folder.path(), root);
    let two = on_dev(app_folder.path(), root);
    set(&one, &environment("dev"), "other", "drafted");
    one.flush().expect("the draft is written");
    let base_url = name("base_url");
    let [vars, dev] = slots(&two, &base_url);
    let _undo = saved(save_in(
        &one,
        &slots(&one, &base_url)[1],
        &base_url,
        "one",
        None,
    ));
    let stale = save_in(&two, &dev, &base_url, "two", None);
    assert_eq!(stale, Ok(VariableSaved::ChangedElsewhere));
    let _undo = saved(save_in(&two, &vars, &base_url, "two", None));

    let yaml = || fs::read_to_string(root.join(DEV)).expect("the file is there");
    assert!(yaml().contains("value: one") && !yaml().contains("drafted"));
    save_now(&one, &environment("dev"));
    assert!(yaml().contains("value: one") && yaml().contains("drafted"));
}

#[test]
fn nothing_is_written_to_a_read_only_file_or_on_another_branch() {
    let (app_folder, folder) = (TestFolder::new("app"), TestFolder::new("refused"));
    let root = folder.path();
    shop(root);
    let session = on_dev(app_folder.path(), root);
    commit_all(root, "main");
    let pin = name("refund_pin");
    let slot = slots(&session, &pin)[1].clone();
    let before = documents(root);

    let file = root.join(DEV);
    let set_mode = |mode| fs::set_permissions(&file, Permissions::from_mode(mode));
    set_mode(0o444).expect("the mode changes");
    let refused = save_in(&session, &slot, &pin, PIN, None);
    let Err(SessionError::Store(StoreError::Permission(path))) = refused else {
        panic!("a read-only file is refused: {refused:?}");
    };
    assert_eq!(path, file);
    assert_eq!(documents(root), before);
    set_mode(0o644).expect("the mode changes");

    git(root, &["switch", "-q", "-c", "feature"]);
    let moved = save_in(&session, &slot, &pin, PIN, None);
    assert_eq!(moved, Err(SessionError::BranchMoved));
    assert_eq!(documents(root), before);
    assert!(files_that_hold(root, PIN).is_empty());
}

#[test]
fn a_value_that_looks_secret_waits_for_an_answer() {
    let (app_folder, folder) = (TestFolder::new("app"), TestFolder::new("asked"));
    let root = folder.path();
    shop(root);
    let session = on_dev(app_folder.path(), root);
    let before = documents(root);
    let base_url = name("base_url");
    let value = "http://ann:made-up-password@api.test";
    let save = |answer| {
        let slot = &slots(&session, &base_url)[1];
        save_in(&session, slot, &base_url, value, answer)
    };
    let asked = VariableSaved::NeedsAnswer(WhyAsk::LooksSecret { copy_of: None });
    assert_eq!(save(None), Ok(asked));
    assert_eq!(documents(root), before);
    let undo = saved(save(Some(Answer::KeepSecret)));
    assert_only_in_secret_files(root, "made-up-password");
    assert_eq!(
        session.undo_variable(&undo, &Actor::User),
        Ok(VariableUndone::Undone)
    );
    let undo = saved(save(Some(Answer::NotASecret)));
    assert_eq!(
        session.undo_variable(&undo, &Actor::User),
        Ok(VariableUndone::Undone)
    );
    let _undo = saved(save(None));
}
