use std::sync::Arc;

use pirap_application::VariableEdit;
use pirap_application::ports::{DocumentStore, NotPrivate, StoreError};
use pirap_application::save_guard::{Answer, Answers, Remedy, SecretHolder};
use pirap_application::session::{
    MoveOutcome, NewName, SaveOutcome, SessionError, WorkspaceSession,
};
use pirap_application::testing::MemoryApp;
use pirap_domain::history::ClientName;
use pirap_domain::request::Request;
use pirap_domain::{
    Actor, AuthData, DocPath, Document, Event, Group, HeaderEntry, HeaderSet, Scripts, SecretValue,
    Variable, VariableValue, Workspace,
};

use crate::lab::{Lab, dev, environment, name, pairs, set, shown, slot, staging};

fn save(session: &WorkspaceSession) -> SaveOutcome {
    session
        .save(&dev(), &Answers::default(), &Actor::User)
        .unwrap()
}

fn answer(session: &WorkspaceSession, answer: Answer) -> SaveOutcome {
    let SaveOutcome::NeedsAnswer(findings) = save(session) else {
        panic!("the guard asks first");
    };
    let answers = Answers::the_same_for(&findings, answer);
    session.save(&dev(), &answers, &Actor::User).unwrap()
}

fn typed_key(lab: &Lab, value: &str) -> Arc<WorkspaceSession> {
    let session = lab.open();
    let edit = VariableEdit::Add {
        name: name("stripe_key"),
        value: SecretValue::new(value),
    };
    session.edit_variable(&dev(), edit).unwrap();
    session
}

fn is_saved(outcome: &SaveOutcome) -> bool {
    matches!(outcome, SaveOutcome::Saved { .. })
}

#[test]
fn a_plain_change_is_saved_and_recorded() {
    let lab = Lab::new([(dev(), environment(&[("base_url", "a")]))]);
    let session = lab.open();
    assert_eq!(save(&session), SaveOutcome::NothingToSave);
    session.edit_variable(&dev(), set("base_url", "b")).unwrap();
    session.flush().unwrap();
    assert!(is_saved(&save(&session)));
    assert_eq!(
        lab.on_disk(&dev()).unwrap().0,
        environment(&[("base_url", "b")])
    );
    assert!(lab.draft_on_disk("main", &dev()).is_none());
    assert!(session.document(&dev()).unwrap().summary.draft.is_none());
    let events = lab.events();
    let Event::VariableChanged { from, to, .. } = &events[0].1 else {
        panic!("a changed variable is one event");
    };
    assert_eq!(from.as_ref().unwrap().as_str(), "a");
    assert_eq!(to.as_ref().unwrap().as_str(), "b");
}

#[test]
fn cancel_changes_no_file_and_keeps_what_was_typed() {
    let lab = Lab::new([(dev(), environment(&[]))]);
    let session = typed_key(&lab, "typed-key");
    let before = lab.on_disk(&dev()).unwrap();
    assert!(matches!(save(&session), SaveOutcome::NeedsAnswer(_)));
    assert_eq!(lab.on_disk(&dev()).unwrap(), before);
    assert_eq!(
        shown(&session, &dev()),
        pairs(&[("stripe_key", "typed-key")])
    );
    let (text, secrets) = lab.draft_on_disk("main", &dev()).unwrap();
    assert!(!text.contains("typed-key"));
    assert!(secrets.values().any(|value| value.expose() == "typed-key"));
}

#[test]
fn label_and_save_puts_the_value_only_in_the_secret_file() {
    let lab = Lab::new([(dev(), environment(&[]))]);
    let session = typed_key(&lab, "typed-key");
    let outcome = answer(&session, Answer::KeepSecret);
    let SaveOutcome::Saved { labelled, .. } = outcome else {
        panic!("the answer was given");
    };
    assert_eq!(labelled, [name("stripe_key")]);
    let (document, secrets) = lab.on_disk(&dev()).unwrap();
    assert!(document.variables()[0].is_secret());
    assert_eq!(secrets[&slot("stripe_key")].expose(), "typed-key");
    assert_eq!(shown(&session, &dev()), pairs(&[("stripe_key", "***")]));
    assert!(!lab.history_text().contains("typed-key"));
    session
        .edit_variable(&dev(), set("stripe_key", "new"))
        .unwrap();
    assert!(is_saved(&save(&session)));
    let (_, secrets) = lab.on_disk(&dev()).unwrap();
    assert_eq!(secrets[&slot("stripe_key")].expose(), "new");
}

#[test]
fn saving_as_it_is_asks_again_the_next_time() {
    let lab = Lab::new([(dev(), environment(&[]))]);
    let session = typed_key(&lab, "typed-key");
    assert!(is_saved(&answer(&session, Answer::SaveAsItIs)));
    let (document, _) = lab.on_disk(&dev()).unwrap();
    assert_eq!(document, environment(&[("stripe_key", "typed-key")]));
    assert!(session.document(&dev()).unwrap().rows[0].looks_secret);
    let add = VariableEdit::Add {
        name: name("other"),
        value: SecretValue::new("1"),
    };
    session.edit_variable(&dev(), add).unwrap();
    assert!(matches!(save(&session), SaveOutcome::NeedsAnswer(_)));
    assert!(!lab.history_text().contains("typed-key"));
}

#[test]
fn not_a_secret_is_remembered_until_the_value_changes() {
    let store = Arc::new(MemoryApp::default());
    let lab = Lab::with_store(store, [(dev(), environment(&[]))]);
    let session = typed_key(&lab, "typed-key");
    assert!(is_saved(&answer(&session, Answer::NotASecret)));
    assert!(!session.document(&dev()).unwrap().rows[0].looks_secret);
    assert!(lab.history_text().contains("typed-key"));
    drop(session);
    let session = lab.open();
    let note = VariableEdit::SetDescription {
        name: name("stripe_key"),
        description: "a demo".to_owned(),
    };
    session.edit_variable(&dev(), note).unwrap();
    assert!(is_saved(&save(&session)));
    session
        .edit_variable(&dev(), set("stripe_key", "real"))
        .unwrap();
    assert!(matches!(save(&session), SaveOutcome::NeedsAnswer(_)));
}

