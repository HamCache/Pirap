use std::sync::Arc;

use gpui_kit::{Context, Window};
use pirap_application::ports::{MenuCounts, NotPrivate};
use pirap_application::session::HistoryWaiting;
use pirap_domain::history::{
    Change, ExportFormat, HeaderLine, NotSentBecause, SendResult, TestCount,
};
use pirap_domain::{
    Actor, ClientName, DocPath, EntryId, Event, EventStamp, HistoryLimits, HistoryMenu, ImportKind,
    KeptBodies, KeptBody, KeptContent, LoggedEntry, LoggedEvent, RedactedText, Redactor,
    SecretSlot, Timestamp,
};

use crate::dev::states::{DAY, HOUR, MINUTE, NOW, commit, environment, named, variable};
use crate::screens::history::model::{HistoryModel, HistoryTrouble, Period, Usage};
use crate::screens::history::whole::{Kept, cursor};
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

const CREATED: &str = r#"{
  "id": "ord_1042",
  "status": "pending",
  "total": 1290,
  "currency": "THB",
  "items": [{ "sku": "tee-black-m", "qty": 2 }],
  "customer": { "email": "ann@example.com" }
}"#;
const CUT: &str = r#"{
  "orders": [
    { "id": "ord_1042", "sku": "tee-black-m" },
    { "id": "ord_1043", "sku": "mug-wh"#;
const ASKED: &str = r#"{ "items": [{ "sku": "tee-black-m", "qty": 2 }] }"#;

fn lines(headers: &[(&str, &str)]) -> Vec<HeaderLine<RedactedText>> {
    let lines = headers.iter().map(|(name, value)| HeaderLine {
        name: redacted(name),
        value: redacted(value),
    });
    lines.collect()
}

fn kept(media_type: &str, is_cut: bool, content: KeptContent) -> KeptBody {
    KeptBody {
        media_type: Some(redacted(media_type)),
        is_cut,
        content,
    }
}

fn whole_state(state: &str) -> Option<(HistoryModel, Kept)> {
    let text = |text: &str| KeptContent::Text {
        text: redacted(text),
    };
    let (media_type, body_bytes, answer) = match state {
        "whole" | "nobody" => (
            "application/json",
            1_200,
            kept("application/json", false, text(CREATED)),
        ),
        "cut" => (
            "application/json",
            4_200_000,
            kept("application/json", true, text(CUT)),
        ),
        "binary" => (
            "image/png",
            48_000,
            kept("image/png", false, KeptContent::Binary),
        ),
        _ => return None,
    };
    let bodies = match state {
        "nobody" => Kept::Nothing,
        _ => Kept::Bodies(KeptBodies {
            written_headers: Vec::new(),
            request: Some(kept("application/json", false, text(ASKED))),
            answer: Some(answer),
        }),
    };
    let event = Event::RequestSent {
        document: request("Create order"),
        environment: Some(environment("dev")),
        method: redacted("POST"),
        url: redacted("http://localhost:3000/orders"),
        headers: lines(&[
            ("Authorization", "Bearer ***"),
            ("Content-Type", "application/json"),
            ("Accept", "*/*"),
            ("User-Agent", "Pirap/0.2.0"),
            ("Host", "localhost:3000"),
        ]),
        body_bytes: ASKED.len() as u64,
        millis: 84,
        result: SendResult::Answered {
            status: 201,
            reason: redacted("Created"),
            headers: lines(&[
                ("content-type", media_type),
                ("content-length", &body_bytes.to_string()),
                ("date", "Wed, 30 Dec 2026 07:33:20 GMT"),
                ("location", "/orders/ord_1042"),
                ("cache-control", "no-store"),
                ("x-request-id", "req-7f31"),
            ]),
            body_bytes,
        },
        tests: Some(TestCount { passed: 2, all: 2 }),
    };
    let mut model = requests();
    let first = entry(100, "14:33:20", Actor::User, "feat/checkout", event);
    *model.entries.first_mut()? = Arc::new(first);
    Some((model, bodies))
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

pub(crate) fn show(
    shell: &mut Shell,
    name: &str,
    window: &mut Window,
    cx: &mut Context<Shell>,
) -> bool {
    shell.show(Menu::History, cx);
    if let Some((model, kept)) = whole_state(name) {
        shell.history.update(cx, |screen, cx| {
            let first = model.entries.first().cloned();
            screen.set(model, cx);
            if let Some(entry) = first {
                screen.open_whole(&entry, window, cx);
                screen.bodies_came(cursor(&entry), kept, cx);
            }
        });
        return true;
    }
    let Some(model) = history_state(name) else {
        return false;
    };
    shell.history.update(cx, |screen, cx| screen.set(model, cx));
    true
}
