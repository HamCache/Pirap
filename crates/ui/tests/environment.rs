mod common;

use std::path::PathBuf;

use common::{Fakes, Opened, open};
use gpui_kit::TestAppContext;
use pirap_application::session::NewName;
use pirap_domain::history::ExportFormat;
use pirap_domain::{ImportKind, SecretValue, Settings};
use pirap_ui::dev::states::{dev, environment, exporting, importing, variable};
use pirap_ui::model::{
    Command, EnvironmentModel, ImportProblem, ImportReason, Imported, Kept, Menu, NewVariable,
    Shown, VariableEdit, VariableKind,
};

const HIDDEN: &str = "••••••••••••";
const API_TOKEN: usize = 3;

fn set(app: &mut Opened<'_>, model: EnvironmentModel) {
    let screen = app
        .shell
        .read_with(app.cx, |shell, _| shell.environment.clone());
    app.cx.update(|window, cx| {
        screen.update(cx, |screen, cx| screen.set(model, window, cx));
    });
    app.settle();
}

fn revealed() -> EnvironmentModel {
    let mut model = dev();
    model.rows[API_TOKEN].value = Shown::Revealed(SecretValue::new("demo-token-not-real"));
    model
}

#[gpui_kit::test]
fn a_secret_shows_only_after_asking_and_hides_when_leaving(cx: &mut TestAppContext) {
    let mut app = open(&Fakes::default(), Settings::default(), cx);
    app.show("env-list");
    let hidden = app.texts().iter().filter(|text| *text == HIDDEN).count();
    assert_eq!(hidden, 4);
    let sent = app.sent();
    app.click(("reveal", API_TOKEN));
    assert_eq!(
        sent.take(),
        [Command::RevealSecret {
            document: environment("dev"),
            name: variable("api_token"),
        }]
    );
    set(&mut app, revealed());
    assert!(app.says("demo-token-not-real"));
    app.click(("reveal", API_TOKEN));
    assert!(!app.says("demo-token-not-real"));
    assert_eq!(sent.take(), []);

    set(&mut app, revealed());
    app.click(("menu", Menu::History as usize));
    app.click(("menu", Menu::Environment as usize));
    assert!(!app.says("demo-token-not-real"));
}

#[gpui_kit::test]
fn copying_says_so_for_a_moment(cx: &mut TestAppContext) {
    let mut app = open(&Fakes::default(), Settings::default(), cx);
    app.show("env-list");
    let sent = app.sent();
    app.click(("copy", API_TOKEN));
    assert_eq!(
        sent.take(),
        [Command::CopyVariable {
            document: environment("dev"),
            name: variable("api_token"),
        }]
    );
    let screen = app
        .shell
        .read_with(app.cx, |shell, _| shell.environment.clone());
    screen.update(app.cx, |screen, cx| {
        screen.copied(variable("api_token"), true, cx);
    });
    app.settle();
    assert!(app.says("Copied"));
    app.cx
        .executor()
        .advance_clock(std::time::Duration::from_secs(3));
    app.settle();
    assert!(!app.says("Copied"));
}

#[gpui_kit::test]
fn a_value_is_edited_in_place(cx: &mut TestAppContext) {
    let mut app = open(&Fakes::default(), Settings::default(), cx);
    app.show("env-list");
    let sent = app.sent();
    let edit = |name: &str, edit| Command::EditVariable {
        document: environment("dev"),
        name: variable(name),
        edit,
    };
    app.click(("variable-value", 0_usize));
    app.replace("http://localhost:4000");
    app.press("enter");
    assert_eq!(
        sent.take(),
        [edit(
            "base_url",
            VariableEdit::Value(SecretValue::new("http://localhost:4000"))
        )]
    );

    app.click(("variable-value", 0_usize));
    app.replace("thrown away");
    app.press("escape");
    assert_eq!(sent.take(), []);
    assert!(app.says("http://localhost:3000"));

    app.click(("variable-value", API_TOKEN));
    app.press("enter");
    assert_eq!(sent.take(), [], "an untouched secret keeps its value");

    app.click(("variable-name", 0_usize));
    app.replace("order_id");
    app.press("enter");
    assert_eq!(sent.take(), [], "two variables cannot share a name");
    app.replace("api_url");
    app.press("enter");
    assert_eq!(
        sent.take(),
        [edit("base_url", VariableEdit::Rename(variable("api_url")))]
    );
}