#[test]
fn an_ai_never_asks_and_never_touches_what_was_there() {
    let lab = Lab::new([(dev(), environment(&[("old_key", "as-it-is")]))]);
    let session = typed_key(&lab, "typed-key");
    let actor = Actor::Mcp {
        client: ClientName::parse("Claude Code").unwrap(),
    };
    let outcome = session.save(&dev(), &Answers::default(), &actor).unwrap();
    assert!(is_saved(&outcome));
    let (document, _) = lab.on_disk(&dev()).unwrap();
    assert!(!document.variables()[0].is_secret());
    assert!(document.variables()[1].is_secret());
    assert_eq!(lab.events()[0].0, actor);
}

#[test]
fn a_file_that_changed_since_is_not_overwritten() {
    let lab = Lab::new([(dev(), environment(&[("a", "1")]))]);
    let session = lab.open();
    session.edit_variable(&dev(), set("a", "mine")).unwrap();
    let theirs = environment(&[("a", "theirs")]);
    lab.workspace.documents.edit_outside(dev(), theirs.clone());
    assert_eq!(save(&session), SaveOutcome::Conflict);
    assert_eq!(save(&session), SaveOutcome::Conflict);
    assert_eq!(lab.on_disk(&dev()).unwrap().0, theirs);
    session.keep_mine(&dev());
    assert!(is_saved(&save(&session)));
    assert_eq!(
        lab.on_disk(&dev()).unwrap().0,
        environment(&[("a", "mine")])
    );
}

#[test]
fn a_draft_that_was_saved_before_a_crash_is_dropped() {
    let lab = Lab::new([(dev(), environment(&[("stripe_key", "")]))]);
    let session = lab.open();
    session
        .edit_variable(&dev(), set("stripe_key", "typed-key"))
        .unwrap();
    session.flush().unwrap();
    drop(session);
    let mut saved = environment(&[("stripe_key", "")]);
    saved.variables_mut().unwrap()[0].value = pirap_domain::VariableValue::Secret;
    lab.workspace.documents.edit_outside(dev(), saved);
    let session = lab.open();
    let conflict = |session: &WorkspaceSession| {
        let draft = session.document(&dev()).unwrap().summary.draft;
        draft.map(|draft| draft.conflict.is_some())
    };
    assert_eq!(conflict(&session), Some(true));
    drop(session);
    lab.put_secret(&dev(), "stripe_key", "typed-key");
    let session = lab.open();
    assert_eq!(conflict(&session), None);
    assert!(lab.draft_on_disk("main", &dev()).is_none());
}

#[test]
fn a_removed_secret_leaves_the_secret_file() {
    let lab = Lab::new([(dev(), environment(&[]))]);
    let session = typed_key(&lab, "typed-key");
    assert!(is_saved(&answer(&session, Answer::KeepSecret)));
    session
        .edit_variable(
            &dev(),
            VariableEdit::Rename {
                from: name("stripe_key"),
                to: name("pay_key"),
            },
        )
        .unwrap();
    assert!(is_saved(&save(&session)));
    let (_, secrets) = lab.on_disk(&dev()).unwrap();
    assert_eq!(secrets.keys().collect::<Vec<_>>(), [&slot("pay_key")]);
    session
        .edit_variable(&dev(), VariableEdit::Remove(name("pay_key")))
        .unwrap();
    assert!(is_saved(&save(&session)));
    assert!(lab.on_disk(&dev()).unwrap().1.is_empty());
}

fn workspace_with_header(value: &str) -> Document {
    Document::Workspace(Workspace {
        header_sets: vec![HeaderSet {
            name: "api".to_owned(),
            headers: vec![HeaderEntry {
                name: "Authorization".to_owned(),
                value: value.to_owned(),
                enabled: true,
                description: String::new(),
                extra: Default::default(),
            }],
            extra: Default::default(),
        }],
        ..Workspace::default()
    })
}

#[test]
fn a_moved_header_secret_reaches_the_globals_and_not_their_draft() {
    let (globals, workspace) = (DocPath::globals(), DocPath::workspace());
    let lab = Lab::new([
        (workspace.clone(), workspace_with_header("")),
        (dev(), environment(&[("authorization", "elsewhere")])),
        (globals.clone(), Document::Globals(Default::default())),
    ]);
    let session = lab.open();
    let add = VariableEdit::Add {
        name: name("draft_only"),
        value: SecretValue::new("1"),
    };
    session.edit_variable(&globals, add).unwrap();
    session
        .edit_document(&workspace, |document| {
            *document = workspace_with_header("Bearer demo-9");
        })
        .unwrap();
    let save = |answers: &Answers| session.save(&workspace, answers, &Actor::User).unwrap();
    let SaveOutcome::NeedsAnswer(findings) = save(&Answers::default()) else {
        panic!("the guard asks first");
    };
    let answers = Answers::the_same_for(&findings, Answer::KeepSecret);
    let SaveOutcome::Saved { moved_to, .. } = save(&answers) else {
        panic!("the answer was given");
    };
    assert_eq!(moved_to, [name("authorization_2")]);
    let moved = workspace_with_header("Bearer {{authorization_2}}");
    assert_eq!(lab.on_disk(&workspace).unwrap().0, moved);
    let (saved, secrets) = lab.on_disk(&globals).unwrap();
    let names: Vec<_> = saved.variables().iter().map(|v| v.name.as_str()).collect();
    assert_eq!(names, ["authorization_2"]);
    assert_eq!(secrets[&slot("authorization_2")].expose(), "demo-9");
    let draft = session.document(&globals).unwrap();
    assert_eq!(draft.summary.draft.unwrap().conflict, None);
    assert_eq!(
        shown(&session, &globals),
        pairs(&[("draft_only", "1"), ("authorization_2", "***")])
    );
    assert!(!lab.history_text().contains("demo-9"));
}

