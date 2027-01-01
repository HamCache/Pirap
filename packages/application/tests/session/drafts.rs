use pirap_application::ports::{DocumentStore, StoreError};
use pirap_application::save_guard::{Answer, Answers};
use pirap_application::session::{Conflict, Notice, SaveOutcome, SessionError, WorkspaceSession};
use pirap_application::{EditError, VariableEdit};
use pirap_domain::env_file::{ExportFormat, SecretsInExport};
use pirap_domain::{
    Actor, AuthData, DocPath, Document, Environment, Event, Group, Scripts, SecretValue, TabMenu,
    Variable, VariableValue,
};

use crate::lab::{Lab, branch, dev, environment, name, pairs, set, shown, slot, staging};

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
    lab.put_local(&dev(), "off", "1");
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
fn a_text_with_a_secret_comes_back_to_every_place_it_was_typed() {
    let title = |title: &str| {
        Document::Environment(Environment {
            name: title.to_owned(),
            ..Environment::default()
        })
    };
    let lab = Lab::new([
        (collection(), Document::Collection(Group::default())),
        (dev(), title("dev")),
    ]);
    let session = lab.open();
    let odd_title = title(&format!("staging {TOKEN}"));
    let typed = [
        (collection(), secret_everywhere()),
        (dev(), odd_title.clone()),
    ];
    for (path, wanted) in &typed {
        session
            .edit_document(path, |document| *document = wanted.clone())
            .unwrap();
    }
    session.flush().unwrap();
    for path in [collection(), dev()] {
        let (text, _) = lab.draft_on_disk("main", &path).unwrap();
        assert!(!text.contains(TOKEN), "{text}");
    }
    lab.switch_git_to("feature");
    lab.switch_git_to("main");
    for (path, wanted) in &typed {
        assert_eq!(document_of(&session, path), *wanted, "after a switch");
    }
    drop(session);
    let session = lab.open();
    for (path, wanted) in &typed {
        assert_eq!(document_of(&session, path), *wanted, "after a restart");
    }
}

