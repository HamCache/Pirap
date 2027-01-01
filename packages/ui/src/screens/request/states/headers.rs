use pirap_application::ports::{AddedHeader, AddedState, AddedValue};
use pirap_domain::{AuthData, HeaderEntry};

use super::changed;
use crate::screens::request::model::{Page, RequestModel};

pub(super) fn state(name: &str) -> Option<RequestModel> {
    Some(match name {
        "headers" => changed(typed),
        "headers-added" => changed(|page| {
            typed(page);
            added(page);
        }),
        _ => return None,
    })
}

fn typed(page: &mut Page) {
    let key = HeaderEntry {
        description: "Prevents duplicates".to_owned(),
        ..HeaderEntry::new("Idempotency-Key", "{{order_id}}")
    };
    let debug = HeaderEntry {
        enabled: false,
        description: "Only while testing".to_owned(),
        ..HeaderEntry::new("X-Debug", "1")
    };
    page.request.headers = vec![key, debug];
}

fn added(page: &mut Page) {
    let bearer = [("type", "bearer"), ("token", "{{api_token}}")];
    page.request.auth = Some(AuthData(
        bearer
            .into_iter()
            .map(|(field, value)| (field.to_owned(), value.into()))
            .collect(),
    ));
    let text = |text: &str| AddedValue::Text(text.to_owned());
    let header = |name, value, state| AddedHeader { name, value, state };
    page.around.added_headers = vec![
        header("Host", text("localhost:3000"), AddedState::Sent),
        header("User-Agent", text("Pirap/0.1"), AddedState::Sent),
        header("Accept", text("*/*"), AddedState::Sent),
        header(
            "Accept-Encoding",
            text("gzip, br, zstd"),
            AddedState::TurnedOff,
        ),
        header("Connection", text("keep-alive"), AddedState::Sent),
        header("Content-Type", text("application/json"), AddedState::Sent),
        header(
            "Content-Length",
            AddedValue::FoundWhenSent,
            AddedState::Sent,
        ),
        header("Cookie", AddedValue::FromTheCookies, AddedState::Sent),
    ];
}
