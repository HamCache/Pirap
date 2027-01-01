use std::path::PathBuf;

use gpui_kit::{Context, Window};
use pirap_application::ports::NotPrivate;
use pirap_application::session::{Deletion, ImportGroup};
use pirap_components::Toast;
use pirap_domain::env_file::{ImportWarning, LeftOut, LeftOutReason, WarningReason};
use pirap_domain::history::ExportFormat;
use pirap_domain::{ImportKind, SecretValue};
use pirap_text::Msg;

use crate::dev::states::{environment, variable};
use crate::screens::environment::model::{
    Access, BrokenFile, Compared, Deleting, EnvironmentItem, EnvironmentModel, EnvironmentNotice,
    ExportModel, ExportProblem, ExportRow, ExportedAs, GuardModel, GuardedValue, ImportModel,
    ImportProblem, ImportReason, ImportRow, Imported, Original, Saved, Shown, Source, VariableKind,
    VariableRow, WriteFailure,
};
use crate::screens::leaving::model::{Leaving, Loss};
use crate::shared::{Exposed, Leak, Menu};
use crate::shell::Shell;

fn row(name: &str, value: Option<&str>, kind: VariableKind, source: Source) -> VariableRow {
    VariableRow {
        name: variable(name),
        value: value.map_or(Shown::Hidden, |value| Shown::Plain(value.to_owned().into())),
        kind,
        is_from_script: source == Source::Script,
        is_in_the_file: kind != VariableKind::ThisMacOnly,
        source,
        is_edited: false,
        is_off: false,
    }
}

pub fn dev() -> EnvironmentModel {
    use VariableKind::{Normal, Secret, ThisMacOnly};
    let from = |kind: ImportKind, shown: &'static str| Source::File(kind, shown.into());
    let item = |name: &str, variables: usize| EnvironmentItem {
        path: environment(name),
        title: name.to_owned().into(),
        variables,
        needs_a_look: false,
        access: Access::Free,
    };
    EnvironmentModel {
        items: vec![item("dev", 7), item("staging", 6), item("production", 5)],
        active: Some(environment("dev")),
        shown: Some(environment("dev")),
        rows: vec![
            row(
                "base_url",
                Some("http://localhost:3000"),
                Normal,
                Source::Typed,
            ),
            row("order_id", Some("1042"), ThisMacOnly, Source::Script),
            row("access_token", None, Secret, Source::ScriptLabelled),
            row("api_token", None, Secret, from(ImportKind::Dotenv, ".env")),
            row(
                "DATABASE_URL",
                None,
                Secret,
                from(ImportKind::Dotenv, ".env"),
            ),
            row(
                "RUST_LOG",
                Some("shop=debug"),
                Normal,
                from(ImportKind::Cargo, "Cargo"),
            ),
            row("webhook_secret", None, Secret, Source::Typed),
        ],
        ..EnvironmentModel::default()
    }
}

fn with_stripe(mut model: EnvironmentModel, kind: VariableKind) -> EnvironmentModel {
    let value = (kind == VariableKind::Normal).then_some("demo-stripe-not-real");
    model
        .rows
        .push(row("stripe_key", value, kind, Source::Typed));
    model
}

fn with_values_of_several_lines() -> EnvironmentModel {
    let demo = |what: &str| format!("-----BEGIN DEMO-----\nnot-a-real-{what}\n-----END DEMO-----");
    let mut model = dev();
    let rows = [("ca_cert", demo("cert")), ("tls_cert", demo("chain"))];
    let rows =
        rows.map(|(name, value)| row(name, Some(&value), VariableKind::Normal, Source::Typed));
    model.rows.splice(1..1, rows);
    model
}

fn edited() -> EnvironmentModel {
    let mut model = with_stripe(dev(), VariableKind::Normal);
    model.edits = 1;
    if let Some(row) = model.rows.last_mut() {
        row.is_edited = true;
    }
    model
}

fn leaking(reason: NotPrivate) -> EnvironmentModel {
    let mut model = dev();
    let edited = model
        .rows
        .iter_mut()
        .find(|row| row.name.as_str() == "api_token");
    if let Some(row) = edited {
        row.is_edited = true;
    }
    EnvironmentModel {
        edits: 1,
        leak: Some(Leak {
            file: "pirap/environments/dev.secret".to_owned(),
            reason,
        }),
        ..model
    }
}

fn exposing(reason: NotPrivate, files: usize) -> EnvironmentModel {
    EnvironmentModel {
        exposed: Some(Exposed {
            files,
            first: Leak {
                file: "pirap/environments/dev.secret".to_owned(),
                reason,
            },
        }),
        ..dev()
    }
}