#[gpui_kit::test]
fn a_new_variable_needs_a_free_name(cx: &mut TestAppContext) {
    let mut app = open(&Fakes::default(), Settings::default(), cx);
    app.show("env-list");
    let sent = app.sent();
    app.click("add-variable");
    app.write("base_url");
    app.press("enter");
    assert_eq!(sent.take(), []);
    app.replace("region");
    app.press("tab");
    app.write("asia");
    app.press("enter");
    assert_eq!(
        sent.take(),
        [Command::AddVariable {
            document: environment("dev"),
            variable: NewVariable {
                name: variable("region"),
                value: SecretValue::new("asia"),
            },
        }]
    );
}

#[gpui_kit::test]
fn save_works_only_when_there_is_a_draft(cx: &mut TestAppContext) {
    let mut app = open(&Fakes::default(), Settings::default(), cx);
    app.show("env-list");
    let sent = app.sent();
    app.click("save");
    assert_eq!(sent.take(), []);
    app.show("env-edit");
    assert!(app.says("Draft, 1 edit"));
    sent.take();
    app.click("save");
    assert_eq!(sent.take(), [Command::SaveEnvironment(environment("dev"))]);
}

#[gpui_kit::test]
fn a_value_from_a_script_can_be_moved_to_the_environment(cx: &mut TestAppContext) {
    let mut app = open(&Fakes::default(), Settings::default(), cx);
    app.show("env-list");
    assert!(!app.has(("save-local", 0_usize)));
    let sent = app.sent();
    app.click(("save-local", 1_usize));
    assert_eq!(
        sent.take(),
        [Command::SaveLocalValue {
            document: environment("dev"),
            name: variable("order_id"),
        }]
    );
}

#[gpui_kit::test]
fn the_warning_hides_the_value_and_sends_the_answer(cx: &mut TestAppContext) {
    let mut app = open(&Fakes::default(), Settings::default(), cx);
    app.show("env-leak");
    let in_modal = |app: &mut Opened<'_>, wanted: &str| {
        app.cx.update(|window, _| {
            gpui_kit::base::test_support::texts(window)
                .iter()
                .any(|text| text.text() == wanted && text.path().contains(&"guarded".into()))
        })
    };
    assert!(in_modal(&mut app, HIDDEN));
    assert!(!in_modal(&mut app, "demo-stripe-not-real"));
    app.click(("reveal-guarded", 0_usize));
    assert!(in_modal(&mut app, "demo-stripe-not-real"));

    let answer = |kept| Command::AnswerGuard {
        document: environment("dev"),
        kept,
    };
    let sent = app.sent();
    app.click("save-as-it-is");
    assert_eq!(sent.take(), [answer(Kept::AsTyped)]);
    app.click(("not-secret", 0_usize));
    assert!(!app.has("save-as-it-is"));
    assert!(app.says("Saved as it is. Pirap won't warn about this value again."));
    app.click("label-and-save");
    assert_eq!(
        sent.take(),
        [answer(Kept::Decided {
            not_secret: vec![0],
        })]
    );
}

#[gpui_kit::test]
fn each_saved_notice_says_what_happened(cx: &mut TestAppContext) {
    let mut app = open(&Fakes::default(), Settings::default(), cx);
    app.show("env-moved");
    assert!(app.says("Saved. stripe_key is now labelled secret."));
    assert!(!app.says("demo-stripe-not-real"));
    app.show("env-asis");
    assert!(
        app.says(
            "Saved. The value is in YAML as you typed it. Pirap will warn you again next time."
        )
    );
}