#[test]
fn environments_are_made_copied_renamed_and_deleted() {
    let lab = Lab::new([(dev(), environment(&[("old_key", "as-it-is")]))]);
    let session = lab.open();
    let new = |text: &str| NewName::parse(text).unwrap();
    let made = session
        .create_environment(&new("Staging"), &Actor::User)
        .unwrap();
    assert_eq!(made.as_str(), "environments/Staging.yaml");
    let taken = session.create_environment(&new("staging"), &Actor::User);
    assert_eq!(taken, Err(SessionError::TitleTaken));
    session
        .rename_environment(&made, &new("Test: EU/1"), &Actor::User)
        .unwrap();
    let second = session
        .create_environment(&new("STAGING"), &Actor::User)
        .unwrap();
    assert_eq!(second.as_str(), "environments/STAGING-2.yaml");

    lab.put_secret(&dev(), "unused", "u");
    let copy = session
        .duplicate_environment(&dev(), &new("copy"), &Actor::User)
        .unwrap();
    assert_eq!(shown(&session, &copy), pairs(&[("old_key", "as-it-is")]));
    assert!(lab.on_disk(&copy).unwrap().1.is_empty());

    session
        .edit_variable(&dev(), set("old_key", "typed"))
        .unwrap();
    session
        .rename_environment(&dev(), &new("local"), &Actor::User)
        .unwrap();
    let summary = session.document(&dev()).unwrap().summary;
    assert_eq!(summary.title, "local");
    assert_eq!(summary.draft.unwrap().conflict, None);
    assert_eq!(shown(&session, &dev()), pairs(&[("old_key", "typed")]));
    let titles: Vec<String> = session
        .overview()
        .environments
        .into_iter()
        .map(|environment| environment.title)
        .collect();
    assert_eq!(titles, ["copy", "local", "STAGING", "Test: EU/1"]);

    session.delete_environment(&dev(), &Actor::User).unwrap();
    assert_eq!(session.document(&dev()), None);
    assert!(lab.on_disk(&dev()).is_err());
    assert!(lab.draft_on_disk("main", &dev()).is_none());
    assert!(!lab.history_text().contains("as-it-is"));
}

#[test]
fn a_copy_takes_the_secrets_along() {
    let lab = Lab::new([(dev(), environment(&[]))]);
    let session = typed_key(&lab, "typed-key");
    assert!(is_saved(&answer(&session, Answer::KeepSecret)));
    let copy = session
        .duplicate_environment(&dev(), &NewName::parse("staging").unwrap(), &Actor::User)
        .unwrap();
    assert_eq!(copy, staging());
    let value = session.copy_secret(&copy, &name("stripe_key")).unwrap();
    assert_eq!(value.expose(), "typed-key");
    let copied = Event::SecretCopied {
        document: copy,
        slot: slot("stripe_key"),
    };
    assert_eq!(lab.events().pop().unwrap().1, copied);
}

#[test]
fn a_conflict_is_told_before_any_question_about_secrets() {
    let lab = Lab::new([(dev(), environment(&[]))]);
    let session = typed_key(&lab, "typed-key");
    lab.edit_outside(&dev(), environment(&[("a", "theirs")]));
    assert_eq!(save(&session), SaveOutcome::Conflict);
}

#[test]
fn an_old_value_that_looked_secret_is_hidden_when_it_changes() {
    let lab = Lab::new([(dev(), environment(&[("stripe_key", "old-key")]))]);
    let session = lab.open();
    session
        .edit_variable(&dev(), set("stripe_key", "new-key"))
        .unwrap();
    assert!(is_saved(&answer(&session, Answer::SaveAsItIs)));
    let history = lab.history_text();
    assert!(history.contains("stripe_key"));
    assert!(!history.contains("old-key") && !history.contains("new-key"));
}

fn labelled(variable: &str) -> Document {
    let mut document = environment(&[(variable, ""), ("url", "a")]);
    document.variables_mut().unwrap()[0].value = pirap_domain::VariableValue::Secret;
    document
}

#[test]
fn a_secret_stays_while_another_branch_has_the_document() {
    let edits = [
        VariableEdit::Remove(name("api_key")),
        VariableEdit::RemoveSecretLabel(name("api_key")),
        VariableEdit::Rename {
            from: name("api_key"),
            to: name("new_key"),
        },
    ];
    for is_shared in [true, false] {
        for edit in &edits {
            let lab = Lab::new([(dev(), labelled("api_key"))]);
            lab.put_secret(&dev(), "api_key", "typed-9");
            lab.put_local(&dev(), "url", "from-a-script");
            if is_shared {
                lab.workspace.git.put_on_another_branch(dev());
            }
            let session = lab.open();
            session.edit_variable(&dev(), edit.clone()).unwrap();
            assert!(is_saved(&answer_if_asked(&session)));
            let (_, secrets) = lab.on_disk(&dev()).unwrap();
            assert_eq!(
                secrets.contains_key(&slot("api_key")),
                is_shared,
                "{edit:?}"
            );
            let rows = shown(&session, &dev());
            assert!(
                !rows.contains(&("api_key".to_owned(), "***".to_owned())),
                "{rows:?}"
            );
            assert!(rows.contains(&("url".to_owned(), "script:from-a-script".to_owned())));
        }
    }
}

