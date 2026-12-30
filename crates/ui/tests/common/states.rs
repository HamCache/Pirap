use std::path::PathBuf;

use gpui_kit::{Context, SharedString, Window};
use pirap_application::ports::{FoundFile, Inspection, MenuCounts};
use pirap_domain::graph::Lanes;
use pirap_domain::history::{Change, ExportFormat};
use pirap_domain::{
    Actor, BranchKey, BranchName, ClientName, CommitId, CommitInfo, DocPath, EntryId, Event,
    EventStamp, FileStem, HistoryLimits, ImportKind, LoggedEntry, LoggedEvent, RedactedText,
    Redactor, RefLabel, SecretSlot, SecretValue, Timestamp, VarName,
};
use pirap_ui::model::{
    BranchModel, BranchRow, BrokenSettings, Chooser, Compared, EnvironmentItem, EnvironmentModel,
    EnvironmentNotice, ExportModel, ExportProblem, ExportRow, ExportedAs, GitView, GuardModel,
    GuardedValue, HistoryModel, HistoryTrouble, ImportModel, ImportProblem, ImportReason,
    ImportRow, Imported, LimitChange, Menu, Period, Recent, Saved, SettingsModel, SettingsPage,
    Shown, Source, Stored, Trouble, TroubleReason, Usage, VariableKind, VariableRow, WriteFailure,
};
use pirap_ui::shell::Shell;

use super::{NOW, root};

const MINUTE: i64 = 60_000;
const HOUR: i64 = 60 * MINUTE;
const DAY: i64 = 24 * HOUR;

pub const STATES: &[&str] = &[
    "ws-recent",
    "ws-first",
    "ws-found",
    "ws-error",
    "env-list",
    "env-changed",
    "env-import",
    "env-error",
    "env-edit",
    "env-leak",
    "env-moved",
    "env-asis",
    "env-empty",
    "env-conflict",
    "env-export",
    "env-export-secret",
    "env-export-all",
    "env-export-error",
    "env-export-done",
    "hist-list",
    "hist-none",
    "hist-empty",
    "hist-error",
    "set-general",
    "set-history",
    "set-over",
    "set-confirm",
    "set-cleared",
    "set-error",
    "branch",
    "branch-other",
    "branch-none",
    "soon",
];

pub fn environment(name: &str) -> DocPath {
    DocPath::environment(&FileStem::parse(name).expect("test names are valid"))
}

pub fn variable(name: &str) -> VarName {
    VarName::parse(name).expect("test names are valid")
}

fn named(branch: &str) -> BranchKey {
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
        source,
        is_edited: false,
    }
}

