use super::changed;
use crate::screens::request::model::RequestModel;

pub(super) fn state(name: &str) -> Option<RequestModel> {
    Some(match name {
        "settings" => changed(|page| page.request.settings.timeout_ms = 30_000),
        _ => return None,
    })
}
