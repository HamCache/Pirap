use std::path::Path;
use std::sync::Arc;

use pirap_application::ports::{
    AppStoreError, ExternalFileError, FileReaders, SettingsProblem, WatchEvent,
};
use pirap_application::save_guard::Answers;
use pirap_application::session::{
    ChosenRow, ImportPreview, Notice, SaveOutcome, SessionError, SourceProblem, SourceState,
    WorkspaceSession,
};
use pirap_application::testing::MemoryApp;
use pirap_domain::env_file::{
    Change, ExportFormat, LeftOut, LeftOutReason, SecretsInExport, Sensitivity, WarningReason,
};
use pirap_domain::{Actor, Document, Event, FormatVersion, ImportKind, ImportSource};

use crate::lab::{Lab, dev, env_file, environment, name, pairs, set, shown, slot, staging};

const DOTENV: ImportKind = ImportKind::Dotenv;

fn preview(session: &WorkspaceSession) -> ImportPreview {
    session
        .preview_import(&dev(), &DOTENV, &env_file(), None)
        .unwrap()
}

fn choose(rows: &[(&str, bool)]) -> Vec<ChosenRow> {
    rows.iter()
        .map(|(variable, is_secret)| ChosenRow {
            name: name(variable),
            is_secret: *is_secret,
        })
        .collect()
}

fn save(session: &WorkspaceSession) -> SaveOutcome {
    session
        .save(&dev(), &Answers::default(), &Actor::User)
        .unwrap()
}

fn source_state(session: &WorkspaceSession) -> Vec<SourceState> {
    let sources = session.document(&dev()).unwrap().sources;
    sources.into_iter().map(|source| source.state).collect()
}

fn change_env_file(lab: &Lab, text: &str) {
    lab.files.put(env_file(), text);
    let changed = WatchEvent::SourceFileChanged(env_file());
    lab.workspace.watcher.send(&changed);
}

