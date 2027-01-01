use pirap_application::LimitChange;
use pirap_application::ports::{HistoryError, PruneReport, PruneRule};
use pirap_application::session::{HistoryWaiting, Notice};
use pirap_domain::history::Change;
use pirap_domain::{Actor, Event, HistoryLimits, HistoryMenu, RedactedText, Redactor};

use crate::lab::{DAY, Lab, dev, environment, name, query, set, staging};

fn text(value: &str) -> RedactedText {
    Redactor::default().redact(value)
}

#[test]
fn a_switch_of_environment_tells_what_changes_and_hides_secrets() {
    let lab = Lab::new([
        (
            dev(),
            environment(&[("url", "a"), ("api_key", "one"), ("same", "1")]),
        ),
        (
            staging(),
            environment(&[("url", "b"), ("api_key", "two"), ("same", "1")]),
        ),
    ]);
    lab.put_local(&staging(), "url", "local");
    let session = lab.open();
    for path in [dev(), staging()] {
        session
            .switch_environment(Some(&path), &Actor::User)
            .unwrap();
    }
    let change = |field: &str, from: &str, to: &str| Change {
        field: text(field),
        from: Some(text(from)),
        to: Some(text(to)),
    };
    assert_eq!(
        lab.events().pop().unwrap().1,
        Event::EnvironmentSwitched {
            from: Some(dev()),
            to: Some(staging()),
            differences: vec![change("api_key", "***", "***"), change("url", "a", "local")],
        }
    );
}

#[test]
fn an_old_entry_is_hidden_after_its_value_becomes_a_secret() {
    use pirap_application::VariableEdit;
    use pirap_application::save_guard::Answers;
    let lab = Lab::new([(dev(), environment(&[("dull", "first")]))]);
    let session = lab.open();
    let save = || {
        session
            .save(&dev(), &Answers::default(), &Actor::User)
            .unwrap()
    };
    session
        .edit_variable(&dev(), set("dull", "hunter2"))
        .unwrap();
    let _ = save();
    let read = || format!("{:?}", session.history(&query(), "").unwrap());
    assert!(read().contains("hunter2"));
    session
        .edit_variable(&dev(), VariableEdit::LabelSecret(name("dull")))
        .unwrap();
    let _ = save();
    assert!(!read().contains("hunter2"));
    assert!(read().contains("first"));
}

#[test]
fn a_secret_is_recorded_before_it_is_shown() {
    use pirap_application::session::SessionError;
    let mut document = environment(&[("pin", "")]);
    document.variables_mut().unwrap()[0].value = pirap_domain::VariableValue::Secret;
    let lab = Lab::new([(dev(), document)]);
    let session = lab.open();
    let missing = session.reveal_secret(&dev(), &name("pin"));
    assert_eq!(missing, Err(SessionError::NoValue(name("pin"))));
    assert!(lab.events().is_empty());
    lab.put_secret(&dev(), "pin", "hunter2");
    session.refresh();
    let value = session.reveal_secret(&dev(), &name("pin")).unwrap();
    assert_eq!(value.expose(), "hunter2");
    assert!(matches!(lab.events()[0].1, Event::SecretViewed { .. }));
    assert!(!lab.history_text().contains("hunter2"));
}

#[test]
fn a_full_disk_is_told_and_does_not_stop_the_work() {
    let lab = Lab::new([(dev(), environment(&[]))]);
    let session = lab.open();
    lab.workspace.history.set_disk_full(true);
    session
        .switch_environment(Some(&dev()), &Actor::User)
        .unwrap();
    let waiting = session.overview().history_waiting;
    assert!(matches!(waiting, Some(HistoryWaiting { entries: 1, .. })));
    assert!(
        lab.take_notices()
            .contains(&Notice::HistoryWaiting(waiting))
    );
    lab.workspace.history.set_disk_full(false);
    session.retry_history().unwrap();
    assert_eq!(session.overview().history_waiting, None);
    assert_eq!(lab.events().len(), 1);
}

