use pirap_domain::request::{Body, RawLanguage};

use super::changed;
use crate::screens::request::model::RequestModel;

pub(super) fn state(name: &str) -> Option<RequestModel> {
    Some(match name {
        "body" => changed(|page| {
            let order = "{\n  \"items\": [\n    { \"sku\": \"SEED-1KG\", \"qty\": 2 }\n  ],\n  \"address_id\": 7\n}";
            page.request.body = Body::raw(RawLanguage::Json, order);
        }),
        _ => return None,
    })
}
