use pirap_application::ports::{AddedHeader, AddedState, AddedValue};
use pirap_application::session::HeaderSetAt;
use pirap_domain::{AuthData, DocPath, HeaderEntry, HeaderSet};

use super::changed;
use crate::screens::request::model::{Page, Question, RequestModel};

pub(super) fn state(name: &str) -> Option<RequestModel> {
    Some(match name {
        "headers" => changed(typed),
        "headers-added" => changed(|page| {
            typed(page);
            added(page);
        }),
        "set-name" => asking(|path| Question::HeaderSetName { path, of: None }),
        "set-delete" => asking(|path| Question::DeleteHeaderSet {
            path,
            set: HeaderSetAt {
                position: 0,
                name: "JSON API".into(),
            },
        }),
        "header-sets" => changed(|page| {
            typed(page);
            sets(page);
        }),
        _ => return None,
    })
}

fn asking(question: impl FnOnce(DocPath) -> Question) -> RequestModel {
    let mut model = changed(sets);
    let path = model.page.as_ref().map(|page| page.item.path.clone());
    model.question = path.map(question);
    model
}

fn sets(page: &mut Page) {
    let set = |name: &str, headers: &[(&str, &str)]| HeaderSet {
        name: name.to_owned(),
        headers: (headers.iter())
            .map(|(name, value)| HeaderEntry::new(*name, *value))
            .collect(),
        extra: Default::default(),
    };
    page.around.header_sets = vec![
        set(
            "JSON API",
            &[
                ("Content-Type", "application/json"),
                ("Accept", "application/json"),
            ],
        ),
        set("No cache", &[("Cache-Control", "no-cache")]),
    ];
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
