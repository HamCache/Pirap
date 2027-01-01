use std::collections::BTreeMap;

use pirap_domain::HeaderEntry;
use pirap_domain::request::{Body, FormRow, FormValue, GraphQl, Request};
use serde_json::value::RawValue;

use crate::ports::{PartContent, Payload, SendOrder};

fn entries(pairs: &[(String, String)]) -> Vec<HeaderEntry> {
    let pairs = pairs.iter();
    pairs
        .map(|(name, value)| HeaderEntry::new(name, value))
        .collect()
}

pub(crate) fn as_sent(request: &Request, order: &SendOrder) -> Request {
    Request {
        method: order.method.clone(),
        url: order.url.clone(),
        params: Vec::new(),
        path_variables: Vec::new(),
        headers: entries(&order.headers),
        body: body_as_sent(&request.body, &order.payload),
        ..request.clone()
    }
}

pub(crate) fn graphql_as_sent(written: &GraphQl, bytes: &[u8]) -> Option<GraphQl> {
    let sent: BTreeMap<String, Box<RawValue>> = serde_json::from_slice(bytes).ok()?;
    let text = |field: &str| serde_json::from_str::<String>(sent.get(field)?.get()).ok();
    Some(GraphQl {
        query: text("query")?,
        variables: sent.get("variables")?.get().to_owned(),
        operation: text("operationName").unwrap_or_default(),
        ..written.clone()
    })
}

fn body_as_sent(written: &Body, payload: &Payload) -> Body {
    match (written, payload) {
        (
            Body::Raw {
                language, extra, ..
            },
            Payload::Bytes { bytes, .. },
        ) => Body::Raw {
            language: *language,
            text: String::from_utf8_lossy(bytes).into_owned(),
            extra: extra.clone(),
        },
        (Body::GraphQl(graphql), Payload::Bytes { bytes, .. }) => {
            let sent = graphql_as_sent(graphql, bytes);
            Body::GraphQl(sent.unwrap_or_else(|| graphql.clone()))
        }
        (Body::Urlencoded { extra, .. }, Payload::Form(pairs)) => Body::Urlencoded {
            rows: entries(pairs),
            extra: extra.clone(),
        },
        (Body::FormData { rows, extra }, Payload::Multipart(parts)) => {
            let used = rows.iter().filter(|row| row.is_sent());
            let filled = used.zip(parts).map(|(row, part)| FormRow {
                name: part.name.clone(),
                value: match &part.content {
                    PartContent::Text(text) => FormValue::Value(text.clone()),
                    PartContent::Attached(_) => row.value.clone(),
                },
                content_type: part.content_type.clone().unwrap_or_default(),
                ..row.clone()
            });
            Body::FormData {
                rows: filled.collect(),
                extra: extra.clone(),
            }
        }
        (written, _) => written.clone(),
    }
}