pub fn guarded() -> EnvironmentModel {
    EnvironmentModel {
        guard: Some(GuardModel {
            values: vec![GuardedValue {
                place: "stripe_key".into(),
                value: SecretValue::new("demo-stripe-not-real"),
                can_be_labelled: true,
                copy_of: None,
                secret_in: None,
            }],
        }),
        ..edited()
    }
}

fn with_a_row_off() -> EnvironmentModel {
    let mut model = dev();
    for row in &mut model.rows {
        row.is_off = row.name.as_str() == "RUST_LOG";
    }
    model
}

fn deleting(model: EnvironmentModel, keeps_private_files: bool) -> EnvironmentModel {
    EnvironmentModel {
        deleting: Some(Deleting {
            document: environment("dev"),
            title: "dev".into(),
            edits: model.edits,
            files: Deletion {
                has_secrets: true,
                has_script_values: true,
                keeps_private_files,
            },
        }),
        ..model
    }
}

fn guarding_a_copy() -> EnvironmentModel {
    let mut model = guarded();
    if let Some(guard) = &mut model.guard {
        guard.values[0].copy_of = Some(Original {
            variable: "api_token".into(),
            environment: "dev".into(),
        });
    }
    model
}

fn guarding_a_name() -> EnvironmentModel {
    let mut model = guarded();
    if let Some(guard) = &mut model.guard {
        guard.values[0].secret_in = Some("staging".into());
    }
    model
}

fn needing_a_look(mut model: EnvironmentModel) -> EnvironmentModel {
    model.items[0].needs_a_look = true;
    model
}

fn with_strays(model: EnvironmentModel, texts: &[&str]) -> EnvironmentModel {
    needing_a_look(EnvironmentModel {
        strays: texts.iter().copied().map(SecretValue::new).collect(),
        ..model
    })
}

fn with_a_script_value_of_a_secret() -> EnvironmentModel {
    let mut model = dev();
    if let Some(row) = model.rows.last_mut() {
        row.source = Source::Script;
        row.is_from_script = true;
    }
    model
}

pub fn importing(result: Imported) -> EnvironmentModel {
    EnvironmentModel {
        import: Some(ImportModel {
            kind: ImportKind::Dotenv,
            file: PathBuf::from("/work/axum-shop/.env"),
            shown_as: "axum-shop/.env".into(),
            services: Vec::new(),
            service: None,
            result,
        }),
        ..dev()
    }
}

fn import_row(name: &str, value: &str, compared: Compared, is_secret: bool) -> ImportRow {
    ImportRow {
        name: variable(name),
        value: SecretValue::new(value),
        compared,
        is_chosen: compared != Compared::Same,
        is_secret,
    }
}

fn found(rows: Vec<ImportRow>, warnings: Vec<ImportWarning>) -> Imported {
    Imported::Rows {
        rows,
        warnings,
        gone: Vec::new(),
    }
}

pub fn import_rows() -> Imported {
    let rows = vec![
        import_row("PORT", "3000", Compared::New, false),
        import_row("JWT_SECRET", "demo-jwt-not-real", Compared::New, true),
        import_row("DATABASE_URL", "postgres://demo", Compared::Changed, true),
        import_row("RUST_LOG", "shop=debug", Compared::Same, false),
    ];
    found(rows, Vec::new())
}

fn warning(line: usize, name: Option<&str>, reason: WarningReason) -> ImportWarning {
    ImportWarning {
        line,
        name: name.map(variable),
        reason,
    }
}

fn importing_from(kind: ImportKind, file: &str, result: Imported) -> EnvironmentModel {
    let mut model = importing(result);
    if let Some(import) = &mut model.import {
        import.kind = kind;
        import.file = PathBuf::from("/work/axum-shop").join(file);
        import.shown_as = format!("axum-shop/{file}").into();
    }
    model
}

pub fn compose() -> EnvironmentModel {
    let rows = vec![
        import_row("DATABASE_URL", "postgres://demo", Compared::Changed, true),
        import_row("PORT", "3000", Compared::New, false),
        import_row("API_URL", "http://${HOST}:3000", Compared::New, false),
        import_row("RUST_LOG", "shop=debug", Compared::Same, false),
    ];
    let warnings = vec![
        warning(5, None, WarningReason::OtherFileNotRead),
        warning(9, Some("API_URL"), WarningReason::ReferenceKeptAsText),
        warning(10, Some("REGION"), WarningReason::NoValueInFile),
    ];
    let result = found(rows, warnings);
    let mut model = importing_from(ImportKind::Compose, "compose.yaml", result);
    if let Some(import) = &mut model.import {
        import.services = [("api", 4), ("worker", 2), ("db", 1)]
            .map(|(title, variables)| ImportGroup {
                title: Some(title.to_owned()),
                variables,
            })
            .into();
        import.service = Some("api".to_owned());
    }
    model
}

