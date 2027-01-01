use std::sync::Arc;
use std::time::Instant;

use pirap_application::session::{LoadedSchema, SchemaProblem, UnreadyFile};
use pirap_domain::graphql::UnreadableSchema;
use pirap_domain::request::{Body, FormRow, FormValue, GraphQl, RawLanguage};
use pirap_domain::{Extra, HeaderEntry, Timestamp};

use super::changed;
use crate::dev::states::NOW;
use crate::screens::request::model::{Page, RequestModel};
use crate::screens::request::outcome::Reply;

fn form_row(name: &str, value: FormValue, description: &str) -> FormRow {
    FormRow {
        name: name.to_owned(),
        value,
        content_type: String::new(),
        enabled: true,
        description: description.to_owned(),
        extra: Extra::new(),
    }
}

fn form_of(page: &mut Page, file: &str) {
    let note = FormValue::Value("Gift wrap".to_owned());
    page.request.body = Body::FormData {
        rows: vec![
            form_row("note", note, ""),
            form_row(
                "receipt",
                FormValue::Attached(file.to_owned()),
                "PDF, up to 5 MB",
            ),
        ],
        extra: Extra::new(),
    };
}

fn binary_of(page: &mut Page, file: &str) {
    page.request.body = Body::Binary {
        file: file.to_owned(),
        extra: Extra::new(),
    };
}

fn graphql_of(page: &mut Page) {
    page.request.body = Body::GraphQl(GraphQl {
        query: "query Order($id: ID!) {\n  order(id: $id) { status total }\n}".to_owned(),
        variables: "{ \"id\": 1042 }".to_owned(),
        operation: String::new(),
        extra: Extra::new(),
    });
}

pub(super) fn state(name: &str) -> Option<RequestModel> {
    Some(match name {
        "body" => changed(|page| {
            let order = "{\n  \"items\": [\n    { \"sku\": \"SEED-1KG\", \"qty\": 2 }\n  ],\n  \"address_id\": 7\n}";
            page.request.body = Body::raw(RawLanguage::Json, order);
        }),
        "body-none" => changed(|page| {
            page.request.body = Body::None {
                extra: Extra::new(),
            };
        }),
        "body-form" => changed(|page| form_of(page, "")),
        "body-form-unready" => changed(|page| {
            form_of(page, "files/receipt.pdf");
            page.around
                .unready_files
                .insert("files/receipt.pdf".to_owned(), UnreadyFile::NotChosen);
        }),
        "body-urlencoded" => changed(|page| {
            page.request.body = Body::Urlencoded {
                rows: vec![
                    HeaderEntry::new("grant_type", "client_credentials"),
                    HeaderEntry::new("scope", "orders:write"),
                ],
                extra: Extra::new(),
            };
        }),
        "body-binary" => changed(|page| binary_of(page, "")),
        "body-binary-missing" => changed(|page| {
            binary_of(page, "files/photo.png");
            page.around
                .unready_files
                .insert("files/photo.png".to_owned(), UnreadyFile::Missing);
        }),
        "body-graphql" => changed(graphql_of),
        "body-graphql-loading" => changed(|page| {
            graphql_of(page);
            page.schema_load = Reply::Sending {
                since: Instant::now(),
            };
        }),
        "body-graphql-failed" => changed(|page| {
            graphql_of(page);
            page.schema_load = Reply::NoSchema(SchemaProblem::Unreadable {
                status: 200,
                why: UnreadableSchema::Refused("introspection is not allowed".to_owned()),
            });
        }),
        "body-graphql-loaded" => changed(|page| {
            graphql_of(page);
            page.around.schema = Some(LoadedSchema {
                at: Timestamp::from_millis(NOW),
                schema: Arc::default(),
            });
        }),
        _ => return None,
    })
}
