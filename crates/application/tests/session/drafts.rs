use pirap_application::ports::StoreError;
use pirap_application::save_guard::{Answer, Answers};
use pirap_application::session::{Conflict, Notice, SaveOutcome, SessionError, WorkspaceSession};
use pirap_application::{EditError, VariableEdit};
use pirap_domain::env_file::{ExportFormat, SecretsInExport};
use pirap_domain::{
    Actor, AuthData, DocPath, Document, Environment, Event, Group, Scripts, SecretValue, TabMenu,
    Variable,
};

use crate::lab::{Lab, dev, environment, name, pairs, set, shown, slot, staging};

#[test]
fn an_edit_is_a_draft_until_it_is_undone() {
    let lab = Lab::new([(dev(), environment(&[("base_url", "a")]))]);
    let session = lab.open();
    session.edit_variable(&dev(), set("base_url", "b")).unwrap();
    session.flush().unwrap();
    assert_eq!(shown(&session, &dev()), pairs(&[("base_url", "b")]));
    let draft = session.document(&dev()).unwrap().summary.draft.unwrap();
    assert_eq!((draft.changes, draft.conflict), (1, None));
    assert_eq!(
        lab.on_disk(&dev()).unwrap().0,
        environment(&[("base_url", "a")])
    );
    assert!(lab.draft_on_disk("main", &dev()).is_some());

    session.edit_variable(&dev(), set("base_url", "a")).unwrap();
    session.flush().unwrap();
    assert_eq!(session.document(&dev()).unwrap().summary.draft, None);
    assert!(lab.draft_on_disk("main", &dev()).is_none());
}

#[test]
fn a_draft_and_the_tabs_are_there_after_a_restart() {
    let lab = Lab::new([
        (dev(), environment(&[("base_url", "a"), ("plain", "p")])),
        (staging(), environment(&[])),
    ]);
    lab.put_secret(&dev(), "plain", "unused");
    let session = lab.open();
    session.open_tab(TabMenu::Environment, &dev());
    session.open_tab(TabMenu::Environment, &staging());
    for edit in [
        VariableEdit::Add {
            name: name("stripe_key"),
            value: SecretValue::new("typed-key"),
        },
        set("base_url", "Bearer demo-55"),
        VariableEdit::LabelSecret(name("plain")),
        set("plain", "labelled-value"),
    ] {
        session.edit_variable(&dev(), edit).unwrap();
    }
    session.flush().unwrap();
    let before = session.document(&dev()).unwrap();
    let (text, secrets) = lab.draft_on_disk("main", &dev()).unwrap();
    assert!(!format!("{before:?}").contains("typed-key"));
    for typed in ["typed-key", "demo-55", "labelled-value"] {
        assert!(!text.contains(typed), "{text}");
        assert!(secrets.values().any(|value| value.expose().contains(typed)));
    }
    drop(session);

    let session = lab.open();
    let after = session.document(&dev()).unwrap();
    assert_eq!(after, before);
    assert_eq!(
        shown(&session, &dev()),
        pairs(&[
            ("base_url", "Bearer demo-55"),
            ("plain", "***"),
            ("stripe_key", "typed-key"),
        ])
    );
    let secret = session.reveal_secret(&dev(), &name("plain")).unwrap();
    assert_eq!(secret.expose(), "labelled-value");
    let tabs = &session.overview().tabs[&TabMenu::Environment];
    assert_eq!(tabs.tabs, [dev(), staging()]);
    assert_eq!(tabs.active, Some(staging()));
}

#[test]
fn a_secret_that_lost_its_label_stays_out_of_the_draft_file() {
    let mut document = environment(&[("dull", "")]);
    document.variables_mut().unwrap()[0].value = pirap_domain::VariableValue::Secret;
    let lab = Lab::new([(dev(), document)]);
    lab.put_secret(&dev(), "dull", "was-hidden");
    let session = lab.open();
    session
        .edit_variable(&dev(), VariableEdit::RemoveSecretLabel(name("dull")))
        .unwrap();
    session.flush().unwrap();
    assert_eq!(shown(&session, &dev()), pairs(&[("dull", "was-hidden")]));
    let (text, _) = lab.draft_on_disk("main", &dev()).unwrap();
    assert!(!text.contains("was-hidden"), "{text}");
}