#[test]
fn old_history_is_removed_at_open_and_once_a_day() {
    let lab = Lab::new([(dev(), environment(&[]))]);
    let session = lab.open();
    session
        .switch_environment(Some(&dev()), &Actor::User)
        .unwrap();
    let is_pruned = |lab: &Lab| {
        let mut events = lab.events().into_iter();
        events.any(|(actor, event)| {
            actor == Actor::Pirap && matches!(event, Event::HistoryPruned { .. })
        })
    };
    lab.clock.advance_millis(DAY / 2);
    session.do_regular_work().unwrap();
    lab.clock.advance_millis(90 * DAY);
    session.do_regular_work().unwrap();
    assert!(is_pruned(&lab));

    let lab = Lab::new([(dev(), environment(&[]))]);
    let session = lab.open();
    session
        .switch_environment(Some(&dev()), &Actor::User)
        .unwrap();
    drop(session);
    lab.clock.advance_millis(91 * DAY);
    lab.open();
    assert!(is_pruned(&lab));
}

#[test]
fn a_lower_limit_removes_nothing_before_a_yes() {
    let lab = Lab::new([(dev(), environment(&[]))]);
    let session = lab.open();
    session
        .switch_environment(Some(&dev()), &Actor::User)
        .unwrap();
    lab.clock.advance_millis(10 * DAY);
    let limits = HistoryLimits::checked(7, 500).unwrap();
    let change = |is_confirmed| {
        lab.app
            .change_history_limits(limits, Some(&session), is_confirmed)
            .unwrap()
    };
    let LimitChange::WouldRemove(PruneReport { removed: 1, .. }) = change(false) else {
        panic!("the user confirms first");
    };
    assert_eq!(lab.events().len(), 1);
    assert_eq!(
        lab.app.settings().current().history,
        HistoryLimits::default()
    );
    let LimitChange::Applied(PruneReport { removed: 1, .. }) = change(true) else {
        panic!("the user said yes");
    };
    assert_eq!(lab.app.settings().current().history, limits);
    let kinds: Vec<bool> = lab
        .events()
        .iter()
        .map(|(_, event)| matches!(event, Event::SettingChanged { .. }))
        .collect();
    assert_eq!(kinds, [true, false]);
    let counts = session.history_counts(&Default::default(), "").unwrap();
    assert_eq!(counts.of(HistoryMenu::Workspace), 2);
}

#[test]
fn history_is_removed_by_age_when_the_user_asks() {
    let lab = Lab::new([(dev(), environment(&[]))]);
    let session = lab.open();
    session
        .switch_environment(Some(&dev()), &Actor::User)
        .unwrap();
    lab.clock.advance_millis(8 * DAY);
    let week = PruneRule::OlderThan {
        days: 7.try_into().unwrap(),
    };
    let month = PruneRule::OlderThan {
        days: 30.try_into().unwrap(),
    };
    let removed = |rule| session.preview_removal(rule).unwrap().removed;
    assert_eq!([month, week, PruneRule::Everything].map(removed), [0, 1, 1]);
    assert_eq!(lab.events().len(), 1);
    assert_eq!(session.remove_history(week).unwrap().removed, 1);
    assert!(matches!(
        lab.events()[..],
        [(Actor::User, Event::HistoryPruned { removed: 1, .. })]
    ));
    assert_eq!(
        session
            .remove_history(PruneRule::Everything)
            .unwrap()
            .removed,
        1
    );
}