#[test]
fn an_import_shows_first_and_brings_only_what_was_chosen() {
    let lab = Lab::new([(dev(), environment(&[("LOG", "info"), ("URL", "old")]))]);
    lab.files.put(
        env_file(),
        "PORT=3000\nJWT_SECRET=s3\nURL=new\nLOG=info\nSKIP=1",
    );
    let session = lab.open();
    let found = preview(&session);
    let rows: Vec<_> = found
        .rows
        .iter()
        .map(|row| {
            (
                row.variable.name.as_str(),
                row.change,
                row.is_secret,
                row.variable.line,
            )
        })
        .collect();
    assert_eq!(
        rows,
        [
            ("PORT", Change::Added, false, 1),
            ("JWT_SECRET", Change::Added, true, 2),
            ("URL", Change::Changed, false, 3),
            ("LOG", Change::Same, false, 4),
            ("SKIP", Change::Added, false, 5),
        ]
    );
    assert!(session.document(&dev()).unwrap().summary.draft.is_none());
    let chosen = choose(&[("PORT", false), ("JWT_SECRET", true), ("URL", false)]);
    let summary = session
        .import(&dev(), &found, &chosen, &Actor::User)
        .unwrap();
    assert_eq!((summary.added, summary.changed), (2, 1));
    assert_eq!(
        shown(&session, &dev()),
        pairs(&[
            ("LOG", "info"),
            ("URL", "new"),
            ("PORT", "3000"),
            ("JWT_SECRET", "***")
        ])
    );
    assert!(matches!(save(&session), SaveOutcome::Saved { .. }));
    let (document, secrets) = lab.on_disk(&dev()).unwrap();
    assert_eq!(secrets[&slot("JWT_SECRET")].expose(), "s3");
    let written = serde_json::to_string(&document).unwrap();
    assert!(written.contains(r#""sources":[{"kind":"dotenv","path":".env"}]"#));
    assert_eq!(source_state(&session), [SourceState::UpToDate]);
    let imported = Event::Imported {
        source: DOTENV,
        file: pirap_domain::Redactor::default().redact(".env"),
        into: dev(),
        added: 2,
        changed: 1,
    };
    assert_eq!(lab.events()[0].1, imported);
}

#[test]
fn a_label_removed_in_the_import_is_not_asked_about_again() {
    let lab = Lab::new([(dev(), environment(&[]))]);
    lab.files.put(env_file(), "API_KEY=pk");
    let session = lab.open();
    let found = preview(&session);
    session
        .import(&dev(), &found, &choose(&[("API_KEY", false)]), &Actor::User)
        .unwrap();
    assert!(matches!(save(&session), SaveOutcome::Saved { .. }));
    assert_eq!(
        lab.on_disk(&dev()).unwrap().0.variables(),
        [pirap_domain::Variable {
            origin: pirap_domain::Origin::Imported(DOTENV),
            source: Some(".env".to_owned()),
            ..pirap_domain::Variable::plain(name("API_KEY"), "pk")
        }]
    );
}

#[test]
fn a_changed_file_is_told_until_it_is_read_and_saved() {
    let lab = Lab::new([(dev(), environment(&[]))]);
    lab.files.put(env_file(), "A=1\nB=1");
    let session = lab.open();
    let both = choose(&[("A", false), ("B", false)]);
    session
        .import(&dev(), &preview(&session), &both, &Actor::User)
        .unwrap();
    let _ = save(&session);
    assert_eq!(lab.workspace.watcher.source_files(), [env_file()]);

    change_env_file(&lab, "A=1\nB=1\n");
    assert_eq!(source_state(&session), [SourceState::UpToDate]);
    change_env_file(&lab, "A=2\nB=1\nC=1");
    assert_eq!(
        source_state(&session),
        [SourceState::Changed { variables: 2 }]
    );
    assert_eq!(shown(&session, &dev()), pairs(&[("A", "1"), ("B", "1")]));

    session
        .import(
            &dev(),
            &preview(&session),
            &choose(&[("A", false)]),
            &Actor::User,
        )
        .unwrap();
    assert_eq!(source_state(&session), [SourceState::UpToDate]);
    session.discard_draft(&dev(), &Actor::User).unwrap();
    assert_eq!(
        source_state(&session),
        [SourceState::Changed { variables: 2 }]
    );
    drop(session);
    let session = lab.open();
    assert_eq!(
        source_state(&session),
        [SourceState::Changed { variables: 2 }]
    );
    session
        .import(
            &dev(),
            &preview(&session),
            &choose(&[("A", false)]),
            &Actor::User,
        )
        .unwrap();
    let _ = save(&session);
    drop(session);
    assert_eq!(source_state(&lab.open()), [SourceState::UpToDate]);

    let session = lab.open();
    lab.files.remove(&env_file());
    session.refresh();
    assert_eq!(source_state(&session), [SourceState::Missing]);
    change_env_file(&lab, "not an assignment");
    assert!(matches!(
        source_state(&session)[..],
        [SourceState::Unreadable(_)]
    ));
}

#[test]
fn a_teammate_sees_no_badge_for_a_file_that_is_new_to_them() {
    let lab = Lab::new([(dev(), environment(&[]))]);
    lab.files.put(env_file(), "A=1");
    let session = lab.open();
    session
        .import(
            &dev(),
            &preview(&session),
            &choose(&[("A", false)]),
            &Actor::User,
        )
        .unwrap();
    let _ = save(&session);
    let shared = lab.on_disk(&dev()).unwrap().0;
    let teammate = Lab::new([(dev(), shared)]);
    teammate.files.put(env_file(), "A=another");
    let session = teammate.open();
    session.confirm_source(&dev(), ".env").unwrap();
    assert_eq!(source_state(&session), [SourceState::UpToDate]);
    change_env_file(&teammate, "A=changed");
    assert_eq!(
        source_state(&session),
        [SourceState::Changed { variables: 1 }]
    );
}

#[test]
fn a_section_of_a_file_is_remembered_with_it() {
    let lab = Lab::new([(dev(), environment(&[]))]);
    lab.files.put(env_file(), "[api]\nA=1\n[web]\nA=2");
    let session = lab.open();
    let all = preview(&session);
    let titles: Vec<_> = all
        .groups
        .iter()
        .map(|group| (group.title.as_deref(), group.variables))
        .collect();
    assert_eq!(titles, [(Some("api"), 1), (Some("web"), 1)]);
    assert_eq!(
        all.source.group.as_deref(),
        Some("api"),
        "the first until one is chosen"
    );
    let web = session
        .preview_import(&dev(), &DOTENV, &env_file(), Some("web"))
        .unwrap();
    session
        .import(&dev(), &web, &choose(&[("A", false)]), &Actor::User)
        .unwrap();
    let _ = save(&session);
    assert_eq!(shown(&session, &dev()), pairs(&[("A", "2")]));
    change_env_file(&lab, "[api]\nA=3\n[web]\nA=2");
    assert_eq!(source_state(&session), [SourceState::UpToDate]);
    change_env_file(&lab, "[api]\nA=3\n[web]\nA=5");
    assert_eq!(
        source_state(&session),
        [SourceState::Changed { variables: 1 }]
    );
}

#[test]
fn a_variable_that_left_its_source_is_named() {
    let lab = Lab::new([(dev(), environment(&[("TYPED", "1")]))]);
    lab.files.put(env_file(), "A=1\nB=$(date)");
    let session = lab.open();
    let found = preview(&session);
    assert_eq!(found.warnings.len(), 1);
    assert_eq!(found.warnings[0].reason, WarningReason::CommandKeptAsText);
    let both = choose(&[("A", false), ("B", false)]);
    session.import(&dev(), &found, &both, &Actor::User).unwrap();
    let other = std::path::PathBuf::from("/work/shop/.env.local");
    lab.files.put(&other, "C=1");
    let found = session
        .preview_import(&dev(), &DOTENV, &other, None)
        .unwrap();
    assert_eq!(found.gone, []);
    session
        .import(&dev(), &found, &choose(&[("C", false)]), &Actor::User)
        .unwrap();
    session.edit_variable(&dev(), set("TYPED", "2")).unwrap();
    lab.files.put(env_file(), "A=1\nB=$(date)\nTYPED=3");
    let taken_over = choose(&[("TYPED", false)]);
    session
        .import(&dev(), &preview(&session), &taken_over, &Actor::User)
        .unwrap();
    let _ = save(&session);
    change_env_file(&lab, "A=1");
    assert_eq!(preview(&session).gone, [name("TYPED"), name("B")]);
    assert_eq!(
        source_state(&session),
        [SourceState::Changed { variables: 2 }, SourceState::UpToDate]
    );
}

#[test]
fn an_export_without_secrets_holds_no_secret() {
    let mut document = environment(&[
        ("URL", "http://a"),
        ("API_KEY", "hidden-1"),
        ("NOTE", "has hidden-2 in it"),
        ("TOKEN", ""),
        ("OFF", "1"),
    ]);
    let variables = document.variables_mut().unwrap();
    variables[3].value = pirap_domain::VariableValue::Secret;
    variables[4].enabled = false;
    let lab = Lab::new([(dev(), document), (staging(), environment(&[]))]);
    lab.put_secret(&dev(), "TOKEN", "hidden-2");
    lab.put_secret(&staging(), "PASSWORD", "hidden-3");
    lab.put_local(&dev(), "ORDER", "7");
    lab.put_local(&dev(), "COPY", "hidden-3");
    let session = lab.open();
    session
        .edit_variable(&dev(), set("URL", "http://b"))
        .unwrap();
    let to = Path::new("/out/dev.env");
    let export = |secrets| session.export(&dev(), ExportFormat::Dotenv, secrets, to, &Actor::User);
    let preview = session
        .preview_export(&dev(), ExportFormat::Dotenv, SecretsInExport::LeaveEmpty)
        .unwrap();
    assert_eq!(export(SecretsInExport::LeaveEmpty).unwrap(), preview);
    let kinds: Vec<_> = preview
        .rows
        .iter()
        .map(|row| (row.name.as_str(), row.sensitivity))
        .collect();
    assert_eq!(
        kinds,
        [
            ("URL", Sensitivity::Plain),
            ("API_KEY", Sensitivity::LooksSecret),
            ("NOTE", Sensitivity::LooksSecret),
            ("TOKEN", Sensitivity::Secret),
            ("OFF", Sensitivity::Plain),
            ("COPY", Sensitivity::LooksSecret),
            ("ORDER", Sensitivity::Plain),
        ]
    );
    assert_eq!(preview.secrets(), 4);
    let off = LeftOut {
        name: name("OFF"),
        reason: LeftOutReason::SwitchedOff,
    };
    assert_eq!(preview.left_out, [off]);
    let text = lab.files.text(to).unwrap();
    assert_eq!(
        text,
        "URL=http://b\nAPI_KEY=\nNOTE=\nTOKEN=\nCOPY=\nORDER=7\n"
    );
    assert_eq!(lab.files.last_readers(), Some(FileReaders::AsTheUserSet));
    export(SecretsInExport::Write).unwrap();
    assert_eq!(lab.files.last_readers(), Some(FileReaders::OnlyTheOwner));
    let text = lab.files.text(to).unwrap();
    assert!(text.contains("API_KEY=hidden-1\n") && text.contains("TOKEN=hidden-2\n"));
    assert!(!lab.history_text().contains("hidden"));

    let events = lab.events().len();
    let full = ExternalFileError::DiskFull;
    lab.files.fail_next(full.clone());
    assert_eq!(
        export(SecretsInExport::Write),
        Err(SessionError::ExternalFile(full))
    );
    assert_eq!(lab.events().len(), events);
}

#[test]
fn an_import_needs_an_environment_that_is_open() {
    let lab = Lab::new([(dev(), environment(&[]))]);
    lab.files.put(env_file(), "API_KEY=pk");
    let session = lab.open();
    let found = preview(&session);
    let other = staging();
    let chosen = choose(&[("API_KEY", false)]);
    let imported = session.import(&other, &found, &chosen, &Actor::User);
    assert_eq!(imported, Err(SessionError::NotOpen(other)));
    assert!(preview(&session).rows[0].is_secret, "nothing is remembered");
    assert!(lab.events().is_empty());
}

#[test]
fn a_file_can_be_read_before_there_is_an_environment() {
    let lab = Lab::new([]);
    lab.files.put(env_file(), "PORT=3000\nJWT_SECRET=s3");
    let session = lab.open();
    let found = session
        .preview_first_import(&DOTENV, &env_file(), None)
        .unwrap();
    let changes: Vec<_> = found.rows.iter().map(|row| row.change).collect();
    assert_eq!(changes, [Change::Added, Change::Added]);
    assert!(found.rows[1].is_secret);
    assert!(found.gone.is_empty());
    assert!(session.overview().environments.is_empty());
}

#[test]
fn the_overview_counts_the_sources_that_changed() {
    let lab = Lab::new([(dev(), environment(&[]))]);
    lab.files.put(env_file(), "PORT=3000");
    let session = lab.open();
    let changed = || session.overview().environments[0].changed_sources;
    let found = preview(&session);
    let chosen = choose(&[("PORT", false)]);
    session
        .import(&dev(), &found, &chosen, &Actor::User)
        .unwrap();
    assert!(matches!(save(&session), SaveOutcome::Saved { .. }));
    assert_eq!(changed(), 0);
    change_env_file(&lab, "PORT=4000");
    assert_eq!(changed(), 1);
    change_env_file(&lab, "PORT=3000");
    assert_eq!(changed(), 0);
}

fn environment_with_source(path: &str) -> Document {
    let mut document = environment(&[("A", "1")]);
    let Document::Environment(environment) = &mut document else {
        panic!("an environment");
    };
    environment.sources.push(ImportSource {
        kind: DOTENV,
        path: path.to_owned(),
        group: None,
        extra: Default::default(),
    });
    document
}

#[test]
fn a_source_named_by_a_repository_is_not_read_before_the_user_confirms_it() {
    let path = "../private/.env";
    let private = env_file().parent().unwrap().join(path);
    let lab = Lab::new([
        (dev(), environment_with_source(path)),
        (staging(), environment_with_source(".env")),
    ]);
    let session = lab.open();
    let reads = || lab.files.reads_of(&private);
    session.refresh();
    change_env_file(&lab, "A=1");
    assert_eq!(source_state(&session), [SourceState::Unconfirmed]);
    assert_eq!((reads(), lab.workspace.watcher.source_files()), (0, vec![]));

    let sources = session.document(&dev()).unwrap().sources;
    lab.take_notices();
    session.confirm_source(&dev(), &sources[0].key).unwrap();
    assert_eq!(source_state(&session), [SourceState::Missing]);
    assert_eq!(reads(), 1);
    assert_eq!(lab.workspace.watcher.source_files(), vec![private]);
    assert!(lab.take_notices().contains(&Notice::SourcesChanged));
    let other = session.document(&staging()).unwrap().sources;
    assert_eq!(other[0].state, SourceState::Unconfirmed);

    let unknown = session.confirm_source(&dev(), ".env");
    assert_eq!(unknown, Err(SessionError::NoSuchSource(dev())));
    drop(session);
    let session = lab.open();
    assert_eq!(source_state(&session), [SourceState::Missing]);
}

#[test]
fn only_an_import_by_the_user_confirms_its_source() {
    let client = pirap_domain::history::ClientName::parse("Claude Code").unwrap();
    let mcp = Actor::Mcp { client };
    for (actor, state) in [
        (Actor::User, SourceState::UpToDate),
        (mcp, SourceState::Unconfirmed),
    ] {
        let lab = Lab::new([(dev(), environment(&[]))]);
        lab.files.put(env_file(), "A=1");
        let session = lab.open();
        let found = preview(&session);
        let chosen = choose(&[("A", false)]);
        session.import(&dev(), &found, &chosen, &actor).unwrap();
        assert_eq!(source_state(&session), [state]);
    }
}

#[test]
fn an_import_is_refused_when_the_answer_cannot_be_kept() {
    let store = Arc::new(MemoryApp::default());
    let lab = Lab::with_store(store.clone(), [(dev(), environment(&[]))]);
    lab.files.put(env_file(), "A=1\nAPI_KEY=pk");
    let session = lab.open();
    let found = preview(&session);
    let error = AppStoreError::BrokenSettings {
        path: "confirmed-sources.yaml".into(),
        problem: SettingsProblem::NewerFormat {
            needed: FormatVersion::CURRENT,
        },
    };
    store.refuse_answers(Some(error.clone()));
    for row in [("A", false), ("API_KEY", false)] {
        let refused = session.import(&dev(), &found, &choose(&[row]), &Actor::User);
        assert_eq!(refused, Err(SessionError::App(error.clone())));
        assert_eq!(session.document(&dev()).unwrap().summary.draft, None);
    }
}

#[test]
fn a_confirmed_source_that_leads_outside_is_not_called_missing() {
    let lab = Lab::new([(dev(), environment(&[]))]);
    lab.files.put(env_file(), "A=1");
    let session = lab.open();
    session
        .import(
            &dev(),
            &preview(&session),
            &choose(&[("A", false)]),
            &Actor::User,
        )
        .unwrap();
    let outside = ExternalFileError::OutsideWorkspace(env_file());
    lab.files.fail_next(outside.clone());
    change_env_file(&lab, "A=2");
    assert_eq!(
        source_state(&session),
        [SourceState::Unreadable(SourceProblem::ExternalFile(
            outside
        ))]
    );
}

#[test]
fn an_imported_value_wins_over_a_script_value() {
    for is_secret in [false, true] {
        let lab = Lab::new([(dev(), environment(&[("a", "one")]))]);
        lab.put_local(&dev(), "a", "from-script-9");
        lab.files.put(env_file(), "a=one");
        let session = lab.open();
        let found = preview(&session);
        let chosen = choose(&[("a", is_secret)]);
        session
            .import(&dev(), &found, &chosen, &Actor::User)
            .unwrap();
        let row = session.document(&dev()).unwrap().rows.remove(0);
        assert!(!row.is_from_script, "{row:?}");
    }
}