pub fn dev() -> EnvironmentModel {
    use VariableKind::{Normal, Secret, ThisMacOnly};
    let from = |kind: ImportKind, shown: &'static str| Source::File(kind, shown.into());
    let item = |name: &str, variables: usize| EnvironmentItem {
        path: environment(name),
        variables,
        needs_a_look: false,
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

fn edited() -> EnvironmentModel {
    let mut model = with_stripe(dev(), VariableKind::Normal);
    model.edits = 1;
    if let Some(row) = model.rows.last_mut() {
        row.is_edited = true;
    }
    model
}

pub fn guarded() -> EnvironmentModel {
    EnvironmentModel {
        guard: Some(GuardModel {
            values: vec![GuardedValue {
                name: variable("stripe_key"),
                value: SecretValue::new("demo-stripe-not-real"),
            }],
        }),
        ..edited()
    }
}

pub fn importing(result: Imported) -> EnvironmentModel {
    EnvironmentModel {
        import: Some(ImportModel {
            kind: ImportKind::Dotenv,
            file: PathBuf::from("/work/axum-shop/.env"),
            shown_as: "axum-shop/.env".into(),
            result,
        }),
        ..dev()
    }
}

pub fn import_rows() -> Imported {
    let row = |name: &str, value: &str, compared, is_chosen, is_secret| ImportRow {
        name: variable(name),
        value: Shown::Plain(value.to_owned().into()),
        compared,
        is_chosen,
        is_secret,
    };
    Imported::Rows {
        rows: vec![
            row("PORT", "3000", Compared::New, true, false),
            row("JWT_SECRET", "demo-jwt-not-real", Compared::New, true, true),
            row(
                "DATABASE_URL",
                "postgres://demo",
                Compared::Changed,
                true,
                true,
            ),
            row("RUST_LOG", "shop=debug", Compared::Same, false, false),
        ],
        skipped: 0,
    }
}

pub fn exporting(with_secrets: bool, problem: Option<ExportProblem>) -> EnvironmentModel {
    let plain = |value: &str| ExportedAs::Normal(value.to_owned().into());
    let rows = [
        ("base_url", plain("http://localhost:3000")),
        ("order_id", ExportedAs::ThisMacOnly("1042".into())),
        ("access_token", ExportedAs::Secret),
        ("api_token", ExportedAs::Secret),
        ("DATABASE_URL", ExportedAs::Secret),
        ("RUST_LOG", plain("shop=debug")),
        ("webhook_secret", ExportedAs::Secret),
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
        "list" => dev(),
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
        "import" => importing(import_rows()),
        "error" => importing(Imported::Problem(ImportProblem {
            line: Some(7),
            reason: ImportReason::UnclosedQuote,
            excerpt: Some("6  PORT=3000\n7  APP_NAME=\"axum shop".into()),
        })),
        "edit" => edited(),
        "leak" => guarded(),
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
    let mcp = Actor::Mcp {
        client: ClientName::parse("Claude Code").expect("the name is valid"),
    };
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
            mcp,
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
        entries,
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
        "none" => bare(),
        "empty" => HistoryModel {
            is_empty_everywhere: true,
            period: Period::Everything,
            ..bare()
        },
        "error" => HistoryModel {
            trouble: Some(HistoryTrouble::DiskFull {
                since: at("14:32:00"),
            }),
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
            "Add Idempotency-Key to create order",
            2 * HOUR,
            &["c93f0b1"][..],
            Some("feat/checkout"),
        ),
        (
            "7be10d4",
            "Update openapi to 3.2",
            5 * HOUR,
            &["e08b7c3"],
            Some("main"),
        ),
        ("c93f0b1", "Fix sample order body", DAY, &["91aa6f0"], None),
        (
            "5d2e8aa",
            "Fix negative refund amount",
            DAY,
            &["2f47d19"],
            Some("fix/refund"),
        ),
        (
            "e08b7c3",
            "Merge feat/login",
            2 * DAY,
            &["2f47d19", "b6630ce"],
            None,
        ),
        (
            "91aa6f0",
            "Start checkout work",
            2 * DAY,
            &["2f47d19"],
            None,
        ),
        (
            "2f47d19",
            "Add order.paid webhook",
            3 * DAY,
            &["0c1d5be"],
            None,
        ),
        (
            "b6630ce",
            "Add login with OAuth2",
            3 * DAY,
            &["0c1d5be"],
            None,
        ),
        ("0c1d5be", "Start Orders collection", 5 * DAY, &[], None),
    ]
    .into_iter()
    .map(|(id, summary, age, parents, branch)| CommitInfo {
        id: commit(id),
        parents: parents.iter().map(|parent| commit(parent)).collect(),
        author: "Mali".to_owned(),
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
        drafts_here: 2,
        view: GitView::Ready {
            branches: vec![
                branch("feat/checkout", "a41c9e2", 2 * HOUR, 2),
                branch("main", "7be10d4", 5 * HOUR, 0),
                branch("fix/refund", "5d2e8aa", DAY, 1),
            ],
            commits,
            graph,
            has_more: false,
        },
        must_commit_ignore_line: false,
    }
}

fn recents() -> Vec<Recent> {
    let home = std::env::home_dir().unwrap_or_default();
    [
        ("work/axum-shop", Some(named("feat/checkout"))),
        ("work/payment-api", Some(named("main"))),
        ("Documents/sandbox", Some(BranchKey::NoGit)),
    ]
    .into_iter()
    .map(|(path, branch)| Recent {
        root: root(&home.join(path).display().to_string()),
        branch,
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
    shell.workspace.waiting_for_you = 2;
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
            shell
                .environment
                .update(cx, |screen, cx| screen.set(model, window, cx));
        }
        "hist" => {
            shell.show(Menu::History, cx);
            let Some(model) = history_state(name) else {
                return false;
            };
            shell.history.update(cx, |screen, cx| screen.set(model, cx));
        }
        "set" => return show_settings(shell, name, window, cx),
        "branch" => shell.branches.update(cx, |branches, cx| {
            if name == "none" {
                branches.set(
                    BranchModel {
                        view: GitView::NoRepository,
                        ..BranchModel::default()
                    },
                    cx,
                );
            }
            branches.open(window, cx);
            if name == "other" {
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
                broken: Some(BrokenSettings {
                    line: Some(4),
                    is_open_quote: true,
                    excerpt: Some(SharedString::from("3  language: en\n4  theme: \"system")),
                }),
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

pub fn thai(text: &str) -> bool {
    text.chars()
        .any(|letter| ('\u{0e00}'..='\u{0e7f}').contains(&letter))
}