fn answer_if_asked(session: &WorkspaceSession) -> SaveOutcome {
    let first = session.save(&dev(), &Answers::default(), &Actor::User);
    match first.unwrap() {
        SaveOutcome::NeedsAnswer(_) => answer(session, Answer::SaveAsItIs),
        done => done,
    }
}

#[test]
fn a_script_value_stays_for_another_branch_until_the_user_changes_the_variable() {
    let switched_off = VariableEdit::SetEnabled {
        name: name("url"),
        enabled: false,
    };
    let renamed = VariableEdit::Rename {
        from: name("url"),
        to: name("address"),
    };
    let edits = [
        (set("api_key", "typed-9"), true),
        (set("url", "typed"), false),
        (VariableEdit::Remove(name("url")), false),
        (switched_off, false),
        (renamed, false),
    ];
    for (edit, is_kept) in edits {
        let lab = Lab::new([(dev(), labelled("api_key"))]);
        lab.put_local(&dev(), "url", "from-a-script");
        lab.workspace.git.put_on_another_branch(dev());
        let session = lab.open();
        session.edit_variable(&dev(), edit.clone()).unwrap();
        assert!(is_saved(&answer_if_asked(&session)));
        let shows_it = shown(&session, &dev())
            .iter()
            .any(|(_, value)| value == "script:from-a-script");
        assert_eq!(shows_it, is_kept, "{edit:?}");
    }
}

#[test]
fn a_deleted_environment_leaves_its_secrets_to_the_other_branch() {
    for is_shared in [true, false] {
        let lab = Lab::new([(dev(), labelled("api_key"))]);
        lab.put_secret(&dev(), "api_key", "typed-9");
        if is_shared {
            lab.workspace.git.put_on_another_branch(dev());
        }
        lab.open().delete_environment(&dev(), &Actor::User).unwrap();
        let kept = lab.workspace.documents.kept_secrets(&dev());
        assert_eq!(kept.is_some(), is_shared);
    }
}

#[test]
fn a_repository_that_cannot_be_read_removes_no_secret() {
    let lab = Lab::new([(dev(), labelled("api_key"))]);
    lab.put_secret(&dev(), "api_key", "typed-9");
    let session = lab.open();
    session
        .edit_variable(&dev(), VariableEdit::Remove(name("api_key")))
        .unwrap();
    lab.workspace.git.break_the_branches();
    assert!(is_saved(&answer_if_asked(&session)));
    let (_, secrets) = lab.on_disk(&dev()).unwrap();
    assert!(secrets.contains_key(&slot("api_key")));
}

#[test]
fn a_finding_gives_the_text_to_show_but_never_prints_it() {
    let lab = Lab::new([(dev(), environment(&[]))]);
    let session = typed_key(&lab, "typed-key");
    let SaveOutcome::NeedsAnswer(findings) = save(&session) else {
        panic!("the guard asks first");
    };
    assert_eq!(findings[0].text(), SecretValue::new("typed-key"));
    assert!(!format!("{findings:?}").contains("typed-key"));
}

fn orders() -> DocPath {
    "collections/orders/collection.yaml".parse().unwrap()
}

fn collection_with(variables: Vec<Variable>, token: &str) -> Document {
    let fields = [("token".to_owned(), token.into())];
    let auth = (!token.is_empty()).then(|| AuthData(fields.into()));
    Document::Collection(Group {
        variables,
        auth,
        ..Group::default()
    })
}

fn save_with(session: &WorkspaceSession, path: &DocPath, answer: Answer) -> SaveOutcome {
    let save = |answers: &Answers| session.save(path, answers, &Actor::User).unwrap();
    match save(&Answers::default()) {
        SaveOutcome::NeedsAnswer(findings) => save(&Answers::the_same_for(&findings, answer)),
        done => done,
    }
}

fn type_token(session: &WorkspaceSession, token: &str) {
    let fields = [("token".to_owned(), token.into())];
    session
        .edit_document(&orders(), |document| {
            let Document::Collection(group) = document else {
                panic!("a collection");
            };
            group.auth = Some(AuthData(fields.into()));
        })
        .unwrap();
}

#[test]
fn a_secret_stays_while_another_variable_of_its_name_uses_it() {
    for secret_first in [true, false] {
        let mut document = environment(&[("token_x", ""), ("token_x", ""), ("b", "1")]);
        let variables = document.variables_mut().unwrap();
        let (secret, plain) = if secret_first { (0, 1) } else { (1, 0) };
        variables[secret].value = VariableValue::Secret;
        variables[plain].enabled = false;
        let lab = Lab::new([(dev(), document)]);
        lab.put_secret(&dev(), "token_x", "real-secret");
        let session = lab.open();
        session.edit_variable(&dev(), set("b", "2")).unwrap();
        assert!(is_saved(&save(&session)));
        let (_, secrets) = lab.on_disk(&dev()).unwrap();
        assert_eq!(secrets[&slot("token_x")].expose(), "real-secret");
    }
}

#[test]
fn a_moved_secret_does_not_replace_a_value_typed_in_the_same_draft() {
    let token = || vec![Variable::secret(name("token"))];
    let lab = Lab::new([(orders(), collection_with(token(), ""))]);
    lab.put_secret(&orders(), "token", "old-value-1");
    let session = lab.open();
    session
        .edit_variable(&orders(), set("token", "new-value-2"))
        .unwrap();
    type_token(&session, "old-value-1");
    assert!(is_saved(&save_with(
        &session,
        &orders(),
        Answer::KeepSecret
    )));
    let (saved, secrets) = lab.on_disk(&orders()).unwrap();
    let both = [
        Variable::secret(name("token")),
        Variable::secret(name("token_2")),
    ];
    assert_eq!(saved, collection_with(both.into(), "{{token_2}}"));
    assert_eq!(secrets[&slot("token")].expose(), "new-value-2");
    assert_eq!(secrets[&slot("token_2")].expose(), "old-value-1");

    session
        .edit_variable(&orders(), set("token", "new-value-3"))
        .unwrap();
    type_token(&session, "new-value-3");
    assert!(is_saved(&save_with(
        &session,
        &orders(),
        Answer::KeepSecret
    )));
    let Document::Collection(group) = lab.on_disk(&orders()).unwrap().0 else {
        panic!("a collection");
    };
    assert_eq!(group.auth.unwrap().0["token"], "{{token}}");
}