#[gpui_kit::test]
fn an_import_shows_the_rows_and_sends_each_choice(cx: &mut TestAppContext) {
    let mut app = open(&Fakes::default(), Settings::default(), cx);
    app.show("env-import");
    for text in ["New", "Changed", "Same", "Import 3 variables"] {
        assert!(app.says(text), "{text}");
    }
    assert!(!app.says("demo-jwt-not-real"));
    let sent = app.sent();
    app.click(("choose-imported", 0_usize));
    app.click(("label-imported", 0_usize));
    app.click(("choose-imported", 3_usize));
    let (port, log) = (variable("PORT"), variable("RUST_LOG"));
    assert_eq!(
        sent.take(),
        [
            Command::ChooseImported {
                name: port.clone(),
                is_chosen: false
            },
            Command::LabelImported {
                name: port,
                is_secret: true
            },
            Command::ChooseImported {
                name: log,
                is_chosen: true
            },
        ]
    );
    app.click("leave-import");
    assert_eq!(sent.take(), [Command::LeaveImport]);
}

#[gpui_kit::test]
fn a_file_is_read_only_after_it_is_chosen(cx: &mut TestAppContext) {
    let mut app = open(&Fakes::default(), Settings::default(), cx);
    app.show("env-import");
    let sent = app.sent();
    app.click("choose-file");
    assert!(app.cx.did_prompt_for_paths());
    assert_eq!(sent.take(), []);
    app.cx
        .simulate_path_prompt_response(|_| Some(vec![PathBuf::from("/other/.env.local")]));
    app.settle();
    assert_eq!(
        sent.take(),
        [Command::ReadImport {
            document: Some(environment("dev")),
            kind: ImportKind::Dotenv,
            file: Some(PathBuf::from("/other/.env.local")),
            service: None,
        }]
    );
}

#[gpui_kit::test]
fn every_import_problem_has_its_own_words(cx: &mut TestAppContext) {
    let mut app = open(&Fakes::default(), Settings::default(), cx);
    app.show("env-error");
    assert!(app.says("Can't read line 7 of .env"));
    let reasons = [
        ImportReason::UnclosedQuote,
        ImportReason::UnclosedCommand,
        ImportReason::TextAfterQuote,
        ImportReason::EndsEarly,
        ImportReason::Syntax,
        ImportReason::WrongType,
        ImportReason::TooManyAliases,
        ImportReason::NoServices,
        ImportReason::Unreadable,
        ImportReason::NotThisFormat,
        ImportReason::NotAPair,
        ImportReason::TooLarge,
        ImportReason::TooDeep,
        ImportReason::NotText,
        ImportReason::Missing,
        ImportReason::NoPermission,
    ];
    let mut seen = std::collections::BTreeSet::new();
    for reason in reasons {
        set(
            &mut app,
            importing(Imported::Problem(ImportProblem { line: None, reason })),
        );
        assert!(app.says("Can't read .env"), "{reason:?}");
        seen.insert(app.texts());
    }
    assert_eq!(seen.len(), reasons.len());
}

#[gpui_kit::test]
fn an_export_says_what_the_file_will_hold(cx: &mut TestAppContext) {
    let mut app = open(&Fakes::default(), Settings::default(), cx);
    app.show("env-export");
    assert!(app.says("No secrets or likely credentials found"));
    assert!(!app.has("export-secrets"));

    app.show("env-export-secret");
    assert!(app.says("This file will hold no credentials"));
    assert!(!app.says("Real value"));
    assert!(app.says("Likely credential"));
    let sent = app.sent();
    app.pick("export-secrets", 1);
    let prepare = |format, with_secrets| Command::PrepareExport {
        document: environment("dev"),
        format,
        with_secrets,
    };
    assert_eq!(sent.take(), [prepare(ExportFormat::Dotenv, true)]);
    set(&mut app, exporting(true, None));
    assert!(app.says("This file will hold 5 real credentials, unencrypted"));
    assert_eq!(
        app.texts()
            .iter()
            .filter(|text| *text == "Real value")
            .count(),
        5
    );
    assert!(app.says("Save with secrets…"));

    app.pick("export-format", 2);
    assert_eq!(sent.take(), [prepare(ExportFormat::Postman, true)]);
    let mut model = exporting(true, None);
    if let Some(export) = &mut model.export {
        export.format = ExportFormat::Postman;
    }
    set(&mut app, model);
    assert!(app.says("Will be written to dev.postman_environment.json"));
    app.click("choose-destination");
    assert!(app.cx.did_prompt_for_new_path());
    app.cx
        .simulate_new_path_selection(|folder| Some(folder.join("copy.json")));
    app.settle();
    let home = std::env::home_dir().unwrap_or_default();
    assert_eq!(
        sent.take(),
        [Command::Export {
            document: environment("dev"),
            format: ExportFormat::Postman,
            with_secrets: true,
            file: home.join("Downloads/copy.json"),
        }]
    );
}

