use std::num::NonZeroU32;
use std::path::PathBuf;
use std::sync::Arc;

use crate::model::{
    Access, BranchModel, BranchRow, BrokenFile, BrokenSettings, Chooser, Compared, Deleting,
    EnvironmentItem, EnvironmentModel, EnvironmentNotice, ExportModel, ExportProblem, ExportRow,
    ExportedAs, Exposed, GitProblem, GitView, GitWork, GuardModel, GuardedValue, HistoryModel,
    HistoryTrouble, ImportModel, ImportProblem, ImportReason, ImportRow, Imported, Leak, Leaving,
    LimitChange, Loss, Menu, Original, Period, Recent, Saved, SettingsModel, SettingsPage, Shown,
    Source, Stored, SwitchTrouble, Trouble, TroubleReason, Usage, VariableKind, VariableRow,
    WriteFailure,
};
use crate::shell::Shell;
use gpui_kit::{Context, Window};
use pirap_application::ports::{FoundFile, Inspection, MenuCounts, NotPrivate};
use pirap_application::session::Deletion;
use pirap_application::session::{HistoryWaiting, ImportGroup};
use pirap_components::Toast;
use pirap_domain::env_file::{ImportWarning, LeftOut, LeftOutReason, WarningReason};
use pirap_domain::graph::Lanes;
use pirap_domain::history::{Change, ExportFormat};
use pirap_domain::{
    Actor, BranchKey, BranchName, ClientName, CommitId, CommitInfo, DocPath, EntryId, Event,
    EventStamp, FileStem, FormatVersion, HistoryLimits, ImportKind, LoggedEntry, LoggedEvent,
    RedactedText, Redactor, RefLabel, SecretSlot, SecretValue, Timestamp, VarName, WorkspaceRoot,
};
use pirap_text::Msg;

pub const NOW: i64 = 1_798_641_200_000;
const MINUTE: i64 = 60_000;
const HOUR: i64 = 60 * MINUTE;
const DAY: i64 = 24 * HOUR;

pub const STATES: &[&str] = &[
    "ws-recent",
    "ws-first",
    "ws-found",
    "ws-error",
    "env-list",
    "env-no-side",
    "env-changed",
    "env-source-unread",
    "env-import",
    "env-compose",
    "env-warn",
    "env-error",
    "env-broken",
    "env-edit",
    "env-lines",
    "env-unwritten",
    "env-unwritten-quit",
    "env-unwritten-row",
    "env-row-menu",
    "env-row-menu-secret",
    "env-row-menu-local",
    "env-row-off",
    "env-env-menu",
    "env-rename",
    "env-duplicate",
    "env-delete",
    "env-delete-kept",
    "env-source-ask",
    "env-newer",
    "env-newer-edit",
    "env-stray",
    "env-stray-edit",
    "env-script-secret",
    "env-import-newer",
    "env-recent",
    "env-other-window",
    "env-tracked",
    "env-unignored",
    "env-found-tracked",
    "env-found-open",
    "env-leak",
    "env-leak-copy",
    "env-moved",
    "env-asis",
    "env-empty",
    "env-conflict",
    "env-export",
    "env-export-secret",
    "env-export-all",
    "env-export-left",
    "env-export-error",
    "env-export-done",
    "hist-list",
    "hist-mcp",
    "hist-none",
    "hist-empty",
    "hist-error",
    "hist-tracked",
    "hist-unignored",
    "set-general",
    "set-history",
    "set-unread",
    "set-ask",
    "set-over",
    "set-confirm",
    "set-cleared",
    "set-error",
    "set-newer",
    "git-changes",
    "git-tree",
    "git-outside",
    "git-nomsg",
    "git-secret",
    "git-hook",
    "git-done",
    "git-clean",
    "git-merge",
    "git-graph",
    "git-nogit",
    "git-nogit-failed",
    "git-nogit-running",
    "git-first",
    "git-binary",
    "git-large",
    "git-running",
    "git-quitting",
    "git-quit-message",
    "git-secret-message",
    "git-no-convert",
    "git-secrets",
    "git-unchecked",
    "git-private",
    "git-by-hook",
    "git-head-moved",
    "git-late",
    "git-late-first",
    "branch",
    "branch-other",
    "branch-refused",
    "branch-switching",
    "branch-none",
    "soon",
];