#[test]
fn a_moved_secret_leaves_the_draft_of_its_home_alone() {
    let (globals, workspace) = (DocPath::globals(), DocPath::workspace());
    let mut home = pirap_domain::Globals::default();
    home.variables.push(Variable::secret(name("authorization")));
    let lab = Lab::new([
        (workspace.clone(), workspace_with_header("")),
        (globals.clone(), Document::Globals(home)),
    ]);
    lab.put_secret(&globals, "authorization", "demo-old");
    let session = lab.open();
    session
        .edit_variable(&globals, set("authorization", "demo-new"))
        .unwrap();
    session
        .edit_document(&workspace, |document| {
            *document = workspace_with_header("Bearer demo-old");
        })
        .unwrap();
    assert!(is_saved(&save_with(
        &session,
        &workspace,
        Answer::KeepSecret
    )));
    let moved = workspace_with_header("Bearer {{authorization_2}}");
    assert_eq!(lab.on_disk(&workspace).unwrap().0, moved);
}

#[test]
fn a_moved_secret_does_not_use_a_variable_that_is_switched_off() {
    let mut token = Variable::secret(name("token"));
    token.enabled = false;
    let lab = Lab::new([(orders(), collection_with(vec![token], ""))]);
    lab.put_secret(&orders(), "token", "same-value-1");
    let session = lab.open();
    type_token(&session, "same-value-1");
    assert!(is_saved(&save_with(
        &session,
        &orders(),
        Answer::KeepSecret
    )));
    let Document::Collection(group) = lab.on_disk(&orders()).unwrap().0 else {
        panic!("a collection");
    };
    assert_eq!(group.auth.unwrap().0["token"], "{{token_2}}");
}

#[test]
fn a_copy_of_a_labelled_secret_is_asked_about() {
    let mut document = environment(&[("pin", ""), ("door", ""), ("note", "x")]);
    for variable in &mut document.variables_mut().unwrap()[..2] {
        variable.value = VariableValue::Secret;
    }
    let lab = Lab::new([(dev(), document), (orders(), collection_with(vec![], ""))]);
    lab.put_secret(&dev(), "pin", "blue-horse-7");
    lab.put_secret(&dev(), "door", "1234");
    let session = lab.open();
    session
        .edit_variable(&dev(), set("note", "use blue-horse-7 here, room 1234"))
        .unwrap();
    let asked = save(&session);
    let SaveOutcome::NeedsAnswer(findings) = &asked else {
        panic!("a labelled secret is only in the secret file: {asked:?}");
    };
    let holder = SecretHolder {
        document: dev(),
        variable: name("pin"),
    };
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].copy_of, Some(holder));
    assert!(is_saved(&answer(&session, Answer::SaveAsItIs)));
    let (saved, _) = lab.on_disk(&dev()).unwrap();
    let text = serde_json::to_string(&saved).unwrap();
    assert!(text.contains("use blue-horse-7 here"));
    assert!(!lab.history_text().contains("blue-horse-7"));

    session
        .edit_variable(&dev(), set("note", "room 1234"))
        .unwrap();
    assert!(is_saved(&save(&session)), "a short value is no copy");

    session
        .edit_variable(&dev(), set("note", "blue-horse-7"))
        .unwrap();
    assert!(is_saved(&answer(&session, Answer::NotASecret)));
    session
        .edit_variable(&dev(), set("note", "blue-horse-7!"))
        .unwrap();
    assert!(is_saved(&save(&session)), "the user said it is no secret");
}

#[test]
fn a_copy_moves_to_the_variable_that_holds_the_value() {
    let lab = Lab::new([(
        orders(),
        collection_with(vec![Variable::secret(name("pin"))], ""),
    )]);
    lab.put_secret(&orders(), "pin", "blue-horse-7");
    let session = lab.open();
    for (typed, sent) in [
        ("blue-horse-7", "{{pin}}"),
        ("a blue-horse-7 b", "a {{pin}} b"),
    ] {
        session
            .edit_document(&orders(), |document| {
                let Document::Collection(group) = document else {
                    panic!("a collection");
                };
                group.auth = Some(AuthData([("user".to_owned(), typed.into())].into()));
            })
            .unwrap();
        assert!(is_saved(&save_with(
            &session,
            &orders(),
            Answer::KeepSecret
        )));
        let (saved, secrets) = lab.on_disk(&orders()).unwrap();
        let Document::Collection(group) = saved else {
            panic!("a collection");
        };
        assert_eq!(group.auth.unwrap().0["user"], sent);
        assert_eq!(group.variables.len(), 1);
        assert_eq!(secrets.len(), 1);
    }
}

#[test]
fn an_encoded_copy_of_a_labelled_secret_is_asked_about() {
    let mut document = environment(&[("pin", ""), ("note", "x")]);
    document.variables_mut().unwrap()[0].value = VariableValue::Secret;
    let lab = Lab::new([(dev(), document)]);
    lab.put_secret(&dev(), "pin", "blue-horse-7");
    let session = lab.open();
    let typed = "see eDpibHVlLWhvcnNlLTc=";
    session.edit_variable(&dev(), set("note", typed)).unwrap();
    let asked = save(&session);
    assert!(matches!(asked, SaveOutcome::NeedsAnswer(_)), "{asked:?}");
}