fn warned() -> EnvironmentModel {
    let rows = vec![
        import_row("DATABASE_URL", "postgres://demo", Compared::Changed, true),
        import_row("LOG_DIR", "$HOME/logs", Compared::New, false),
        import_row("RUST_LOG", "shop=trace", Compared::Changed, false),
    ];
    let repeated = WarningReason::RepeatedName { first_line: 2 };
    let warnings = vec![
        warning(1, None, WarningReason::CommandSkipped),
        warning(4, Some("API_TOKEN"), WarningReason::CommandSkipped),
        warning(6, Some("LOG_DIR"), WarningReason::ReferenceKeptAsText),
        warning(9, Some("RUST_LOG"), repeated),
    ];
    importing_from(ImportKind::Envrc, ".envrc", found(rows, warnings))
}

pub fn broken(file: BrokenFile) -> EnvironmentModel {
    let mut model = dev();
    model.items[0].variables = 0;
    model.items[0].needs_a_look = true;
    EnvironmentModel {
        rows: Vec::new(),
        broken: Some(file),
        ..model
    }
}

pub fn leaving_names_out() -> EnvironmentModel {
    let mut model = exporting(false, None);
    let mut off = row(
        "old_host",
        Some("http://localhost:2999"),
        VariableKind::Normal,
        Source::Typed,
    );
    off.is_off = true;
    model.rows.push(off);
    let plain = row(
        "x-request-id",
        Some("demo-1"),
        VariableKind::Normal,
        Source::Typed,
    );
    model.rows.push(plain);
    model.items[0].variables = 10;
    if let Some(export) = &mut model.export {
        export.left_out = vec![
            LeftOut {
                name: variable("old_host"),
                reason: LeftOutReason::SwitchedOff,
            },
            LeftOut {
                name: variable("x-request-id"),
                reason: LeftOutReason::NameNotPossibleInFormat,
            },
        ];
    }
    model
}

pub fn exporting(with_secrets: bool, problem: Option<ExportProblem>) -> EnvironmentModel {
    let plain = |value: &str| ExportedAs::Normal(value.to_owned().into());
    let rows = [
        ("base_url", plain("http://localhost:3000")),
        ("order_id", ExportedAs::ThisMacOnly("1042".into())),
        ("access_token", ExportedAs::Secret { has_value: true }),
        ("api_token", ExportedAs::Secret { has_value: true }),
        ("DATABASE_URL", ExportedAs::Secret { has_value: true }),
        ("RUST_LOG", plain("shop=debug")),
        ("webhook_secret", ExportedAs::Secret { has_value: true }),
        ("stripe_key", ExportedAs::LikelyCredential),
    ];
    let mut model = with_stripe(dev(), VariableKind::Normal);
    model.items[0].variables = 8;
    model.export = Some(ExportModel {
        format: ExportFormat::Dotenv,
        with_secrets,
        rows: rows
            .into_iter()
            .map(|(name, value)| ExportRow {
                name: variable(name),
                value,
            })
            .collect(),
        left_out: Vec::new(),
        problem,
    });
    model
}

fn clean_export() -> EnvironmentModel {
    let mut model = exporting(false, None);
    model.shown = Some(environment("staging"));
    if let Some(export) = &mut model.export {
        export.rows.retain(|row| !row.value.is_sensitive());
    }
    model
}

fn with_notice(model: EnvironmentModel, notice: EnvironmentNotice) -> EnvironmentModel {
    EnvironmentModel {
        notice: Some(notice),
        ..model
    }
}