#[test]
fn a_file_without_a_draft_loads_again_and_one_with_a_draft_waits_for_an_answer() {
    let lab = Lab::new([
        (dev(), environment(&[("a", "1")])),
        (staging(), environment(&[("a", "1")])),
    ]);
    let session = lab.open();
    session.edit_variable(&dev(), set("a", "mine")).unwrap();
    session.flush().unwrap();
    lab.take_notices();
    lab.edit_outside(&dev(), environment(&[("a", "theirs")]));
    lab.edit_outside(&staging(), environment(&[("a", "2")]));
    let notices = lab.take_notices();
    assert!(notices.contains(&Notice::DraftConflicts(dev())));
    assert!(!notices.contains(&Notice::DraftConflicts(staging())));
    assert_eq!(shown(&session, &staging()), pairs(&[("a", "2")]));
    assert_eq!(shown(&session, &dev()), pairs(&[("a", "mine")]));
    let conflict = |path: &pirap_domain::DocPath| {
        let draft = session.document(path).unwrap().summary.draft;
        draft.and_then(|draft| draft.conflict)
    };
    assert_eq!(conflict(&dev()), Some(Conflict::ChangedElsewhere));
    let differences = session.draft_differences(&dev());
    let texts = (&differences[0].from, &differences[0].to);
    assert_eq!(texts.0.as_ref().unwrap().as_str(), "theirs");
    assert_eq!(texts.1.as_ref().unwrap().as_str(), "mine");

    session.keep_mine(&dev());
    assert_eq!(conflict(&dev()), None);
    assert_eq!(
        lab.on_disk(&dev()).unwrap().0,
        environment(&[("a", "theirs")])
    );

    session.discard_draft(&dev(), &Actor::User).unwrap();
    assert_eq!(shown(&session, &dev()), pairs(&[("a", "theirs")]));
    assert!(lab.draft_on_disk("main", &dev()).is_none());
    let discarded = Event::DraftDiscarded { document: dev() };
    assert_eq!(lab.events().pop(), Some((Actor::User, discarded)));
}

#[test]
fn a_deleted_file_keeps_its_draft_and_closes_other_tabs() {
    let lab = Lab::new([
        (dev(), environment(&[("a", "1")])),
        (staging(), environment(&[])),
    ]);
    let session = lab.open();
    session.open_tab(TabMenu::Environment, &dev());
    session.open_tab(TabMenu::Environment, &staging());
    session.edit_variable(&dev(), set("a", "mine")).unwrap();
    for path in [dev(), staging()] {
        lab.workspace.documents.delete_outside(&path);
    }
    session.refresh();
    let view = session.document(&dev()).unwrap();
    let conflict = view.summary.draft.unwrap().conflict;
    assert_eq!(conflict, Some(Conflict::DeletedElsewhere));
    assert_eq!(session.document(&staging()), None);
    let tabs = &session.overview().tabs[&TabMenu::Environment];
    assert_eq!((&tabs.tabs[..], &tabs.active), (&[dev()][..], &Some(dev())));
}

#[test]
fn an_edit_that_cannot_be_made_leaves_no_draft() {
    let lab = Lab::new([(dev(), environment(&[("a", "1"), ("b", "2")]))]);
    let session = lab.open();
    let rename = |to: &str| VariableEdit::Rename {
        from: name("a"),
        to: name(to),
    };
    let taken = session.edit_variable(&dev(), rename("b"));
    assert_eq!(taken, Err(EditError::NameTaken(name("b")).into()));
    let missing = session.edit_variable(&dev(), set("c", "3"));
    assert_eq!(missing, Err(EditError::NoSuchVariable(name("c")).into()));
    assert_eq!(session.document(&dev()).unwrap().summary.draft, None);
    session.edit_variable(&dev(), rename("c")).unwrap();
    assert_eq!(shown(&session, &dev()), pairs(&[("c", "1"), ("b", "2")]));
}

#[test]
fn a_draft_waits_in_memory_while_the_disk_is_full() {
    let lab = Lab::new([(dev(), environment(&[("a", "1")]))]);
    let session = lab.open();
    session.edit_variable(&dev(), set("a", "2")).unwrap();
    lab.workspace.documents.fail_next(StoreError::DiskFull);
    assert_eq!(session.flush(), Err(StoreError::DiskFull.into()));
    assert!(lab.draft_on_disk("main", &dev()).is_none());
    session.flush().unwrap();
    assert!(lab.draft_on_disk("main", &dev()).is_some());
    lab.workspace.documents.fail_next(StoreError::DiskFull);
    assert_eq!(session.flush(), Ok(()), "nothing waits");
}

