mod common;

use std::path::PathBuf;

use common::shop::{Shop, dev as dev_file, env_file, pairs, staging, values};
use common::{Fakes, Opened, open};
use gpui_kit::{ElementId, TestAppContext, px, size};
use pirap_application::session::NewName;
use pirap_domain::history::ExportFormat;
use pirap_domain::{ImportKind, SecretValue, Settings};
use pirap_ui::dev::states::{environment, variable};
use pirap_ui::screens::environment::model::{
    Change, Edit, EnvironmentModel, ImportProblem, ImportReason, Imported, Kept, NewVariable,
    Shown, VariableEdit, VariableKind,
};
use pirap_ui::screens::environment::states::{dev, exporting, guarded, importing};
use pirap_ui::shared::variables::AnswersVariables as _;
use pirap_ui::shared::{Command, Menu};

const HIDDEN: &str = "••••••••••••";
const API_TOKEN: usize = 3;
const IN_THE_FILE: &str = "http://localhost:3000";
const TYPED: &str = "http://localhost:4000";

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

fn is_guarded(app: &mut Opened<'_>, wanted: &str) -> bool {
    app.cx.update(|window, _| {
        gpui_kit::base::test_support::texts(window)
            .iter()
            .any(|text| text.text() == wanted && text.path().contains(&"guarded".into()))
    })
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
    let edit = |name: &str, edit| {
        Command::Edit(Edit {
            document: environment("dev"),
            place: None,
            change: Change::Variable {
                name: variable(name),
                edit,
            },
        })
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
        [Command::Edit(Edit {
            document: environment("dev"),
            place: None,
            change: Change::Add(NewVariable {
                name: variable("region"),
                value: SecretValue::new("asia"),
            }),
        })]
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
    assert!(is_guarded(&mut app, HIDDEN));
    assert!(!is_guarded(&mut app, "demo-stripe-not-real"));
    app.click(("reveal-guarded", 0_usize));
    assert!(is_guarded(&mut app, "demo-stripe-not-real"));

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
        ImportReason::OutsideWorkspace,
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
fn enter_never_writes_real_credentials(cx: &mut TestAppContext) {
    let mut app = open(&Fakes::default(), Settings::default(), cx);
    app.show("env-export-all");
    let sent = app.sent();
    app.press("enter");
    app.settle();
    assert!(!app.cx.did_prompt_for_new_path());
    assert_eq!(sent.take(), [Command::LeaveExport]);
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
    let add = app.find("add-variable").bounds();
    let window = app.cx.update(|window, _| window.viewport_size());
    assert!(add.bottom() < window.height, "{add:?}");
}

#[gpui_kit::test]
fn the_values_start_where_their_header_starts(cx: &mut TestAppContext) {
    let shop = Shop::usual();
    let mut app = shop.open(Menu::Environment, cx);
    app.cx.simulate_resize(size(px(900.), px(624.)));
    app.settle();
    let starts = app.cx.update(|window, _| {
        let shown = gpui_kit::base::test_support::texts(window);
        ["Value", "http://localhost:3000"].map(|wanted| {
            let found = shown.iter().find(|text| text.text() == wanted);
            found.expect("the text is shown").bounds().left()
        })
    });
    assert!((starts[0] - starts[1]).abs() < px(2.), "{starts:?}");
}

#[gpui_kit::test]
fn an_edit_is_a_draft_until_it_is_saved(cx: &mut TestAppContext) {
    let shop = Shop::usual();
    let mut app = shop.open(Menu::Environment, cx);
    app.write_value(0, "http://localhost:4000");
    app.click("add-variable");
    app.write("region");
    app.press("tab");
    app.write("asia");
    app.press("enter");
    app.click(("variable-name", 1_usize));
    app.replace("RUST_LOG");
    app.press("enter");
    assert!(app.says("Draft, 4 edits"));
    assert!(shop.has_draft("main", &dev_file()));
    assert_eq!(shop.on_disk(&dev_file())[0].1, "http://localhost:3000");
    app.click("save");
    assert!(!app.says("Draft, 4 edits"));
    assert_eq!(
        shop.on_disk(&dev_file()),
        pairs(&[
            ("base_url", "http://localhost:4000"),
            ("RUST_LOG", "info"),
            ("api_token", "secret"),
            ("region", "asia"),
        ])
    );
    assert!(!shop.has_draft("main", &dev_file()));
}

#[gpui_kit::test]
fn a_variable_called_name_has_no_mark_when_only_the_environment_has_a_new_name(
    cx: &mut TestAppContext,
) {
    let called = |new_name: &str| {
        let mut document = values(&[("name", "shop"), ("base_url", "http://localhost:3000")]);
        if let pirap_domain::Document::Environment(environment) = &mut document {
            environment.name = new_name.to_owned();
        }
        document
    };
    let shop = Shop::with([(dev_file(), called("Local"))]);
    let mut app = shop.open(Menu::Environment, cx);
    app.write_value(1, "http://localhost:4000");
    shop.edit_outside(&dev_file(), called("On this Mac"));
    app.settle();
    assert!(app.has(("edited", 1_usize)));
    assert!(!app.has(("edited", 0_usize)));
    app.write_value(0, "store");
    assert!(app.has(("edited", 0_usize)));
}

#[gpui_kit::test]
fn a_secret_is_read_from_its_file_only_when_asked(cx: &mut TestAppContext) {
    let shop = Shop::usual();
    let mut app = shop.open(Menu::Environment, cx);
    assert!(!app.says("demo-token-not-real"));
    app.click(("reveal", 2_usize));
    assert!(app.says("demo-token-not-real"));
    app.click(("reveal", 2_usize));
    assert!(!app.says("demo-token-not-real"));
    app.click(("copy", 0_usize));
    let plain = app.clipboard();
    assert_eq!(plain.as_deref(), Some("http://localhost:3000"));
    let clipboard = shop.fakes.clipboard.clone();
    assert_eq!(clipboard.copied(), []);
    app.click(("copy", 2_usize));
    assert!(app.says("Copied"));
    assert_eq!(
        clipboard.copied(),
        [SecretValue::new("demo-token-not-real")]
    );
    assert_eq!(app.clipboard(), plain);
    let history = format!("{:?}", shop.workspace.history.written());
    assert!(history.contains("SecretViewed"));
    assert!(!history.contains("demo-token"));
}

#[gpui_kit::test]
fn a_secret_that_is_not_on_this_mac_says_so(cx: &mut TestAppContext) {
    let shop = Shop::usual();
    let mut document = values(&[]);
    if let pirap_domain::Document::Environment(environment) = &mut document {
        let missing = pirap_domain::Variable::secret(variable("payment_key"));
        environment.variables.push(missing);
    }
    let mut app = shop.open(Menu::Environment, cx);
    shop.edit_outside(&staging(), document);
    app.click(("environment", 1_usize));
    assert!(app.says("payment_key"));
    assert!(app.says("No value on this Mac"));
    assert!(!app.has(("reveal", 0_usize)));
    assert!(!app.has(("copy", 0_usize)));
}

#[gpui_kit::test]
fn a_likely_secret_is_kept_out_of_the_yaml(cx: &mut TestAppContext) {
    let shop = Shop::usual();
    let mut app = shop.open(Menu::Environment, cx);
    let key = "sk_live_51demoNOTREAL00000000";
    app.click("add-variable");
    app.write("stripe_key");
    app.press("tab");
    app.write(key);
    app.press("enter");
    app.click("save");
    assert!(app.has("label-and-save"));
    assert_eq!(shop.on_disk(&dev_file()).len(), 3);
    app.click("label-and-save");
    assert!(!app.has("modal-panel"));
    assert!(app.says("Saved. stripe_key is now labelled secret."));
    assert!(
        shop.on_disk(&dev_file())
            .contains(&("stripe_key".into(), "secret".into()))
    );
    assert_eq!(
        shop.secret_on_disk(&dev_file(), "stripe_key"),
        Some(SecretValue::new(key))
    );
}

#[gpui_kit::test]
fn an_import_is_read_chosen_and_brought_in(cx: &mut TestAppContext) {
    let shop = Shop::usual();
    let file = "PORT=3000\nJWT_SECRET=demo-jwt-not-real\nLOG=debug\nSKIP=$(date)";
    shop.fakes.files.put(env_file(), file);
    let mut app = shop.open(Menu::Environment, cx);
    app.click("import");
    assert!(app.says("Import 4 variables"));
    assert!(app.says("1 line needs a look"));
    app.click(("choose-imported", 3_usize));
    app.click("import-chosen");
    assert!(!app.has("import-chosen"));
    assert!(!app.says("demo-jwt-not-real"));
    assert_eq!(shop.on_disk(&dev_file())[1].1, "info");
    app.click("save");
    assert_eq!(
        shop.on_disk(&dev_file()),
        pairs(&[
            ("base_url", "http://localhost:3000"),
            ("LOG", "debug"),
            ("api_token", "secret"),
            ("PORT", "3000"),
            ("JWT_SECRET", "secret"),
        ])
    );
    shop.change_env_file("PORT=4000\nJWT_SECRET=demo-jwt-not-real\nLOG=debug");
    app.settle();
    assert!(app.has("review"));
    app.click("review");
    assert!(app.says("Import 1 variable"));
    app.click("leave-import");
    app.click("later");
    assert!(!app.has("review"));
}

#[gpui_kit::test]
fn a_compose_file_is_read_one_service_at_a_time(cx: &mut TestAppContext) {
    let shop = Shop::usual();
    let file = "[api]\nPORT=3000\n[worker]\nQUEUE=jobs\nTRIES=3";
    shop.fakes.files.put(env_file(), file);
    let mut app = shop.open(Menu::Environment, cx);
    app.click("import");
    assert_eq!(app.label("import-service"), "Service: api");
    assert!(app.says("Import 1 variable"));
    app.pick("import-service", 1);
    assert_eq!(app.label("import-service"), "Service: worker");
    assert!(app.says("QUEUE"));
    assert!(!app.says("PORT"));
    assert!(app.says("Import 2 variables"));
}

#[gpui_kit::test]
fn a_mended_file_is_read_again_when_the_window_is_active(cx: &mut TestAppContext) {
    let shop = Shop::usual();
    shop.fakes.files.put(env_file(), "PORT=3000\noops");
    let mut app = shop.open(Menu::Environment, cx);
    app.click("import");
    assert!(app.says("Can't read line 2 of .env"));
    app.cx.deactivate_window();
    shop.fakes.files.put(env_file(), "PORT=3000");
    app.cx.update(|window, _| window.activate_window());
    app.settle();
    assert!(app.says("Import 1 variable"));
}

#[gpui_kit::test]
fn an_import_closes_when_another_environment_is_shown(cx: &mut TestAppContext) {
    let shop = Shop::usual();
    shop.fakes.files.put(env_file(), "PORT=4000");
    let mut app = shop.open(Menu::Environment, cx);
    app.click("import");
    assert!(app.has("import-chosen"));
    app.click(("environment", 1_usize));
    assert!(!app.has("import-chosen"));
    assert!(app.says("https://staging.test"));
}

#[gpui_kit::test]
fn an_import_that_leads_outside_the_workspace_says_so(cx: &mut TestAppContext) {
    use pirap_application::ports::ExternalFileError;
    let shop = Shop::usual();
    let mut app = shop.open(Menu::Environment, cx);
    let refused = ExternalFileError::OutsideWorkspace(env_file());
    shop.fakes.files.fail_next(refused);
    app.click("import");
    assert!(app.says("Can't read .env"));
    let reason = "A link in the workspace leads to a file outside it.";
    assert!(app.texts().iter().any(|text| text.starts_with(reason)));
}

#[gpui_kit::test]
fn a_first_import_makes_an_environment(cx: &mut TestAppContext) {
    let shop = Shop::with([]).finds(ImportKind::Dotenv, env_file());
    shop.fakes.files.put(env_file(), "PORT=3000");
    let mut app = shop.open(Menu::Environment, cx);
    app.click("import-found");
    app.click("import-chosen");
    app.click("save");
    assert_eq!(shop.on_disk(&dev_file()), pairs(&[("PORT", "3000")]));
    assert!(app.has(("environment", 0_usize)));
}

#[gpui_kit::test]
fn an_export_writes_one_file_and_says_what_it_holds(cx: &mut TestAppContext) {
    let shop = Shop::usual();
    let mut app = shop.open(Menu::Environment, cx);
    app.click("export");
    assert!(app.says("This file will hold no credentials"));
    let failure = pirap_application::ports::ExternalFileError::DiskFull;
    shop.fakes.files.fail_next(failure);
    app.click("choose-destination");
    app.cx
        .simulate_new_path_selection(|_| Some("/out/dev.env".into()));
    app.settle();
    assert!(app.has("modal-panel"));
    assert!(app.says("Can't write dev.env"));
    app.click("choose-destination");
    app.cx
        .simulate_new_path_selection(|_| Some("/out/dev.env".into()));
    app.settle();
    assert!(!app.has("modal-panel"));
    let written = shop.fakes.files.text(&PathBuf::from("/out/dev.env"));
    let written = written.expect("the file is written");
    assert!(written.contains("http://localhost:3000"));
    assert!(!written.contains("demo-token"));
    assert!(app.has("show-export"));
}

#[gpui_kit::test]
fn a_value_from_a_script_is_saved_at_once(cx: &mut TestAppContext) {
    let shop = Shop::usual();
    shop.put_local(&dev_file(), "order_id", "1042");
    let mut app = shop.open(Menu::Environment, cx);
    let row = 3_usize;
    assert!(app.says("order_id"));
    app.click(("save-local", row));
    assert!(
        shop.on_disk(&dev_file())
            .contains(&("order_id".into(), "1042".into()))
    );
    assert!(!app.has(("save-local", row)));
}

#[gpui_kit::test]
fn a_new_environment_is_shown_and_can_be_made_active(cx: &mut TestAppContext) {
    let shop = Shop::usual();
    let mut app = shop.open(Menu::Environment, cx);
    app.click("new-environment");
    app.write("QA");
    app.press("enter");
    assert_eq!(shop.on_disk(&environment("QA")), []);
    app.click("use-environment");
    assert_eq!(app.label("environment"), "Active environment: QA");
    app.pick("environment", 0);
    assert_ne!(app.label("environment"), "Active environment: QA");
}

#[gpui_kit::test]
fn a_draft_is_there_after_the_app_is_opened_again(cx: &mut TestAppContext) {
    let shop = Shop::usual();
    let mut app = shop.open(Menu::Environment, cx);
    app.write_value(0, "http://localhost:4000");
    let desk = app.desk.clone();
    desk.update(app.cx, |desk, cx| desk.finish(cx));
    app.close();
    let mut again = shop.open_as_saved(Menu::Environment, cx);
    assert!(again.says("http://localhost:4000"));
    assert!(again.says("Draft, 1 edit"));
}

#[gpui_kit::test]
fn an_environment_that_cannot_be_read_is_left_alone(cx: &mut TestAppContext) {
    let shop = Shop::usual();
    let mut app = open(&shop.fakes, Settings::default(), cx);
    app.show("env-broken");
    assert!(app.says("Can't read line 4 of dev.yaml"));
    let sent = app.sent();
    for button in ["export", "import", "save"] {
        app.click(button);
    }
    assert_eq!(sent.take(), []);
}

#[gpui_kit::test]
fn a_save_that_git_could_take_keeps_the_draft_and_says_what_to_do(cx: &mut TestAppContext) {
    use pirap_application::ports::{NotPrivate, StoreError};
    let shop = Shop::usual();
    let mut app = shop.open(Menu::Environment, cx);
    app.write_value(0, "http://localhost:4000");
    let refusal = |reason| StoreError::NotPrivate {
        file: "pirap/environments/dev.secret".to_owned(),
        reason,
    };
    shop.workspace
        .documents
        .fail_next(refusal(NotPrivate::TrackedByGit));
    app.click("save");
    assert!(app.has("git-could-take-it"));
    assert!(app.says("Not saved, because git tracks dev.secret"));
    assert!(app.says("Draft, 1 edit"));
    assert!(!app.has("toast"));
    assert_eq!(shop.on_disk(&dev_file())[0].1, "http://localhost:3000");
    app.click("copy-command");
    let copied = app.cx.read_from_clipboard().and_then(|item| item.text());
    assert_eq!(
        copied.as_deref(),
        Some("git rm --cached pirap/environments/dev.secret")
    );

    shop.workspace
        .documents
        .fail_next(refusal(NotPrivate::NotIgnored));
    app.click("save");
    assert!(app.says("Not saved, because git does not ignore dev.secret"));
    assert!(!app.has("copy-command"));

    app.click("save");
    assert!(!app.has("git-could-take-it"));
    assert!(!app.says("Draft, 1 edit"));
    assert_eq!(shop.on_disk(&dev_file())[0].1, "http://localhost:4000");
}

#[gpui_kit::test]
fn the_question_says_where_the_name_is_secret(cx: &mut TestAppContext) {
    let mut app = open(&Fakes::default(), Settings::default(), cx);
    app.show("env-leak-name");
    assert!(app.says("Secret in staging"), "{:?}", app.texts());
    app.show("env-leak");
    assert!(!app.says("Secret in staging"));
}

#[gpui_kit::test]
fn an_answer_about_one_value_is_not_kept_for_another(cx: &mut TestAppContext) {
    let mut app = open(&Fakes::default(), Settings::default(), cx);
    app.show("env-leak");
    let sent = app.sent();
    let first = guarded();
    app.click(("not-secret", 0_usize));
    app.click(("reveal-guarded", 0_usize));
    assert!(is_guarded(&mut app, "demo-stripe-not-real"));
    set(&mut app, first.clone());
    assert!(is_guarded(&mut app, "demo-stripe-not-real"));

    let mut second = first;
    if let Some(guard) = &mut second.guard {
        guard.values[0].place = "other_key".into();
        guard.values[0].value = SecretValue::new("demo-other-not-real");
    }
    set(&mut app, second);
    assert!(app.says("other_key"));
    assert!(!is_guarded(&mut app, "demo-other-not-real"));
    app.click("label-and-save");
    assert_eq!(
        sent.take(),
        [Command::AnswerGuard {
            document: environment("dev"),
            kept: Kept::Decided {
                not_secret: Vec::new()
            },
        }]
    );
}

fn tab_to(app: &mut Opened<'_>, id: impl Into<ElementId> + Clone) {
    for _ in 0..80 {
        if app.has(id.clone()) && app.is_focused(id.clone()) {
            return;
        }
        app.press("tab");
    }
    panic!("the keyboard never reaches it: {:?}", app.labels());
}

#[gpui_kit::test]
fn the_save_key_saves_a_value_that_is_still_typed(cx: &mut TestAppContext) {
    for is_by_keyboard in [false, true] {
        let shop = Shop::usual();
        let mut app = shop.open(Menu::Environment, cx);
        if is_by_keyboard {
            tab_to(&mut app, ("variable-value", 0_usize));
            app.press("enter");
        } else {
            app.click(("variable-value", 0_usize));
        }
        app.replace(TYPED);
        app.press("cmd-s");
        assert_eq!(
            shop.on_disk(&dev_file())[..1],
            pairs(&[("base_url", TYPED)])
        );
        assert!(!shop.has_draft("main", &dev_file()));
        assert_eq!(app.find("save").disabled(), Some(true));
        app.close();
    }
}

#[gpui_kit::test]
fn the_save_key_saves_a_draft_when_no_field_has_the_keyboard(cx: &mut TestAppContext) {
    let shop = Shop::usual();
    let mut app = shop.open(Menu::Environment, cx);
    app.write_value(0, TYPED);
    assert_eq!(
        shop.on_disk(&dev_file())[..1],
        pairs(&[("base_url", IN_THE_FILE)])
    );
    app.press("cmd-s");
    assert_eq!(
        shop.on_disk(&dev_file())[..1],
        pairs(&[("base_url", TYPED)])
    );
}

#[gpui_kit::test]
fn the_save_key_does_nothing_while_save_is_off_or_a_modal_is_open(cx: &mut TestAppContext) {
    let mut app = open(&Fakes::default(), Settings::default(), cx);
    for state in ["env-list", "env-leak", "env-delete-kept"] {
        app.show(state);
        let sent = app.sent();
        app.press("cmd-s");
        assert_eq!(sent.take(), [], "{state}");
    }
    app.show("env-edit");
    let sent = app.sent();
    app.press("cmd-s");
    assert_eq!(sent.take(), [Command::SaveEnvironment(environment("dev"))]);
}

#[gpui_kit::test]
fn the_save_key_leaves_the_environment_alone_on_another_menu(cx: &mut TestAppContext) {
    let shop = Shop::usual();
    let mut app = shop.open(Menu::Environment, cx);
    app.write_value(0, TYPED);
    app.click(("menu", Menu::History as usize));
    app.press("cmd-s");
    assert_eq!(app.menu(), Menu::History);
    assert_eq!(
        shop.on_disk(&dev_file())[..1],
        pairs(&[("base_url", IN_THE_FILE)])
    );
}