#[test]
fn an_unlabelled_secret_is_not_a_copy_of_itself() {
    let lab = Lab::new([(dev(), labelled("pin"))]);
    lab.put_secret(&dev(), "pin", "blue-horse-7");
    lab.workspace.git.put_on_another_branch(dev());
    let session = lab.open();
    session
        .edit_variable(&dev(), VariableEdit::RemoveSecretLabel(name("pin")))
        .unwrap();
    assert!(is_saved(&save(&session)));
    session.edit_variable(&dev(), set("url", "b")).unwrap();
    assert!(is_saved(&save(&session)));
}

#[test]
fn typing_during_a_save_is_kept() {
    for (typed, shown_after) in [(&["1", "3"][..], "3"), (&["1"][..], "1")] {
        let lab = Lab::new([(dev(), environment(&[("a", "1")]))]);
        let session = lab.open();
        session.edit_variable(&dev(), set("a", "2")).unwrap();
        let typing = session.clone();
        lab.workspace.documents.before_next_write(move || {
            for value in typed {
                typing.edit_variable(&dev(), set("a", value)).unwrap();
            }
        });
        assert!(is_saved(&save(&session)));
        assert_eq!(shown(&session, &dev()), pairs(&[("a", shown_after)]));
        assert_eq!(lab.on_disk(&dev()).unwrap().0, environment(&[("a", "2")]));
        assert!(is_saved(&save(&session)), "the draft is based on the save");
    }
}

#[test]
fn a_renamed_secret_without_a_value_does_not_take_the_value_of_a_removed_one() {
    let mut document = environment(&[("a", ""), ("b", "")]);
    for variable in document.variables_mut().unwrap() {
        variable.value = VariableValue::Secret;
    }
    let lab = Lab::new([(dev(), document)]);
    lab.put_secret(&dev(), "b", "value-of-b");
    let session = lab.open();
    let rename = VariableEdit::Rename {
        from: name("a"),
        to: name("b"),
    };
    for edit in [VariableEdit::Remove(name("b")), rename] {
        session.edit_variable(&dev(), edit).unwrap();
    }
    assert_eq!(shown(&session, &dev()), pairs(&[("b", "missing")]));
    session.flush().unwrap();
    drop(session);
    let session = lab.open();
    assert_eq!(shown(&session, &dev()), pairs(&[("b", "missing")]));
    assert!(is_saved(&save(&session)));
    assert_eq!(shown(&session, &dev()), pairs(&[("b", "missing")]));
    assert!(lab.on_disk(&dev()).unwrap().1.is_empty());
}

fn renamed_to_a_removed_secret_of_another_branch() -> (Lab, Arc<WorkspaceSession>) {
    let mut document = environment(&[("a", ""), ("b", "")]);
    for variable in document.variables_mut().unwrap() {
        variable.value = VariableValue::Secret;
    }
    let lab = Lab::new([(dev(), document)]);
    lab.put_secret(&dev(), "b", "of-the-other-branch");
    lab.workspace.git.put_on_another_branch(dev());
    let session = lab.open();
    let rename = VariableEdit::Rename {
        from: name("a"),
        to: name("b"),
    };
    for edit in [VariableEdit::Remove(name("b")), rename] {
        session.edit_variable(&dev(), edit).unwrap();
    }
    assert!(is_saved(&save(&session)));
    (lab, session)
}

fn stored_b(lab: &Lab) -> Option<String> {
    let (_, secrets) = lab.on_disk(&dev()).unwrap();
    let value = secrets.get(&slot("b"))?;
    Some(value.expose().to_owned())
}

#[test]
fn a_renamed_secret_never_takes_the_value_that_another_branch_keeps() {
    let (lab, mut session) = renamed_to_a_removed_secret_of_another_branch();
    let (saved, _) = lab.on_disk(&dev()).unwrap();
    let names: Vec<_> = saved.variables().iter().map(|v| v.name.as_str()).collect();
    assert_eq!(names, ["b"]);
    for again in ["after the save", "after a restart", "after another save"] {
        assert_eq!(
            shown(&session, &dev()),
            pairs(&[("b", "missing")]),
            "{again}"
        );
        assert!(session.reveal_secret(&dev(), &name("b")).is_err());
        assert_eq!(stored_b(&lab).as_deref(), Some("of-the-other-branch"));
        session.close().unwrap();
        drop(session);
        session = lab.open();
        assert!(is_saved(&save(&session)));
    }
    lab.switch_git_to("feature");
    assert_eq!(shown(&session, &dev()), pairs(&[("b", "***")]));
    lab.switch_git_to("main");
    assert_eq!(shown(&session, &dev()), pairs(&[("b", "missing")]));
}

#[test]
fn a_renamed_secret_is_done_once_its_own_value_is_typed_or_no_other_branch_has_it() {
    let (lab, session) = renamed_to_a_removed_secret_of_another_branch();
    session.edit_variable(&dev(), set("b", "mine-9")).unwrap();
    assert!(is_saved(&save(&session)));
    assert_eq!(stored_b(&lab).as_deref(), Some("mine-9"));
    assert_eq!(shown(&session, &dev()), pairs(&[("b", "***")]));
    assert_eq!(session.document(&dev()).unwrap().summary.draft, None);

    let (lab, session) = renamed_to_a_removed_secret_of_another_branch();
    lab.workspace.git.delete_from_other_branches(&dev());
    assert!(is_saved(&save(&session)));
    assert_eq!(stored_b(&lab), None);
    assert_eq!(shown(&session, &dev()), pairs(&[("b", "missing")]));
    assert_eq!(session.document(&dev()).unwrap().summary.draft, None);
}

