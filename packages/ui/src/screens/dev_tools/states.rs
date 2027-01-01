use std::time::Duration;

use gpui_kit::{Context, Window};
use pirap_application::app_usage::{CpuPoint, UsageView};
use pirap_application::ports::{LineKind, ScriptMoment, UsageUnreadable};
use pirap_application::session::RequestOrigin;
use pirap_domain::{DevToolsTab, DocPath, Timestamp};

use super::console::ConsoleEntry;
use super::network::{NetworkEntry, Outcome};
use crate::dev::states::{DAY, HOUR, MINUTE, NOW, environment};
use crate::screens::request;
use crate::shell::Shell;

pub fn show(shell: &mut Shell, name: &str, window: &mut Window, cx: &mut Context<Shell>) -> bool {
    let (tab, messages, requests, detail) = match name {
        "console" => (DevToolsTab::Console, messages(), Vec::new(), None),
        "console-empty" => (DevToolsTab::Console, Vec::new(), Vec::new(), None),
        "network" => (DevToolsTab::Network, Vec::new(), requests(), None),
        "net-detail" => (DevToolsTab::Network, Vec::new(), requests(), Some(1)),
        "net-empty" => (DevToolsTab::Network, Vec::new(), Vec::new(), None),
        "performance" | "performance-unknown" => {
            (DevToolsTab::Performance, Vec::new(), Vec::new(), None)
        }
        _ => return false,
    };
    if !request::states::show(shell, "ok", window, cx) {
        return false;
    }
    shell.dev_tools.update(cx, |tools, cx| {
        tools.performance.usage = None;
        tools.performance.reading = match name {
            "performance" => Some(Ok(usage())),
            "performance-unknown" => Some(Err(UsageUnreadable)),
            _ => None,
        };
        tools.is_open = true;
        tools.tab = tab;
        let has_no_messages = messages.is_empty();
        tools.console.show(messages, has_no_messages);
        let has_no_requests = requests.is_empty();
        tools.network.show(requests, has_no_requests);
        if let Some(id) = detail {
            tools.network.detail(id);
        }
        cx.notify();
    });
    cx.notify();
    true
}

fn usage() -> UsageView {
    const SECONDS_APART: f32 = 60. / 29.;
    const PERCENTS: [u8; 30] = [
        6, 7, 5, 8, 22, 31, 18, 9, 7, 6, 8, 7, 12, 26, 14, 8, 6, 7, 6, 5, 7, 9, 8, 6, 7, 6, 8, 7,
        6, 7,
    ];
    let cpu_last_minute = PERCENTS
        .iter()
        .rev()
        .enumerate()
        .rev()
        .map(|(seconds_ago, &percent)| CpuPoint {
            age: Duration::from_secs_f32(seconds_ago as f32 * SECONDS_APART),
            percent_of_one_core: percent.into(),
        })
        .collect();
    UsageView {
        cpu_percent_of_one_core: Some(7.),
        cpu_last_minute,
        memory_bytes: 184_000_000,
        highest_memory_bytes: 212_000_000,
        running_for: Duration::from_secs(2 * 3600 + 14 * 60 + 8),
    }
}

fn at(millis_of_the_day: i64) -> Timestamp {
    Timestamp::from_millis(NOW - NOW.rem_euclid(DAY) + millis_of_the_day)
}

fn messages() -> Vec<ConsoleEntry> {
    let start = 14 * HOUR + 32 * MINUTE;
    let create = environment("create-order");
    let refund = environment("refund-order");
    let line = |id: u64,
                millis: i64,
                kind: LineKind,
                document: &DocPath,
                title: &str,
                moment: ScriptMoment,
                line: u32,
                text: &str| ConsoleEntry {
        id,
        at: at(start + millis),
        request: document.clone(),
        moves_seen: 0,
        document: document.clone(),
        title: title.to_owned(),
        moment,
        line: Some(line),
        kind,
        text: text.to_owned().into(),
        is_cut: false,
    };
    vec![
        line(
            1,
            7_112,
            LineKind::Log,
            &create,
            "Create order",
            ScriptMoment::BeforeRequest,
            3,
            "sending order for shop-7",
        ),
        line(
            2,
            7_114,
            LineKind::Log,
            &create,
            "Create order",
            ScriptMoment::BeforeRequest,
            4,
            "token ***",
        ),
        line(
            3,
            7_201,
            LineKind::Log,
            &create,
            "Create order",
            ScriptMoment::AfterAnswer,
            2,
            "{ \"id\": 1042, \"status\": \"pending\" }",
        ),
        line(
            4,
            7_203,
            LineKind::Warn,
            &create,
            "Create order",
            ScriptMoment::AfterAnswer,
            6,
            "stock is low: SEED-1KG has 3 left",
        ),
        line(
            5,
            9_480,
            LineKind::Error,
            &refund,
            "Refund order",
            ScriptMoment::AfterAnswer,
            4,
            "TypeError: cannot read property \"id\" of undefined",
        ),
    ]
}

fn requests() -> Vec<NetworkEntry> {
    let millis = |count: u64| Some(Duration::from_millis(count));
    let answered = |status: u16, reason: &str| Outcome::Answered {
        status,
        reason: reason.to_owned().into(),
    };
    let row = |id: u64,
               method: &str,
               url: &str,
               outcome: Outcome,
               origin: RequestOrigin,
               time: u64,
               size: Option<u64>| NetworkEntry {
        id,
        request: environment("create-order"),
        moves_seen: 0,
        origin,
        method: method.to_owned().into(),
        url: url.to_owned().into(),
        outcome,
        time: millis(time),
        dns: None,
        connect: None,
        waiting: None,
        receiving: None,
        size,
        sent: Vec::new(),
        received: Vec::new(),
    };
    let header = |name: &str, value: &str| (name.to_owned().into(), value.to_owned().into());
    let mut first = row(
        1,
        "POST",
        "http://localhost:3000/orders",
        answered(201, "Created"),
        RequestOrigin::Send,
        84,
        Some(312),
    );
    first.dns = millis(1);
    first.connect = millis(4);
    first.waiting = millis(72);
    first.receiving = millis(7);
    first.sent = vec![
        header("Authorization", "Bearer ***"),
        header("Content-Type", "application/json"),
        header("X-Tenant", "shop-7"),
    ];
    first.received = vec![
        header("Content-Type", "application/json; charset=utf-8"),
        header("Location", "/orders/1042"),
    ];
    vec![
        first,
        row(
            2,
            "GET",
            "http://localhost:3000/stock/SEED-1KG",
            answered(200, "OK"),
            RequestOrigin::Script,
            12,
            Some(96),
        ),
        row(
            3,
            "POST",
            "https://auth.example.com/token",
            answered(200, "OK"),
            RequestOrigin::Token,
            143,
            Some(1_100),
        ),
        row(
            4,
            "POST",
            "http://localhost:3000/refunds",
            answered(500, "Internal Server Error"),
            RequestOrigin::Send,
            31,
            Some(58),
        ),
        row(
            5,
            "GET",
            "https://api.example.com/health",
            Outcome::Failed("No connection".into()),
            RequestOrigin::Send,
            3_000,
            None,
        ),
    ]
}