#[test]
fn a_draft_that_was_undone_and_made_again_is_kept() {
    let lab = Lab::new([(dev(), environment(&[("a", "1")]))]);
    let session = lab.open();
    session.edit_variable(&dev(), set("a", "2")).unwrap();
    session.flush().unwrap();
    session.edit_variable(&dev(), set("a", "1")).unwrap();
    session.edit_variable(&dev(), set("a", "3")).unwrap();
    lab.workspace.documents.fail_next(StoreError::DiskFull);
    assert!(session.flush().is_err());
    session.flush().unwrap();
    let (text, _) = lab.draft_on_disk("main", &dev()).unwrap();
    assert!(text.contains(r#""value":"3""#), "{text}");
}

#[test]
fn a_script_value_is_shown_first_and_can_be_kept() {
    let lab = Lab::new([(dev(), environment(&[("order_id", "1"), ("off", "1")]))]);
    lab.put_local(&dev(), "order_id", "1042");
    lab.put_local(&dev(), "extra", "9");
    lab.put_secret(&dev(), "of_another_branch", "t0k");
    let session = lab.open();
    assert_eq!(
        shown(&session, &dev()),
        pairs(&[
            ("order_id", "script:1042"),
            ("off", "1"),
            ("extra", "script:9"),
        ])
    );
    for variable in ["order_id", "extra"] {
        let keep = VariableEdit::KeepScriptValue(name(variable));
        session.edit_variable(&dev(), keep).unwrap();
    }
    assert_eq!(
        shown(&session, &dev()),
        pairs(&[("order_id", "1042"), ("off", "1"), ("extra", "9"),])
    );
    let saved = session.save(&dev(), &Default::default(), &Actor::User);
    assert!(matches!(
        saved,
        Ok(pirap_application::session::SaveOutcome::Saved { .. })
    ));
    let (document, secrets) = lab.on_disk(&dev()).unwrap();
    assert_eq!(document.variables().len(), 3);
    assert_eq!(secrets[&slot("of_another_branch")].expose(), "t0k");
    use pirap_application::ports::DocumentStore;
    assert!(
        lab.workspace
            .documents
            .load(&dev())
            .unwrap()
            .locals
            .is_empty()
    );
}

#[test]
fn a_script_value_can_be_forgotten() {
    let lab = Lab::new([(dev(), environment(&[]))]);
    lab.put_local(&dev(), "order_id", "1042");
    let session = lab.open();
    let forget = |variable| {
        let name = name(variable);
        session.forget_script_value(&dev(), &name, &Actor::User)
    };
    forget("order_id").unwrap();
    assert!(shown(&session, &dev()).is_empty());
    let again = forget("order_id");
    assert_eq!(again, Err(SessionError::NoValue(name("order_id"))));
}

#[test]
fn the_calls_for_the_screen_never_touch_the_disk() {
    let lab = Lab::new([(dev(), environment(&[("a", "1")]))]);
    let session = lab.open();
    lab.workspace.documents.fail_next(StoreError::DiskFull);
    lab.workspace.history.set_disk_full(true);
    session.open_tab(TabMenu::Environment, &dev());
    session.edit_variable(&dev(), set("a", "2")).unwrap();
    session.edit_document(&dev(), |_| {}).unwrap();
    session.keep_mine(&dev());
    session.overview();
    session.document(&dev()).unwrap();
    session.draft_differences(&dev());
    session
        .preview_export(&dev(), ExportFormat::Json, SecretsInExport::LeaveEmpty)
        .unwrap();
    session.close_tab(TabMenu::Environment, &dev());
    assert_eq!(session.flush(), Err(StoreError::DiskFull.into()));
}

#[test]
fn a_removed_label_waits_for_the_save_while_other_files_change() {
    let mut document = environment(&[("dull", "")]);
    document.variables_mut().unwrap()[0].value = pirap_domain::VariableValue::Secret;
    let lab = Lab::new([(dev(), document), (staging(), environment(&[("a", "1")]))]);
    lab.put_secret(&dev(), "dull", "was-hidden");
    let session = lab.open();
    session
        .edit_variable(&dev(), VariableEdit::RemoveSecretLabel(name("dull")))
        .unwrap();
    lab.edit_outside(&staging(), environment(&[("a", "2")]));
    assert_eq!(shown(&session, &dev()), pairs(&[("dull", "was-hidden")]));
}

const TOKEN: &str = "sk_test_abcdefghij0123456789";

fn collection() -> DocPath {
    "collections/orders/collection.yaml".parse().unwrap()
}

fn secret_everywhere() -> Document {
    let text = |place: &str| format!("{place} with {TOKEN} inside");
    let list = serde_json::json!([{ "key": "token", "value": TOKEN }]);
    let mut variable = Variable::plain(name("a"), "1");
    variable.description = text("a description");
    Document::Collection(Group {
        name: text("a name"),
        auth: Some(AuthData(
            [
                ("type".to_owned(), "custom".into()),
                ("more".to_owned(), list),
            ]
            .into(),
        )),
        scripts: Scripts {
            before_request: format!("line one\n{}\nline three", text("a script")),
            ..Scripts::default()
        },
        variables: vec![variable],
        order: vec!["first".to_owned(), text("an order")],
        extra: [
            ("docs".to_owned(), text("docs").into()),
            ("odd\n~key/".to_owned(), text("odd").into()),
        ]
        .into(),
    })
}

fn document_of(session: &WorkspaceSession, path: &DocPath) -> Document {
    let mut found = None;
    session
        .edit_document(path, |document| found = Some(document.clone()))
        .unwrap();
    found.unwrap()
}

#[test]
fn typing_again_after_an_undo_during_a_write_is_kept() {
    let lab = Lab::new([(dev(), environment(&[("a", "1")]))]);
    let session = lab.open();
    session.edit_variable(&dev(), set("a", "2")).unwrap();
    let typing = session.clone();
    lab.workspace.documents.before_next_write(move || {
        typing.edit_variable(&dev(), set("a", "1")).unwrap();
        typing.edit_variable(&dev(), set("a", "3")).unwrap();
    });
    session.flush().unwrap();
    session.close().unwrap();
    lab.switch_git_to("feature");
    lab.switch_git_to("main");
    assert_eq!(shown(&session, &dev()), pairs(&[("a", "3")]));
}
