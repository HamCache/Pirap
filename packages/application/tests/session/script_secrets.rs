use pirap_application::ports::{DocumentStore, SecretChanges};
use pirap_application::save_guard::Answers;
use pirap_application::session::{SaveOutcome, WorkspaceSession};
use pirap_application::{RowValue, VariableEdit};
use pirap_domain::{Actor, Event, SecretMap, SecretSlot, SecretValue, Variable};

use crate::lab::{Lab, dev, environment, name, pairs, set, shown, staging};

const TOKEN: &str = "blue-horse-7";

fn by_a_script(variable: &str) -> SecretSlot {
    SecretSlot::set_by_a_script(&name(variable))
}

fn put(lab: &Lab, variable: &str, value: &str) {
    let changes = SecretChanges {
        set: SecretMap::from([(by_a_script(variable), SecretValue::new(value))]),
        ..SecretChanges::default()
    };
    let documents = &lab.workspace.documents;
    documents.change_secrets(&dev(), changes).unwrap();
}

fn save(session: &WorkspaceSession) {
    let saved = session.save(&dev(), &Answers::default(), &Actor::User);
    assert!(matches!(saved, Ok(SaveOutcome::Saved { .. })), "{saved:?}");
}

fn secrets(lab: &Lab) -> Vec<(String, String)> {
    let secrets = lab.on_disk(&dev()).unwrap().1;
    secrets
        .iter()
        .map(|(slot, value)| (slot.to_string(), value.expose().to_owned()))
        .collect()
}

#[test]
fn a_secret_that_a_script_set_is_shown_as_a_secret_and_comes_out_only_when_asked() {
    let lab = Lab::new([(
        dev(),
        environment(&[("session", "from-the-file"), ("a", "1")]),
    )]);
    put(&lab, "session", TOKEN);
    put(&lab, "login", "green-owl-9");
    let session = lab.open();
    let rows = pairs(&[("session", "***"), ("a", "1"), ("login", "***")]);
    assert_eq!(shown(&session, &dev()), rows);
    let view = session.document(&dev()).unwrap();
    assert!(view.rows[0].is_from_script && view.rows[2].is_from_script);
    let printed = format!("{:?}", view.rows);
    assert!(!printed.contains("blue-horse"), "{printed}");
    let revealed = |variable: &str| session.reveal_secret(&dev(), &name(variable)).unwrap();
    assert_eq!(revealed("session").expose(), TOKEN);
    assert_eq!(revealed("login").expose(), "green-owl-9");
}

#[test]
fn only_a_save_to_the_environment_labels_the_variable_and_the_value_stays_out_of_the_yaml() {
    let lab = Lab::new([(dev(), environment(&[("session", "from-the-file")]))]);
    put(&lab, "session", TOKEN);
    put(&lab, "login", "green-owl-9");
    let session = lab.open();
    session
        .edit_variable(&dev(), set("session", "from-the-file"))
        .unwrap();
    let keep = |variable: &str| {
        let edit = VariableEdit::KeepScriptValue(name(variable));
        session.edit_variable(&dev(), edit).unwrap();
    };
    keep("session");
    keep("login");
    save(&session);
    let (document, _) = lab.on_disk(&dev()).unwrap();
    assert!(document.variables().iter().all(Variable::is_secret));
    assert_eq!(
        secrets(&lab),
        pairs(&[
            ("variables/login", "green-owl-9"),
            ("variables/session", TOKEN)
        ])
    );
    let history = lab.history_text();
    assert!(!history.contains("blue-horse") && !history.contains("green-owl"));
}

#[test]
fn a_value_typed_over_a_secret_of_a_script_removes_it_with_the_save() {
    let lab = Lab::new([(dev(), environment(&[("session", "a")]))]);
    put(&lab, "session", TOKEN);
    let session = lab.open();
    session
        .edit_variable(&dev(), set("session", "typed"))
        .unwrap();
    assert_eq!(shown(&session, &dev()), pairs(&[("session", "typed")]));
    save(&session);
    assert_eq!(shown(&session, &dev()), pairs(&[("session", "typed")]));
    assert_eq!(secrets(&lab), []);
}

#[test]
fn a_copy_of_a_secret_of_a_script_does_not_reach_the_yaml_unasked() {
    let lab = Lab::new([(dev(), environment(&[("note", "")]))]);
    put(&lab, "session", TOKEN);
    let session = lab.open();
    let copy = format!("it is {TOKEN}");
    session.edit_variable(&dev(), set("note", &copy)).unwrap();
    let saved = session.save(&dev(), &Answers::default(), &Actor::User);
    let Ok(SaveOutcome::NeedsAnswer(findings)) = saved else {
        panic!("{saved:?}");
    };
    let holder = findings[0].copy_of.clone().unwrap();
    assert_eq!((holder.document, holder.variable), (dev(), name("session")));
}

#[test]
fn a_secret_of_a_script_can_be_forgotten_and_never_shows_in_history() {
    let lab = Lab::new([(dev(), environment(&[])), (staging(), environment(&[]))]);
    put(&lab, "session", TOKEN);
    let session = lab.open();
    session
        .switch_environment(Some(&dev()), &Actor::User)
        .unwrap();
    session
        .forget_script_value(&dev(), &name("session"), &Actor::User)
        .unwrap();
    assert_eq!(secrets(&lab), []);
    assert_eq!(shown(&session, &dev()), []);
    assert!(!lab.history_text().contains("blue-horse"));
    let switched = lab.events().into_iter().find_map(|(_, event)| match event {
        Event::EnvironmentSwitched { differences, .. } => Some(differences),
        _ => None,
    });
    let differences = switched.unwrap();
    assert_eq!(differences[0].field.as_str(), "session");
    assert_eq!(differences[0].to.as_ref().unwrap().as_str(), "***");
}

#[test]
fn a_row_of_a_script_secret_is_told_from_one_that_is_missing() {
    let lab = Lab::new([(dev(), environment(&[]))]);
    put(&lab, "session", TOKEN);
    let view = lab.open().document(&dev()).unwrap();
    let is_there = RowValue::Secret {
        is_on_this_computer: true,
    };
    assert!(view.rows[0].value == is_there && !view.rows[0].is_in_the_file);
}