#[test]
fn a_save_that_would_not_be_private_changes_nothing() {
    let lab = Lab::new([(dev(), environment(&[]))]);
    let session = typed_key(&lab, "typed-key");
    session.flush().unwrap();
    let before = session.document(&dev());
    let asked = save(&session);
    let SaveOutcome::NeedsAnswer(findings) = asked else {
        panic!("the guard asks first");
    };
    let answers = Answers::the_same_for(&findings, Answer::KeepSecret);
    let error = StoreError::NotPrivate {
        file: "pirap/environments/dev.secret".to_owned(),
        reason: NotPrivate::TrackedByGit,
    };
    lab.workspace.documents.fail_next(error.clone());
    let refused = session.save(&dev(), &answers, &Actor::User);
    assert_eq!(refused, Err(SessionError::Store(error)));
    assert_eq!(session.document(&dev()), before);
    assert!(lab.draft_on_disk("main", &dev()).is_some());
    assert_eq!(lab.on_disk(&dev()).unwrap().0, environment(&[]));
    assert!(lab.events().is_empty());
    assert!(is_saved(
        &session.save(&dev(), &answers, &Actor::User).unwrap()
    ));
}

#[test]
fn a_new_environment_never_gets_a_file_that_macos_takes_for_another() {
    let lab = Lab::new([]);
    let session = lab.open();
    let mut keys = std::collections::BTreeSet::new();
    for title in [
        "stra\u{df}e",
        "strasse",
        "Strasse!",
        "x-\u{fb02}ow",
        "x-flow",
        "gross",
        "gro\u{df}",
    ] {
        let title = NewName::parse(title).unwrap();
        let path = session.create_environment(&title, &Actor::User).unwrap();
        let stem = path.as_str().trim_start_matches("environments/");
        let stem = pirap_domain::FileStem::parse(stem.trim_end_matches(".yaml")).unwrap();
        assert!(keys.insert(stem.clash_key()), "{path}");
    }
}

#[test]
fn a_new_environment_leaves_the_private_values_of_another_branch_alone() {
    let qa = DocPath::environment(&pirap_domain::FileStem::parse("qa").unwrap());
    let title = NewName::parse("QA").unwrap();
    type Put = fn(&Lab, &DocPath, &str, &str);
    for put in [Lab::put_secret as Put, Lab::put_local as Put] {
        for is_copy in [false, true] {
            let lab = Lab::new([
                (dev(), labelled("pin")),
                (qa.clone(), environment(&[("pin", "file")])),
            ]);
            lab.put_secret(&dev(), "pin", "of-dev-12");
            put(&lab, &qa, "pin", "of-qa-34");
            lab.workspace.documents.delete_outside(&qa);
            let session = lab.open();
            let made = if is_copy {
                session.duplicate_environment(&dev(), &title, &Actor::User)
            } else {
                session.create_environment(&title, &Actor::User)
            };
            assert_eq!(made.unwrap().as_str(), "environments/QA-2.yaml");
        }
    }
}

#[test]
fn a_script_value_that_cannot_be_removed_stays_covered_until_the_next_save() {
    let remove = VariableEdit::Remove(name("a"));
    for (change, left) in [
        (set("a", "one"), pairs(&[("a", "one")])),
        (set("a", "two"), pairs(&[("a", "two")])),
        (remove, pairs(&[])),
    ] {
        let lab = Lab::new([(dev(), environment(&[("a", "one")]))]);
        lab.put_local(&dev(), "a", "from-script-9");
        let session = lab.open();
        session.edit_variable(&dev(), change).unwrap();
        let documents = &lab.workspace.documents;
        documents.refuse_local_changes(Some(StoreError::DiskFull));
        assert!(is_saved(&save(&session)));
        assert_eq!(shown(&session, &dev()), left);
        session.close().unwrap();
        drop(session);

        let session = lab.open();
        assert_eq!(shown(&session, &dev()), left);
        documents.refuse_local_changes(None);
        assert!(is_saved(&save(&session)));
        assert_eq!(session.document(&dev()).unwrap().summary.draft, None);
        assert_eq!(shown(&session, &dev()), left);
        let locals = documents.load(&dev()).unwrap().locals;
        assert_eq!(locals.len(), 0);
    }
}

#[test]
fn typing_during_a_save_keeps_a_script_value_covered_that_cannot_be_removed() {
    let lab = Lab::new([(dev(), environment(&[("a", "one"), ("b", "1")]))]);
    lab.put_local(&dev(), "a", "from-script-9");
    let session = lab.open();
    session.edit_variable(&dev(), set("a", "one")).unwrap();
    let documents = &lab.workspace.documents;
    documents.refuse_local_changes(Some(StoreError::DiskFull));
    let typing = session.clone();
    documents.before_next_write(move || {
        typing.edit_variable(&dev(), set("b", "2")).unwrap();
    });
    assert!(is_saved(&save(&session)));
    let expected = pairs(&[("a", "one"), ("b", "2")]);
    assert_eq!(shown(&session, &dev()), expected);
}

fn create_order() -> DocPath {
    "collections/orders/create.yaml".parse().unwrap()
}

fn request_with(key: &str, script: &str) -> Document {
    let header = HeaderEntry {
        name: "X-Api-Key".to_owned(),
        value: key.to_owned(),
        enabled: true,
        description: String::new(),
        extra: Default::default(),
    };
    Document::Request(Box::new(Request {
        name: "Create".to_owned(),
        method: "POST".to_owned(),
        headers: vec![header],
        scripts: Scripts {
            before_request: script.to_owned(),
            ..Scripts::default()
        },
        ..Request::default()
    }))
}

const SCRIPT: &str = "password = \"made-up-word-2\"";

fn typed_request() -> (Lab, Arc<WorkspaceSession>) {
    let lab = Lab::new([
        (orders(), collection_with(Vec::new(), "")),
        (create_order(), request_with("", "")),
    ]);
    let session = lab.open();
    session
        .edit_document(&create_order(), |document| {
            *document = request_with("made-up-key-1", SCRIPT);
        })
        .unwrap();
    (lab, session)
}

