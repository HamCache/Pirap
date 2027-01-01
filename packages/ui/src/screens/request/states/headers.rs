use pirap_domain::HeaderEntry;

use super::changed;
use crate::screens::request::model::RequestModel;

pub(super) fn state(name: &str) -> Option<RequestModel> {
    Some(match name {
        "headers" => changed(|page| {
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
        }),
        _ => return None,
    })
}
