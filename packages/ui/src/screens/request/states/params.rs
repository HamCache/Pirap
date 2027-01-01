use pirap_domain::HeaderEntry;

use super::changed;
use crate::screens::request::model::RequestModel;

pub(super) fn state(name: &str) -> Option<RequestModel> {
    Some(match name {
        "params" => changed(|page| {
            let sent = HeaderEntry {
                description: "Send an email after ordering".to_owned(),
                ..HeaderEntry::new("notify", "true")
            };
            let tried = HeaderEntry {
                enabled: false,
                description: "Try without saving".to_owned(),
                ..HeaderEntry::new("dry_run", "true")
            };
            page.request.params = vec![sent, tried];
        }),
        "params-path" => changed(|page| {
            page.request
                .type_address("{{base_url}}/orders/:id/items/:sku?notify=true");
            "{{order_id}}".clone_into(&mut page.request.path_variables[0].value);
        }),
        _ => return None,
    })
}