fn answers_that_move(session: &WorkspaceSession, path: &DocPath, others: Answer) -> Answers {
    let asked = session.save(path, &Answers::default(), &Actor::User);
    let SaveOutcome::NeedsAnswer(findings) = asked.unwrap() else {
        panic!("the guard asks first");
    };
    findings
        .iter()
        .fold(Answers::default(), |answers, finding| {
            let movable = finding.remedy == Remedy::MoveToSecretVariable;
            answers.with(finding, if movable { Answer::KeepSecret } else { others })
        })
}

fn move_what_can_move(session: &WorkspaceSession, by_hand: Answer) -> MoveOutcome {
    let answers = answers_that_move(session, &create_order(), by_hand);
    session
        .move_out_of_the_draft(&create_order(), &answers)
        .unwrap()
}

#[test]
fn what_can_move_leaves_the_draft_and_the_request_stays_unsaved() {
    let (lab, session) = typed_request();
    let on_disk = lab.on_disk(&create_order()).unwrap();

    let moved = move_what_can_move(&session, Answer::SaveAsItIs);

    assert_eq!(moved, MoveOutcome::Moved(vec![name("x_api_key")]));
    assert_eq!(lab.on_disk(&create_order()).unwrap(), on_disk);
    let (home, secrets) = lab.on_disk(&orders()).unwrap();
    assert_eq!(home.variables(), [Variable::secret(name("x_api_key"))]);
    assert_eq!(secrets[&slot("x_api_key")].expose(), "made-up-key-1");
    let draft = session.request(&create_order()).unwrap();
    assert_eq!(draft.headers[0].value, "{{x_api_key}}");
    assert_eq!(draft.scripts.before_request, SCRIPT);
    let (text, secrets) = lab.draft_on_disk("main", &create_order()).unwrap();
    let kept: Vec<&str> = secrets.values().map(SecretValue::expose).collect();
    assert_eq!(kept, [SCRIPT]);
    assert!(!text.contains("made-up-key-1"), "{text}");
    assert!(!lab.history_text().contains("made-up-key-1"));
}

#[test]
fn a_place_marked_not_a_secret_is_not_asked_about_after_the_move() {
    let (_lab, session) = typed_request();

    let _ = move_what_can_move(&session, Answer::NotASecret);

    let outcome = session
        .save(&create_order(), &Answers::default(), &Actor::User)
        .unwrap();
    assert!(is_saved(&outcome), "{outcome:?}");
}

#[test]
fn what_moves_out_of_the_draft_of_a_group_stays_in_the_secrets_of_that_draft() {
    let folder: DocPath = "collections/orders/eu/folder.yaml".parse().unwrap();
    let as_folder = |document| match document {
        Document::Collection(group) => Document::Folder(group),
        other => other,
    };
    let plain = |value: &str| vec![Variable::plain(name("api_key"), value)];
    let typed = collection_with(plain("made-up-key-3"), "made-up-token-4");
    let secret = vec![
        Variable::secret(name("api_key")),
        Variable::secret(name("token")),
    ];
    let moved_away = collection_with(secret, "{{token}}");
    for (path, typed, expected) in [
        (orders(), typed.clone(), moved_away.clone()),
        (folder.clone(), as_folder(typed), as_folder(moved_away)),
    ] {
        let lab = Lab::new([
            (orders(), collection_with(plain("a"), "")),
            (folder.clone(), as_folder(collection_with(plain("a"), ""))),
        ]);
        let on_disk = lab.on_disk(&path).unwrap();
        let session = lab.open();
        session
            .edit_document(&path, |document| *document = typed)
            .unwrap();

        let answers = answers_that_move(&session, &path, Answer::KeepSecret);
        let moved = session.move_out_of_the_draft(&path, &answers).unwrap();

        assert_eq!(moved, MoveOutcome::Moved(vec![name("token")]));
        assert_eq!(lab.on_disk(&path).unwrap(), on_disk);
        let (text, _) = lab.draft_on_disk("main", &path).unwrap();
        assert!(!text.contains("made-up"), "{text}");
        session.close().unwrap();
        drop(session);

        let outcome = lab.open().save(&path, &Answers::default(), &Actor::User);
        assert!(is_saved(&outcome.unwrap()));
        let (saved, secrets) = lab.on_disk(&path).unwrap();
        assert_eq!(saved, expected);
        assert_eq!(secrets[&slot("token")].expose(), "made-up-token-4");
        assert_eq!(secrets[&slot("api_key")].expose(), "made-up-key-3");
    }
}

#[test]
fn typing_while_a_secret_moves_out_of_the_draft_is_kept() {
    for (typed_key, key_after) in [
        ("made-up-key-1", "{{x_api_key}}"),
        ("made-up-key-5", "made-up-key-5"),
    ] {
        let (lab, session) = typed_request();
        session.flush().unwrap();
        let answers = answers_that_move(&session, &create_order(), Answer::SaveAsItIs);
        let typing = session.clone();
        lab.workspace.documents.before_next_write(move || {
            typing
                .edit_document(&create_order(), |document| {
                    *document = request_with(typed_key, SCRIPT);
                    if let Document::Request(request) = document {
                        request.url = "https://typed.test".into();
                    }
                })
                .unwrap();
        });

        let moved = session
            .move_out_of_the_draft(&create_order(), &answers)
            .unwrap();

        let is_moved = matches!(moved, MoveOutcome::Moved(_));
        assert_eq!(is_moved, typed_key != key_after);
        let draft = session.request(&create_order()).unwrap();
        assert_eq!(draft.url, "https://typed.test");
        assert_eq!(draft.headers[0].value, key_after);
        let (_, secrets) = lab.on_disk(&orders()).unwrap();
        assert_eq!(secrets[&slot("x_api_key")].expose(), "made-up-key-1");
    }
}
