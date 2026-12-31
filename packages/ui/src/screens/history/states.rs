use std::sync::Arc;

use gpui_kit::{Context, Window};
use pirap_application::ports::{MenuCounts, NotPrivate};
use pirap_application::session::HistoryWaiting;
use pirap_domain::history::{
    Change, ExportFormat, HeaderLine, NotSentBecause, SendResult, TestCount,
};
use pirap_domain::{
    Actor, ClientName, DocPath, EntryId, Event, EventStamp, HistoryLimits, HistoryMenu, ImportKind,
    LoggedEntry, LoggedEvent, RedactedText, Redactor, SecretSlot, Timestamp,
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

fn request(file: &str) -> DocPath {
    let path = format!("collections/orders/{file}.yaml");
    path.parse().expect("the path is valid")
}

fn sent(
    method: &str,
    file: &str,
    millis: u64,
    result: SendResult<RedactedText>,
    tests: Option<TestCount>,
) -> Event {
    Event::RequestSent {
        document: request(file),
        environment: Some(environment("dev")),
        method: redacted(method),
        url: redacted("http://localhost:3000/orders"),
        headers: vec![HeaderLine {
            name: redacted("Authorization"),
            value: redacted("Bearer ***"),
        }],
        body_bytes: 48,
        millis,
        result,
        tests,
    }
}

fn answered(status: u16, reason: &str) -> SendResult<RedactedText> {
    SendResult::Answered {
        status,
        reason: redacted(reason),
        headers: Vec::new(),
        body_bytes: 1_240,
    }
}

pub fn requests() -> HistoryModel {
    let claude = Actor::Mcp {
        client: ClientName::parse("Claude Code").expect("the name is valid"),
    };
    let tests = |passed, all| Some(TestCount { passed, all });
    let not_sent = |because| SendResult::NotSent { because };
    let create = "Create order";
    let failed = SendResult::Failed {
        error: redacted("localhost:3000 refused the connection"),
    };
    let by_a_script = not_sent(NotSentBecause::ScriptFailed {
        script: redacted("Orders"),
        line: Some(3),
        error: redacted("TypeError: token is not defined"),
    });
    let nobody_agreed = not_sent(NotSentBecause::NobodyAgreed {
        hosts: vec![redacted("collect.example.test:443")],
    });
    let skipped = not_sent(NotSentBecause::ScriptSkippedIt {
        script: redacted("Orders"),
    });
    let user = || Actor::User;
    let events = [
        (
            "14:33:20",
            user(),
            sent("POST", create, 84, answered(201, "Created"), tests(2, 2)),
        ),
        (
            "14:31:02",
            claude,
            sent("GET", "Get order", 31, answered(200, "OK"), None),
        ),
        (
            "14:26:10",
            user(),
            sent(
                "POST",
                create,
                19,
                answered(422, "Unprocessable Entity"),
                tests(1, 2),
            ),
        ),
        (
            "14:24:51",
            user(),
            sent("GET", "Export orders", 6_200, SendResult::Stopped, None),
        ),
        (
            "14:22:37",
            user(),
            sent("GET", "Get order", 3, failed, None),
        ),
        (
            "14:20:15",
            user(),
            sent("POST", create, 0, by_a_script, None),
        ),
        (
            "14:18:44",
            user(),
            sent("POST", "Collect", 0, nobody_agreed, None),
        ),
        ("14:17:09", user(), sent("POST", create, 0, skipped, None)),
    ];
    let entries: Vec<_> = (0_u128..)
        .zip(events)
        .map(|(number, (time, actor, event))| {
            Arc::new(entry(100 - number, time, actor, "feat/checkout", event))
        })
        .collect();
    HistoryModel {
        menu: HistoryMenu::Request,
        counts: MenuCounts {
            request: entries.len(),
            ..history().counts
        },
        entries,
        now: at("14:34:00"),
        ..history()
    }
}

fn requests_from(first: usize) -> HistoryModel {
    let mut model = requests();
    model.entries.drain(..first);
    model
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
        "request" => requests(),
        "request-tests" => requests_from(2),
        "request-stopped" => requests_from(3),
        "request-failed" => requests_from(4),
        "request-script" => requests_from(5),
        "request-host" => requests_from(6),
        "request-skipped" => requests_from(7),
        "request-empty" => HistoryModel {
            menu: HistoryMenu::Request,
            period: Period::Everything,
            ..bare()
        },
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