#[test]
fn a_variable_that_is_switched_off_has_no_value_in_a_switch_until_a_script_sets_it() {
    let mut off = environment(&[("url", "a"), ("unused", "b")]);
    for variable in off.variables_mut().unwrap() {
        variable.enabled = false;
    }
    let lab = Lab::new([(dev(), off)]);
    lab.put_local(&dev(), "url", "local");
    let session = lab.open();
    session
        .switch_environment(Some(&dev()), &Actor::User)
        .unwrap();
    let Event::EnvironmentSwitched { differences, .. } = lab.events().pop().unwrap().1 else {
        panic!("the switch is recorded");
    };
    let changed: Vec<_> = differences
        .iter()
        .map(|change| {
            (
                change.field.as_str(),
                change.to.as_ref().map(|to| to.as_str()),
            )
        })
        .collect();
    assert_eq!(changed, [("url", Some("local"))]);
}

#[test]
fn a_search_finds_what_is_shown_and_no_secret() {
    let lab = Lab::new([(dev(), environment(&[("url", "first"), ("pin", "one-9")]))]);
    let session = lab.open();
    session
        .switch_environment(Some(&dev()), &Actor::User)
        .unwrap();
    session
        .edit_variable(
            &dev(),
            pirap_application::VariableEdit::LabelSecret(name("pin")),
        )
        .unwrap();
    session.edit_variable(&dev(), set("url", "second")).unwrap();
    let _ = session
        .save(&dev(), &Default::default(), &Actor::User)
        .unwrap();
    let found = |text: &str| {
        let shown = session.history(&query(), text).unwrap().newest_first.len();
        let counts = session.history_counts(&Default::default(), text).unwrap();
        assert_eq!(counts.of(HistoryMenu::Workspace), shown, "{text}");
        shown
    };
    let texts = ["", "SECOND", "first", "pin", "one-9"];
    assert_eq!(texts.map(found), [3, 1, 2, 2, 0]);
}

#[test]
fn a_close_writes_what_waited() {
    let lab = Lab::new([(dev(), environment(&[("url", "a")]))]);
    let session = lab.open();
    lab.workspace.history.set_disk_full(true);
    session
        .switch_environment(Some(&dev()), &Actor::User)
        .unwrap();
    session.edit_variable(&dev(), set("url", "b")).unwrap();
    lab.workspace.history.set_disk_full(false);
    session.close().unwrap();
    assert_eq!(lab.events().len(), 1);
    assert!(lab.draft_on_disk("main", &dev()).is_some());
}

#[test]
fn a_known_secret_is_hidden_whole_when_a_part_of_it_looks_secret_too() {
    let mut document = environment(&[("db", ""), ("note", "x")]);
    document.variables_mut().unwrap()[0].value = pirap_domain::VariableValue::Secret;
    let lab = Lab::new([(dev(), document)]);
    let url = "https://bob:pw12345@db.internal/private-tenant-77";
    lab.put_secret(&dev(), "db", url);
    let session = lab.open();
    let typed = format!("see {url} and https://amy:pw98765@other");
    session.edit_variable(&dev(), set("note", &typed)).unwrap();
    session
        .switch_environment(Some(&dev()), &Actor::User)
        .unwrap();
    let history = lab.history_text();
    for hidden in ["bob", "pw12345", "private-tenant-77", "pw98765"] {
        assert!(!history.contains(hidden), "{hidden}: {history}");
    }
    assert!(history.contains("see ***") && history.contains("@other"));
}

#[test]
fn regular_work_goes_on_when_history_cannot_be_written() {
    let lab = Lab::new([(dev(), environment(&[("a", "1")]))]);
    let session = lab.open();
    session
        .switch_environment(Some(&dev()), &Actor::User)
        .unwrap();
    session.edit_variable(&dev(), set("a", "2")).unwrap();
    lab.clock.advance_millis(200 * DAY);
    let error = HistoryError::Permission("history".into());
    lab.workspace.history.refuse(Some(error.clone()));
    assert_eq!(session.do_regular_work(), Err(error.into()));
    assert!(lab.draft_on_disk("main", &dev()).is_some());
    let was_pruned = |(_, event): &(Actor, Event)| matches!(event, Event::HistoryPruned { .. });
    assert!(lab.events().iter().any(was_pruned));
}