#[gpui_kit::test]
fn a_failed_export_keeps_the_dialog(cx: &mut TestAppContext) {
    let mut app = open(&Fakes::default(), Settings::default(), cx);
    app.show("env-export-error");
    assert!(app.says("Can't write dev.env"));
    assert!(app.says("Choose another place…"));
    let sent = app.sent();
    app.click("choose-destination");
    app.cx.simulate_new_path_selection(|_| None);
    app.settle();
    assert_eq!(sent.take(), []);
    assert!(app.has("modal-panel"));
    set(&mut app, exporting(false, None));
    assert!(!app.says("Can't write dev.env"));
}

#[gpui_kit::test]
fn an_empty_workspace_offers_the_files_it_found(cx: &mut TestAppContext) {
    let mut app = open(&Fakes::default(), Settings::default(), cx);
    app.show("env-empty");
    assert!(app.says("No environments yet"));
    assert_eq!(
        app.label("environment"),
        "Active environment: No environment"
    );
    let sent = app.sent();
    app.click("import-found");
    assert_eq!(
        sent.take(),
        [Command::ReadImport {
            document: None,
            kind: ImportKind::Dotenv,
            file: Some(PathBuf::from("/work/axum-shop/.env")),
            service: None,
        }]
    );
}

#[gpui_kit::test]
fn a_new_environment_needs_a_good_and_free_name(cx: &mut TestAppContext) {
    let mut app = open(&Fakes::default(), Settings::default(), cx);
    app.show("env-list");
    let sent = app.sent();
    app.click("new-environment");
    app.press("enter");
    assert!(app.says("Enter a name"));
    app.write("...");
    app.press("enter");
    assert!(app.says("This cannot be a file name. Use a letter or a number."));
    app.replace("DEV");
    app.press("enter");
    assert!(app.says("This name is in use"));
    app.press("escape");
    assert!(app.has("new-environment"));
    app.click("new-environment");
    app.write("ทดสอบ");
    app.press("enter");
    let name = NewName::parse("ทดสอบ").expect("the name is valid");
    assert_eq!(sent.take(), [Command::CreateEnvironment(name)]);
}

#[gpui_kit::test]
fn looking_at_an_environment_does_not_make_it_active(cx: &mut TestAppContext) {
    let mut app = open(&Fakes::default(), Settings::default(), cx);
    app.show("env-list");
    let sent = app.sent();
    app.click(("environment", 1_usize));
    assert_eq!(
        sent.take(),
        [Command::ShowEnvironment(environment("staging"))]
    );
    let mut model = dev();
    model.shown = Some(environment("staging"));
    set(&mut app, model);
    app.click("use-environment");
    app.pick("environment", 2);
    app.pick("environment", 3);
    assert_eq!(
        sent.take(),
        [
            Command::UseEnvironment(Some(environment("staging"))),
            Command::UseEnvironment(Some(environment("production"))),
            Command::UseEnvironment(None),
        ]
    );
}

#[gpui_kit::test]
fn a_long_list_draws_only_what_is_seen(cx: &mut TestAppContext) {
    let mut app = open(&Fakes::default(), Settings::default(), cx);
    app.show("env-list");
    let mut model = dev();
    let row = model.rows[0].clone();
    model.rows = (0..5000)
        .map(|index| {
            let mut row = row.clone();
            row.name = variable(&format!("name_{index}"));
            row.kind = VariableKind::Normal;
            row
        })
        .collect();
    set(&mut app, model);
    assert!(app.says("name_0"));
    let drawn = app
        .texts()
        .iter()
        .filter(|text| text.starts_with("name_"))
        .count();
    assert!((5..40).contains(&drawn), "{drawn}");
    assert!(app.has("add-variable"));
}
