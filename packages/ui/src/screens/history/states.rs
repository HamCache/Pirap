use std::sync::Arc;

use gpui_kit::{Context, Window};
use pirap_application::ports::{MenuCounts, NotPrivate};
use pirap_application::session::HistoryWaiting;
use pirap_domain::history::{Change, ExportFormat};
use pirap_domain::{
    Actor, ClientName, EntryId, Event, EventStamp, HistoryLimits, ImportKind, LoggedEntry,
    LoggedEvent, RedactedText, Redactor, SecretSlot, Timestamp,
};

use crate::dev::states::{DAY, HOUR, MINUTE, NOW, commit, environment, named, variable};
use crate::screens::history::model::{HistoryModel, HistoryTrouble, Period, Usage};
use crate::shared::{Leak, Menu};
use crate::shell::Shell;

fn history_leaking(reason: NotPrivate) -> HistoryModel {
    HistoryModel {
        leak: Some(Leak {
            file: "pirap/history/2026-12.jsonl".to_owned(),
            reason,
        }),
        ..history()
    }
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

pub(crate) fn show(shell: &mut Shell, name: &str, _: &mut Window, cx: &mut Context<Shell>) -> bool {
    shell.show(Menu::History, cx);
    let Some(model) = history_state(name) else {
        return false;
    };
    shell.history.update(cx, |screen, cx| screen.set(model, cx));
    true
}