pub fn root(path: &str) -> WorkspaceRoot {
    WorkspaceRoot::new(path).expect("test paths are absolute")
}

pub fn environment(name: &str) -> DocPath {
    DocPath::environment(&FileStem::parse(name).expect("test names are valid"))
}

pub fn variable(name: &str) -> VarName {
    VarName::parse(name).expect("test names are valid")
}

pub(super) fn named(branch: &str) -> BranchKey {
    BranchKey::Named(branch_name(branch))
}

pub fn branch_name(branch: &str) -> BranchName {
    BranchName::parse(branch).expect("test branches are valid")
}

pub fn commit(short: &str) -> CommitId {
    CommitId::parse(&format!("{short:0<40}")).expect("test commits are hex")
}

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

fn history_leaking(reason: NotPrivate) -> HistoryModel {
    HistoryModel {
        leak: Some(Leak {
            file: "pirap/history/2026-12.jsonl".to_owned(),
            reason,
        }),
        ..history()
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

fn at(time: &str) -> Timestamp {
    let [hours, minutes, seconds] = {
        let mut parts = time.split(':').map(|part| part.parse::<i64>().unwrap_or(0));
        std::array::from_fn(|_| parts.next().unwrap_or(0))
    };
    let midnight = NOW - NOW.rem_euclid(DAY);
    Timestamp::from_millis(midnight + hours * HOUR + minutes * MINUTE + seconds * 1000)
}

fn redacted(text: &str) -> RedactedText {
    Redactor::default().redact(text)
}

pub fn entry(
    number: u128,
    time: &str,
    actor: Actor,
    branch: &str,
    event: Event,
) -> LoggedEntry<RedactedText> {
    LoggedEntry {
        cut_from: None,
        stamp: EventStamp {
            id: EntryId::new(number),
            at: at(time),
            actor,
            branch: named(branch),
            commit: Some(commit("a41c9e2")),
        },
        menu: event.menu(),
        event: LoggedEvent::Known(event),
    }
}

pub fn history() -> HistoryModel {
    history_with_an_edit_by(Actor::User)
}

fn history_with_an_edit_by(editor: Actor) -> HistoryModel {
    let text = |text: &str| Some(redacted(text));
    let change = |field: &str, from: &str, to: &str| Change {
        field: redacted(field),
        from: text(from),
        to: text(to),
    };
    let checkout = "feat/checkout";
    let entries = vec![
        entry(
            7,
            "14:32:08",
            Actor::User,
            checkout,
            Event::EnvironmentSwitched {
                from: Some(environment("staging")),
                to: Some(environment("dev")),
                differences: vec![
                    change("base_url", "https://staging.test", "http://localhost:3000"),
                    change("api_token", "***", "***"),
                ],
            },
        ),
        entry(
            6,
            "14:30:51",
            editor,
            checkout,
            Event::VariableChanged {
                document: environment("dev"),
                name: variable("base_url"),
                from: text("http://localhost:3001"),
                to: text("http://localhost:3000"),
            },
        ),
        entry(
            5,
            "14:21:17",
            Actor::User,
            checkout,
            Event::SecretViewed {
                document: environment("dev"),
                slot: SecretSlot::variable(&variable("api_token")),
            },
        ),
        entry(
            4,
            "14:05:40",
            Actor::Git,
            checkout,
            Event::BranchSwitched {
                from: named("main"),
                to: named(checkout),
            },
        ),
        entry(
            3,
            "13:58:02",
            Actor::User,
            "main",
            Event::Imported {
                source: ImportKind::Dotenv,
                file: redacted(".env"),
                into: environment("dev"),
                added: 3,
                changed: 0,
            },
        ),
        entry(
            2,
            "13:40:33",
            Actor::User,
            "main",
            Event::Exported {
                document: environment("dev"),
                format: ExportFormat::Postman,
                with_secrets: false,
            },
        ),
        entry(
            1,
            "13:12:09",
            Actor::User,
            "main",
            Event::HistoryPruned {
                removed: 214,
                remaining: 0,
                freed_bytes: 1_200_000,
            },
        ),
    ];
    HistoryModel {
        current_branch: named(checkout),
        branches: vec![named(checkout), named("main"), named("fix/refund")],
        counts: MenuCounts {
            workspace: entries.len(),
            ..MenuCounts::default()
        },
        entries: entries.into_iter().map(Arc::new).collect(),
        is_loading: false,
        usage: Some(Usage {
            bytes: 38_000_000,
            limits: HistoryLimits::default(),
        }),
        now: at("14:33:00"),
        ..HistoryModel::default()
    }
}

fn history_state(state: &str) -> Option<HistoryModel> {
    let bare = || HistoryModel {
        entries: Vec::new(),
        counts: MenuCounts::default(),
        ..history()
    };
    let model = match state {
        "list" => history(),
        "mcp" => history_with_an_edit_by(Actor::Mcp {
            client: ClientName::parse("Claude Code").expect("the name is valid"),
        }),
        "none" => bare(),
        "tracked" => history_leaking(NotPrivate::TrackedByGit),
        "unignored" => history_leaking(NotPrivate::NotIgnored),
        "empty" => HistoryModel {
            is_empty_everywhere: true,
            period: Period::Everything,
            ..bare()
        },
        "error" => HistoryModel {
            trouble: Some(HistoryTrouble::DiskFull(HistoryWaiting {
                entries: 12,
                since: at("14:32:00"),
                dropped: 0,
            })),
            ..bare()
        },
        _ => return None,
    };
    Some(model)
}

pub fn settings() -> SettingsModel {
    SettingsModel {
        file: std::env::home_dir()
            .unwrap_or_default()
            .join("Library/Application Support/Pirap/settings.yaml"),
        version: "0.1.0".into(),
        workspace: Some("axum-shop".into()),
        stored: Some(Stored {
            entries: 1284,
            bytes: 38_000_000,
        }),
        clears: Some(Stored {
            entries: 612,
            bytes: 17_000_000,
        }),
        ..SettingsModel::default()
    }
}

pub fn over() -> SettingsModel {
    let limits = HistoryLimits {
        megabytes: 25.try_into().expect("25 is not zero"),
        ..HistoryLimits::default()
    };
    SettingsModel {
        lower: Some(LimitChange {
            limits,
            removes: Stored {
                entries: 471,
                bytes: 13_000_000,
            },
        }),
        ..settings()
    }
}

pub fn git() -> BranchModel {
    let commits: Vec<CommitInfo> = [
        (
            "a41c9e2",
            "James",
            "Add Idempotency-Key to create order",
            2 * HOUR,
            &["c93f0b1"][..],
            Some("feat/checkout"),
        ),
        (
            "7be10d4",
            "Nok",
            "Update openapi to 3.2",
            5 * HOUR,
            &["e08b7c3"],
            Some("main"),
        ),
        (
            "c93f0b1",
            "James",
            "Fix sample order body",
            DAY,
            &["91aa6f0"],
            None,
        ),
        (
            "5d2e8aa",
            "Ploy",
            "Fix negative refund amount",
            DAY,
            &["2f47d19"],
            Some("fix/refund"),
        ),
        (
            "e08b7c3",
            "James",
            "Merge feat/login",
            2 * DAY,
            &["2f47d19", "b6630ce"],
            None,
        ),
        (
            "91aa6f0",
            "Nok",
            "Start checkout work",
            2 * DAY,
            &["2f47d19"],
            None,
        ),
        (
            "2f47d19",
            "James",
            "Add order.paid webhook",
            3 * DAY,
            &["0c1d5be"],
            None,
        ),
        (
            "b6630ce",
            "Ploy",
            "Add login with OAuth2",
            3 * DAY,
            &["0c1d5be"],
            None,
        ),
        (
            "0c1d5be",
            "James",
            "Start Orders collection",
            5 * DAY,
            &[],
            None,
        ),
    ]
    .into_iter()
    .map(|(id, author, summary, age, parents, branch)| CommitInfo {
        id: commit(id),
        parents: parents.iter().map(|parent| commit(parent)).collect(),
        author: author.to_owned(),
        committed_at: Timestamp::from_millis(NOW - age),
        summary: summary.to_owned(),
        refs: branch
            .map(|branch| RefLabel::Branch(branch_name(branch)))
            .into_iter()
            .collect(),
    })
    .collect();
    let graph = Lanes::default().place(&commits);
    let branch = |name: &str, tip: &str, age: i64, drafts: usize| BranchRow {
        name: branch_name(name),
        tip: commit(tip),
        tip_at: Some(Timestamp::from_millis(NOW - age)),
        drafts,
    };
    BranchModel {
        current: named("feat/checkout"),
        view: GitView::Ready {
            branches: vec![
                branch("feat/checkout", "a41c9e2", 2 * HOUR, 2),
                branch("main", "7be10d4", 5 * HOUR, 0),
                branch("fix/refund", "5d2e8aa", DAY, 1),
            ],
            commits: commits.into_iter().map(Arc::new).collect(),
            graph: graph.into_iter().map(Arc::new).collect(),
            has_more: false,
        },
        not_committed: 5,
        root: Some(root("/work/axum-shop")),
        ..BranchModel::default()
    }
}

const REFUSED_SWITCH: &str =
    "error: Your local changes to the following files would be overwritten by checkout:
\tpirap/environments/dev.yaml
Please commit your changes or stash them before you switch branches.
Aborting";

fn refused_switch() -> BranchModel {
    let branch = branch_name("main");
    let problem = GitProblem {
        output: "pirap/environments/dev.yaml".into(),
        words_of_git: REFUSED_SWITCH.into(),
        ..GitProblem::new(
            Msg::BranchSwitchWouldOverwrite,
            Msg::BranchSwitchWouldOverwriteAbout {
                count: "1".to_owned(),
            },
        )
    };
    BranchModel {
        switch_trouble: Some(SwitchTrouble { branch, problem }),
        ..git()
    }
}

fn recents() -> Vec<Recent> {
    let home = std::env::home_dir().unwrap_or_default();
    [
        ("work/axum-shop", named("feat/checkout"), Msg::CommonToday),
        ("work/payment-api", named("main"), Msg::CommonYesterday),
        (
            "Documents/sandbox",
            BranchKey::NoGit,
            Msg::CommonDaysAgo {
                count: "3".to_owned(),
            },
        ),
    ]
    .into_iter()
    .map(|(path, branch, opened)| Recent {
        root: root(&home.join(path).display().to_string()),
        branch: Some(branch),
        opened,
    })
    .collect()
}

pub fn chooser_state(state: &str) -> Option<Chooser> {
    let recent = recents();
    let shop = recent[0].root.clone();
    let model = match state {
        "recent" => Chooser {
            recent,
            ..Chooser::default()
        },
        "first" => Chooser::default(),
        "found" => Chooser {
            chosen: Some(Inspection {
                is_pirap_workspace: false,
                branch: named("feat/checkout"),
                found: vec![
                    FoundFile::OpenApi(shop.as_path().join("openapi.json")),
                    FoundFile::Variables {
                        kind: ImportKind::Dotenv,
                        path: shop.as_path().join(".env"),
                    },
                ],
                root: shop,
            }),
            recent,
            ..Chooser::default()
        },
        "error" => Chooser {
            trouble: Some(Trouble {
                path: recent[1].root.as_path().to_owned(),
                reason: TroubleReason::NotFound,
            }),
            recent,
            ..Chooser::default()
        },
        _ => return None,
    };
    Some(model)
}

pub fn is_chooser(state: &str) -> bool {
    state.starts_with("ws-")
}

pub fn show(shell: &mut Shell, state: &str, window: &mut Window, cx: &mut Context<Shell>) -> bool {
    let (group, name) = state.split_once('-').unwrap_or((state, ""));
    if group == "ws" {
        return match chooser_state(name) {
            Some(model) => {
                shell.choose(model, cx);
                true
            }
            None => false,
        };
    }
    let chooser = chooser_state("recent").unwrap_or_default();
    let shop = chooser.recent[0].root.clone();
    shell.choose(chooser, cx);
    shell.enter(shop, cx);
    shell.branches.update(cx, |branches, cx| {
        branches.now = Timestamp::from_millis(NOW);
        branches.set(git(), cx);
    });
    shell
        .environment
        .update(cx, |screen, cx| screen.set(dev(), window, cx));
    match group {
        "env" => {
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
        }
        "hist" => {
            shell.show(Menu::History, cx);
            let Some(model) = history_state(name) else {
                return false;
            };
            shell.history.update(cx, |screen, cx| screen.set(model, cx));
        }
        "set" => return show_settings(shell, name, window, cx),
        "git" => return super::git::show(shell, name, window, cx),
        "branch" => shell.branches.update(cx, |branches, cx| {
            if name == "none" {
                branches.set(
                    BranchModel {
                        view: GitView::NoRepository,
                        root: shell.workspace.root.clone(),
                        ..BranchModel::default()
                    },
                    cx,
                );
            }
            if name == "refused" {
                branches.set(refused_switch(), cx);
            }
            branches.open(window, cx);
            if name == "switching" {
                let work = Some(GitWork::Switching { is_slow: true });
                branches.set(BranchModel { work, ..git() }, cx);
            }
            if ["other", "refused", "switching"].contains(&name) {
                branches.pick(branch_name("main"), cx);
            }
        }),
        "soon" => shell.show(Menu::Request, cx),
        _ => return false,
    }
    true
}

fn show_settings(
    shell: &mut Shell,
    name: &str,
    window: &mut Window,
    cx: &mut Context<Shell>,
) -> bool {
    shell.show(Menu::Settings, cx);
    let (page, model) = match name {
        "general" => (SettingsPage::General, settings()),
        "history" | "confirm" => (SettingsPage::History, settings()),
        "unread" => (
            SettingsPage::History,
            SettingsModel {
                stored: None,
                clears: None,
                is_unread: true,
                ..settings()
            },
        ),
        "ask" => (
            SettingsPage::History,
            SettingsModel {
                limits_need_an_answer: true,
                ..settings()
            },
        ),
        "over" => (SettingsPage::History, over()),
        "cleared" => (
            SettingsPage::History,
            SettingsModel {
                stored: Some(Stored {
                    entries: 672,
                    bytes: 21_000_000,
                }),
                clears: Some(Stored::default()),
                cleared: Some(Stored {
                    entries: 612,
                    bytes: 17_000_000,
                }),
                ..settings()
            },
        ),
        "error" => (
            SettingsPage::General,
            SettingsModel {
                broken: Some(BrokenSettings::Invalid { line: Some(4) }),
                ..settings()
            },
        ),
        "newer" => (
            SettingsPage::General,
            SettingsModel {
                broken: Some(BrokenSettings::NewerFormat(FormatVersion::new(
                    NonZeroU32::MIN.saturating_add(1),
                ))),
                ..settings()
            },
        ),
        _ => return false,
    };
    shell.settings.update(cx, |screen, cx| {
        screen.show(page, cx);
        screen.set(model, window, cx);
        if name == "confirm" {
            screen.ask_to_clear(window, cx);
        }
    });
    true
}