pub fn environment_state(state: &str) -> Option<EnvironmentModel> {
    let model = match state {
        "list" | "no-side" => dev(),
        "changed" => {
            let mut model = with_notice(
                dev(),
                EnvironmentNotice::SourceChanged {
                    file: ".env".into(),
                    variables: 2,
                },
            );
            model.items[0].needs_a_look = true;
            model
        }
        "source-unread" => with_notice(dev(), EnvironmentNotice::SourceUnread(".env".into())),
        "import" => importing(import_rows()),
        "error" => importing(Imported::Problem(ImportProblem {
            line: Some(7),
            reason: ImportReason::UnclosedQuote,
        })),
        "compose" => compose(),
        "warn" => warned(),
        "broken" => broken(BrokenFile::Invalid { line: Some(4) }),
        "edit" | "other-window" | "unwritten" | "unwritten-quit" | "unwritten-row" => edited(),
        "lines" => with_values_of_several_lines(),
        "tracked" => leaking(NotPrivate::TrackedByGit),
        "unignored" => leaking(NotPrivate::NotIgnored),
        "found-tracked" => exposing(NotPrivate::TrackedByGit, 2),
        "found-open" => exposing(NotPrivate::NotIgnored, 1),
        "leak" => guarded(),
        "leak-copy" => guarding_a_copy(),
        "leak-name" => guarding_a_name(),
        "source-ask" => needing_a_look(with_notice(
            dev(),
            EnvironmentNotice::SourceAsks {
                key: "../shared/keys/.env".to_owned(),
                path: "../shared/keys/.env".into(),
            },
        )),
        "newer" => needing_a_look(with_notice(dev(), EnvironmentNotice::DraftIsNewer)),
        "newer-edit" => needing_a_look(with_notice(edited(), EnvironmentNotice::DraftNotKept)),
        "stray" => with_strays(dev(), &["ask Bob, demo-key-not-real"]),
        "stray-edit" => with_strays(
            edited(),
            &["ask Bob, demo-key-not-real", "demo-note-not-real"],
        ),
        "script-secret" => with_a_script_value_of_a_secret(),
        "import-newer" => importing(import_rows()),
        "recent" | "row-menu" | "row-menu-secret" | "row-menu-local" | "env-menu" | "rename"
        | "duplicate" => dev(),
        "row-off" => with_a_row_off(),
        "delete" => deleting(dev(), false),
        "delete-kept" => deleting(edited(), true),
        "moved" => with_notice(
            with_stripe(dev(), VariableKind::Secret),
            EnvironmentNotice::Saved(Saved::Labelled(vec![variable("stripe_key")])),
        ),
        "asis" => with_notice(
            with_stripe(dev(), VariableKind::Normal),
            EnvironmentNotice::Saved(Saved::AsTyped),
        ),
        "empty" => EnvironmentModel {
            found: vec![
                (
                    ImportKind::Dotenv,
                    PathBuf::from("/work/axum-shop/.env"),
                    ".env".into(),
                ),
                (
                    ImportKind::Cargo,
                    PathBuf::from("/work/axum-shop/.cargo/config.toml"),
                    ".cargo/config.toml".into(),
                ),
            ],
            ..EnvironmentModel::default()
        },
        "conflict" => with_notice(edited(), EnvironmentNotice::ChangedOutside),
        "export" => clean_export(),
        "export-secret" => exporting(false, None),
        "export-all" => exporting(true, None),
        "export-left" => leaving_names_out(),
        "export-error" => exporting(
            false,
            Some(ExportProblem {
                folder: PathBuf::from("/Volumes/Backup"),
                failure: WriteFailure::ReadOnly,
            }),
        ),
        "export-done" => with_notice(
            with_stripe(dev(), VariableKind::Normal),
            EnvironmentNotice::Exported {
                file: PathBuf::from("/work/dev.env"),
                secrets: 5,
                with_secrets: false,
            },
        ),
        _ => return None,
    };
    Some(model)
}

pub(crate) fn show(
    shell: &mut Shell,
    name: &str,
    window: &mut Window,
    cx: &mut Context<Shell>,
) -> bool {
    shell.show(Menu::Environment, cx);
    let Some(model) = environment_state(name) else {
        return false;
    };
    shell.environment.update(cx, |screen, cx| {
        screen.set(model, window, cx);
        screen.show_state(name, window, cx);
    });
    if name == "no-side" {
        shell
            .sidebar
            .update(cx, |sidebar, cx| sidebar.set_hidden(true, cx));
    }
    let leaving = match name {
        "unwritten" => Some((Some("axum-shop".into()), Loss::DiskFull)),
        "unwritten-quit" => Some((None, Loss::DiskFull)),
        "unwritten-row" => {
            let environment = "dev".into();
            Some((None, Loss::NoName { environment }))
        }
        _ => None,
    };
    if let Some((workspace, loses)) = leaving {
        shell.ask_to_leave(Some(Leaving { workspace, loses }), window, cx);
    }
    let message = match name {
        "import-newer" => Some(Msg::ToastNewerAnswers),
        "recent" => Some(Msg::ToastNotRemembered),
        "other-window" => Some(Msg::ToastDraftKept {
            name: "dev".to_owned(),
            file: "pirap/drafts/feat%2Fcheckout/environments/dev.yaml.kept-1".to_owned(),
        }),
        _ => None,
    };
    if let Some(message) = message {
        shell
            .toasts
            .update(cx, |toasts, cx| toasts.show(Toast::Problem(message), cx));
    }
    true
}