#[test]
fn a_number_that_is_a_secret_stays_out_of_the_draft_file() {
    let auth = |password: serde_json::Value| {
        let fields = [
            ("user".to_owned(), "bob".into()),
            ("password".to_owned(), password),
        ];
        Document::Collection(Group {
            auth: Some(AuthData(fields.into())),
            ..Group::default()
        })
    };
    let lab = Lab::new([(collection(), auth("".into()))]);
    let session = lab.open();
    session
        .edit_document(&collection(), |document| {
            *document = auth(83_710_462.into())
        })
        .unwrap();
    session.flush().unwrap();
    let (text, _) = lab.draft_on_disk("main", &collection()).unwrap();
    assert!(!text.contains("83710462"), "{text}");
    drop(session);
    let session = lab.open();
    assert_eq!(
        document_of(&session, &collection()),
        auth(83_710_462.into())
    );
    let outcome = session
        .save(&collection(), &Answers::default(), &Actor::User)
        .unwrap();
    assert!(
        matches!(outcome, SaveOutcome::NeedsAnswer(_)),
        "{outcome:?}"
    );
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

#[test]
fn a_secret_in_a_variable_name_is_only_in_the_secret_file_of_the_draft() {
    let lab = Lab::new([(dev(), environment(&[("hidden_name_1", "taken")]))]);
    let session = lab.open();
    let labelled = format!("{TOKEN}_two");
    for (variable, value) in [(TOKEN, "http://a"), (&labelled, "labelled-1")] {
        let edit = VariableEdit::Add {
            name: name(variable),
            value: SecretValue::new(value),
        };
        session.edit_variable(&dev(), edit).unwrap();
    }
    let label = VariableEdit::LabelSecret(name(&labelled));
    session.edit_variable(&dev(), label).unwrap();
    session.flush().unwrap();
    let (text, _) = lab.draft_on_disk("main", &dev()).unwrap();
    assert!(!text.contains(TOKEN), "{text}");
    drop(session);
    let session = lab.open();
    let all = [
        ("hidden_name_1", "taken"),
        (TOKEN, "http://a"),
        (&labelled, "***"),
    ];
    assert_eq!(shown(&session, &dev()), pairs(&all));

    let SaveOutcome::NeedsAnswer(findings) = session
        .save(&dev(), &Answers::default(), &Actor::User)
        .unwrap()
    else {
        panic!("the guard asks about the names");
    };
    let answers = Answers::the_same_for(&findings, Answer::SaveAsItIs);
    let saved = session.save(&dev(), &answers, &Actor::User).unwrap();
    assert!(matches!(saved, SaveOutcome::Saved { .. }));
    session.reveal_secret(&dev(), &name(&labelled)).unwrap();
    session.copy_secret(&dev(), &name(&labelled)).unwrap();
    let history = lab.history_text();
    assert!(history.contains("http://a") && !history.contains(TOKEN));
}

#[test]
fn a_text_that_lost_its_place_waits_until_the_draft_is_discarded() {
    let lab = Lab::new([(dev(), environment(&[("a", "1")]))]);
    let session = lab.open();
    let describe = VariableEdit::SetDescription {
        name: name("a"),
        description: TOKEN.to_owned(),
    };
    session.edit_variable(&dev(), describe).unwrap();
    session.flush().unwrap();
    drop(session);
    let documents = &lab.workspace.documents;
    let mut draft = documents
        .load_draft(&branch("main"), &dev())
        .unwrap()
        .unwrap();
    draft.draft.document.variables_mut().unwrap()[0].description = "by hand".to_owned();
    documents.save_draft(&draft.draft, &draft.secrets).unwrap();
    lab.take_notices();

    let texts = |session: &WorkspaceSession| {
        let texts = session.texts_without_a_place(&dev());
        texts
            .iter()
            .map(|text| text.expose().to_owned())
            .collect::<Vec<_>>()
    };
    let is_told = || {
        let told = Notice::DraftHasTextWithoutAPlace(dev());
        lab.take_notices().contains(&told)
    };
    let session = lab.open();
    assert!(is_told());
    assert_eq!(texts(&session), [TOKEN]);
    let rows = session.document(&dev()).unwrap().rows;
    assert_eq!(rows[0].description, "by hand");

    session.edit_variable(&dev(), set("a", "2")).unwrap();
    let saved = session
        .save(&dev(), &Answers::default(), &Actor::User)
        .unwrap();
    assert!(matches!(saved, SaveOutcome::Saved { .. }), "{saved:?}");
    session.edit_variable(&dev(), set("a", "3")).unwrap();
    session.edit_variable(&dev(), set("a", "2")).unwrap();
    session.flush().unwrap();
    drop(session);
    let session = lab.open();
    assert!(is_told());
    assert_eq!(texts(&session), [TOKEN]);
    assert_eq!(shown(&session, &dev()), pairs(&[("a", "2")]));
    let (text, _) = lab.draft_on_disk("main", &dev()).unwrap();
    assert!(!text.contains(TOKEN));

    session.discard_draft(&dev(), &Actor::User).unwrap();
    assert_eq!(texts(&session), [""; 0]);
    assert!(lab.draft_on_disk("main", &dev()).is_none());
}

#[test]
fn a_script_value_of_a_labelled_variable_stays_secret() {
    let mut document = environment(&[("pin", ""), ("note", "x")]);
    document.variables_mut().unwrap()[0].value = VariableValue::Secret;
    let lab = Lab::new([(dev(), document)]);
    lab.put_secret(&dev(), "pin", "in-the-file");
    lab.put_local(&dev(), "pin", "blue-horse-7");
    let session = lab.open();
    let rows = session.document(&dev()).unwrap().rows;
    assert!(rows[0].is_from_script && !rows[1].is_from_script);
    assert_eq!(shown(&session, &dev())[0], ("pin".into(), "***".into()));
    let revealed = session.reveal_secret(&dev(), &name("pin")).unwrap();
    assert_eq!(revealed.expose(), "blue-horse-7");

    session
        .edit_variable(&dev(), set("note", "my blue-horse-7"))
        .unwrap();
    let asked = session
        .save(&dev(), &Answers::default(), &Actor::User)
        .unwrap();
    assert!(matches!(asked, SaveOutcome::NeedsAnswer(_)), "{asked:?}");
    session
        .switch_environment(Some(&dev()), &Actor::User)
        .unwrap();
    session.flush().unwrap();
    let (text, _) = lab.draft_on_disk("main", &dev()).unwrap();
    session
        .forget_script_value(&dev(), &name("pin"), &Actor::User)
        .unwrap();
    for written in [text, lab.history_text()] {
        assert!(!written.contains("blue-horse-7"), "{written}");
    }
    let rows = session.document(&dev()).unwrap().rows;
    assert!(!rows[0].is_from_script);
    let revealed = session.reveal_secret(&dev(), &name("pin")).unwrap();
    assert_eq!(revealed.expose(), "in-the-file");
}

#[test]
fn a_label_in_a_file_or_a_draft_hides_the_script_value_everywhere() {
    let mut labelled = environment(&[("door", "")]);
    labelled.variables_mut().unwrap()[0].value = VariableValue::Secret;
    let lab = Lab::new([
        (dev(), environment(&[("pin", "1"), ("note", "x")])),
        (staging(), labelled),
    ]);
    lab.put_local(&staging(), "door", "green-owl-9");
    lab.put_local(&dev(), "pin", "blue-horse-7");
    let session = lab.open();
    let label = VariableEdit::LabelSecret(name("pin"));
    session.edit_variable(&dev(), label).unwrap();
    session
        .edit_variable(&dev(), set("note", "my blue-horse-7, green-owl-9"))
        .unwrap();
    session
        .switch_environment(Some(&dev()), &Actor::User)
        .unwrap();
    let history = lab.history_text();
    assert!(history.contains("my ***, ***"), "{history}");
}

#[test]
fn the_value_of_the_file_can_be_typed_over_a_script_value() {
    use pirap_application::ports::DocumentStore;
    for is_on_another_branch in [false, true] {
        let lab = Lab::new([(dev(), environment(&[("a", "one"), ("b", "two")]))]);
        lab.put_local(&dev(), "a", "from-script-9");
        lab.put_local(&dev(), "b", "from-script-8");
        if is_on_another_branch {
            lab.workspace.git.put_on_another_branch(dev());
        }
        let session = lab.open();
        session.edit_variable(&dev(), set("a", "one")).unwrap();
        let typed = pairs(&[("a", "one"), ("b", "script:from-script-8")]);
        assert_eq!(shown(&session, &dev()), typed);
        let summary = session.document(&dev()).unwrap().summary;
        assert!(summary.draft.is_some());
        session.close().unwrap();
        drop(session);

        let session = lab.open();
        assert_eq!(shown(&session, &dev()), typed);
        let saved = session.save(&dev(), &Default::default(), &Actor::User);
        assert!(matches!(saved, Ok(SaveOutcome::Saved { .. })), "{saved:?}");
        assert_eq!(shown(&session, &dev()), typed);
        let locals = lab.workspace.documents.load(&dev()).unwrap().locals;
        let left: Vec<&str> = locals.keys().map(|name| name.as_str()).collect();
        assert_eq!(left, ["b"]);
    }
}

#[test]
fn a_script_value_that_was_typed_over_can_come_back_before_the_save() {
    let lab = Lab::new([(dev(), environment(&[("a", "one")]))]);
    lab.put_local(&dev(), "a", "from-script-9");
    let session = lab.open();
    session.edit_variable(&dev(), set("a", "one")).unwrap();
    let label = VariableEdit::LabelSecret(name("a"));
    session.edit_variable(&dev(), label).unwrap();
    let secret = session.reveal_secret(&dev(), &name("a")).unwrap();
    assert_eq!(secret.expose(), "one");
    session.discard_draft(&dev(), &Actor::User).unwrap();
    session.edit_variable(&dev(), set("a", "one")).unwrap();
    let keep = VariableEdit::KeepScriptValue(name("a"));
    session.edit_variable(&dev(), keep).unwrap();
    assert_eq!(shown(&session, &dev()), pairs(&[("a", "from-script-9")]));
    session.discard_draft(&dev(), &Actor::User).unwrap();
    assert_eq!(
        shown(&session, &dev()),
        pairs(&[("a", "script:from-script-9")])
    );
}

#[test]
fn a_secret_name_typed_over_a_script_value_is_not_in_the_draft_file() {
    let secret_name = "sk_test_abcdefghij0123456789";
    let lab = Lab::new([(dev(), environment(&[(secret_name, "one"), ("a", "one")]))]);
    lab.put_local(&dev(), secret_name, "from-script-9");
    lab.put_local(&dev(), "a", "from-script-8");
    let session = lab.open();
    for variable in [secret_name, "a"] {
        session.edit_variable(&dev(), set(variable, "one")).unwrap();
    }
    session.flush().unwrap();
    let (text, _) = lab.draft_on_disk("main", &dev()).unwrap();
    assert!(!text.contains(secret_name), "{text}");
    assert!(text.contains(r#""typed_over_scripts":["a"]"#), "{text}");
}

#[test]
fn a_draft_that_outlives_its_save_forgets_what_it_typed_over() {
    let lab = Lab::new([(dev(), environment(&[("a", "one"), ("b", "1")]))]);
    lab.put_local(&dev(), "a", "from-script-9");
    let session = lab.open();
    session.edit_variable(&dev(), set("a", "one")).unwrap();
    let typing = session.clone();
    lab.workspace.documents.before_next_write(move || {
        typing.edit_variable(&dev(), set("b", "2")).unwrap();
    });
    let saved = session.save(&dev(), &Answers::default(), &Actor::User);
    assert!(matches!(saved, Ok(SaveOutcome::Saved { .. })), "{saved:?}");
    lab.put_local(&dev(), "a", "from-script-10");
    let changed = pirap_application::ports::WatchEvent::DocumentsChanged(vec![dev()]);
    lab.workspace.watcher.send(&changed);
    let expected = pairs(&[("a", "script:from-script-10"), ("b", "2")]);
    assert_eq!(shown(&session, &dev()), expected);
}

#[test]
fn a_draft_that_types_over_a_script_value_stays_when_its_other_change_arrives() {
    let lab = Lab::new([(dev(), environment(&[("a", "one"), ("b", "1")]))]);
    lab.put_local(&dev(), "a", "from-script-9");
    let session = lab.open();
    session.edit_variable(&dev(), set("a", "one")).unwrap();
    session.edit_variable(&dev(), set("b", "2")).unwrap();
    lab.edit_outside(&dev(), environment(&[("a", "one"), ("b", "2")]));
    let expected = pairs(&[("a", "one"), ("b", "2")]);
    assert_eq!(shown(&session, &dev()), expected);
}

fn with_a_script_value() -> Lab {
    let lab = Lab::new([(dev(), environment(&[("pin", "in-the-file"), ("note", "x")]))]);
    lab.put_local(&dev(), "pin", "blue-horse-7");
    lab
}

fn edit(session: &WorkspaceSession, change: fn(pirap_domain::VarName) -> VariableEdit) {
    session.edit_variable(&dev(), change(name("pin"))).unwrap();
}

fn revealed(session: &WorkspaceSession) -> String {
    let secret = session.reveal_secret(&dev(), &name("pin")).unwrap();
    secret.expose().to_owned()
}

fn save_dev(session: &WorkspaceSession) -> SaveOutcome {
    let saved = session.save(&dev(), &Answers::default(), &Actor::User);
    saved.unwrap()
}

#[test]
fn a_label_keeps_the_script_value_and_hides_both_values() {
    let lab = with_a_script_value();
    let session = lab.open();
    edit(&session, VariableEdit::LabelSecret);
    let is_a_secret_from_the_script = |session: &WorkspaceSession| {
        let row = session.document(&dev()).unwrap().rows.remove(0);
        assert_eq!(shown(session, &dev())[0], ("pin".into(), "***".into()));
        assert!(row.is_from_script);
        assert_eq!(revealed(session), "blue-horse-7");
    };
    is_a_secret_from_the_script(&session);
    session.flush().unwrap();
    let (draft, _) = lab.draft_on_disk("main", &dev()).unwrap();
    let saved = save_dev(&session);
    assert!(matches!(saved, SaveOutcome::Saved { .. }), "{saved:?}");
    is_a_secret_from_the_script(&session);

    let loaded = lab.workspace.documents.load(&dev()).unwrap();
    assert!(loaded.document.variables()[0].is_secret());
    assert_eq!(loaded.secrets[&slot("pin")].expose(), "in-the-file");
    assert_eq!(loaded.locals[&name("pin")].text(), "blue-horse-7");
    let yaml = serde_json::to_string(&loaded.document).unwrap();
    for written in [draft, yaml, lab.history_text()] {
        for value in ["in-the-file", "blue-horse-7"] {
            assert!(!written.contains(value), "{value}: {written}");
        }
    }
}

#[test]
fn a_removed_label_shows_the_script_value_and_asks_before_the_hidden_one_is_saved() {
    for has_a_value_here in [true, false] {
        let lab = with_a_script_value();
        let mut labelled = environment(&[("pin", ""), ("note", "x")]);
        labelled.variables_mut().unwrap()[0].value = VariableValue::Secret;
        lab.workspace.documents.edit_outside(dev(), labelled);
        if has_a_value_here {
            lab.put_secret(&dev(), "pin", "in-the-file");
        }
        let session = lab.open();
        edit(&session, VariableEdit::RemoveSecretLabel);
        let plain = ("pin".to_owned(), "script:blue-horse-7".to_owned());
        assert_eq!(shown(&session, &dev())[0], plain);
        let saved = save_dev(&session);
        if has_a_value_here {
            let SaveOutcome::NeedsAnswer(findings) = saved else {
                panic!("the user never saw this value: {saved:?}");
            };
            assert!(lab.on_disk(&dev()).unwrap().0.variables()[0].is_secret());
            let answers = Answers::the_same_for(&findings, Answer::SaveAsItIs);
            let saved = session.save(&dev(), &answers, &Actor::User).unwrap();
            assert!(matches!(saved, SaveOutcome::Saved { .. }), "{saved:?}");
        } else {
            assert!(matches!(saved, SaveOutcome::Saved { .. }), "{saved:?}");
        }
        assert_eq!(shown(&session, &dev())[0], plain);
        let loaded = lab.workspace.documents.load(&dev()).unwrap();
        let expected = if has_a_value_here { "in-the-file" } else { "" };
        let value = VariableValue::Plain(expected.to_owned());
        assert_eq!(loaded.document.variables()[0].value, value);
        assert_eq!(loaded.locals[&name("pin")].text(), "blue-horse-7");
    }
}

#[test]
fn a_variable_that_is_removed_and_added_again_wins_over_its_script_value() {
    let lab = Lab::new([(dev(), environment(&[("a", "one")]))]);
    lab.put_local(&dev(), "a", "from-script-9");
    let session = lab.open();
    let (a, value) = (name("a"), SecretValue::new("one"));
    let steps = [
        VariableEdit::Remove(a.clone()),
        VariableEdit::Add { name: a, value },
    ];
    for step in steps {
        session.edit_variable(&dev(), step).unwrap();
    }
    assert_eq!(shown(&session, &dev()), pairs(&[("a", "one")]));
}

#[test]
fn a_hidden_name_that_was_typed_over_a_script_value_survives_a_restart() {
    let secret_name = "sk_test_abcdefghij0123456789";
    for (variable, is_one_unread) in [(secret_name, false), ("a", true)] {
        let lab = Lab::new([
            (dev(), environment(&[(variable, "one"), ("b", "two")])),
            (staging(), environment(&[])),
        ]);
        lab.put_local(&dev(), variable, "from-script-9");
        lab.put_local(&dev(), "b", "from-script-8");
        if is_one_unread {
            let broken = StoreError::Parse {
                file: "environments/staging.secret".to_owned(),
                line: None,
            };
            let documents = &lab.workspace.documents;
            documents.break_private_values(&staging(), Some(broken));
        }
        let session = lab.open();
        session.edit_variable(&dev(), set(variable, "one")).unwrap();
        let typed = pairs(&[(variable, "one"), ("b", "script:from-script-8")]);
        assert_eq!(shown(&session, &dev()), typed);
        session.close().unwrap();
        drop(session);
        let (text, _) = lab.draft_on_disk("main", &dev()).unwrap();
        assert!(!text.contains(secret_name), "{text}");

        let session = lab.open();
        assert_eq!(shown(&session, &dev()), typed);
        assert_eq!(session.texts_without_a_place(&dev()).len(), 0);
    }
}

#[test]
fn a_guessed_secret_of_a_closed_draft_is_hidden_wherever_it_was_typed() {
    let typed = [
        ("door-one-77", "api_key/prod"),
        ("door-two-88", "api/key"),
        ("door-three-99", "X-Api-Key"),
        ("door-four-11", "password"),
    ];
    let [variable, own_field, pair, field] = typed;
    let lab = Lab::new([
        (collection(), Document::Collection(Group::default())),
        (dev(), environment(&[("note", "x")])),
    ]);
    let session = lab.open();
    let text = |text: &str| serde_json::Value::from(text);
    let list = serde_json::json!([{ "key": pair.1, "value": pair.0 }]);
    let fields = [
        (own_field.1.to_owned(), text(own_field.0)),
        ("more".to_owned(), list),
        (field.1.to_owned(), text(field.0)),
    ];
    session
        .edit_document(&collection(), |document| {
            *document = Document::Collection(Group {
                auth: Some(AuthData(fields.into())),
                variables: vec![Variable::plain(name(variable.1), variable.0)],
                ..Group::default()
            });
        })
        .unwrap();
    session.flush().unwrap();
    let (draft, _) = lab.draft_on_disk("main", &collection()).unwrap();
    for (secret, _) in typed {
        assert!(!draft.contains(secret), "{draft}");
    }
    lab.switch_git_to("feature");
    let all = typed.map(|(secret, _)| secret).join(" ");
    session.edit_variable(&dev(), set("note", &all)).unwrap();
    session
        .switch_environment(Some(&dev()), &Actor::User)
        .unwrap();
    let history = lab.history_text();
    assert!(history.contains("*** *** *** ***"), "{history}");
}

#[test]
fn an_added_variable_that_is_removed_again_leaves_its_script_value() {
    let lab = Lab::new([(dev(), environment(&[("a", "one")]))]);
    lab.put_local(&dev(), "order", "from-script-9");
    let session = lab.open();
    let before = shown(&session, &dev());
    let (order, value) = (name("order"), SecretValue::new("7"));
    let add = VariableEdit::Add { name: order, value };
    for step in [add, VariableEdit::Remove(name("order"))] {
        session.edit_variable(&dev(), step).unwrap();
    }
    assert_eq!(shown(&session, &dev()), before);
    assert_eq!(session.document(&dev()).unwrap().summary.draft, None);
}
