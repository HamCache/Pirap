use std::collections::BTreeMap;

use pirap_application::ports::{Answer, ScriptFault, ScriptMoment, ScriptOrder, ScriptValue};
use pirap_domain::request::{AuthKind, Body, FormRow, FormValue, GraphQl, RawLanguage, Request};
use pirap_domain::{AuthData, Extra, HeaderEntry, Level};
use serde::Deserialize;
use serde_json::{Value, json};

const NEW_FILE: &str = "pm.request.body.file";

pub(crate) fn facts(order: &ScriptOrder) -> String {
    let info = &order.info;
    let values = |wanted: fn(&Level) -> bool| -> Value {
        order
            .levels_nearest_first
            .iter()
            .find(|level| wanted(&level.level))
            .map_or_else(|| json!({}), |level| value_facts(&level.values))
    };
    let layers: Vec<Value> = order
        .levels_nearest_first
        .iter()
        .filter(|level| level.level != Level::Run)
        .map(|level| match level.level {
            Level::Environment => json!({ "level": "environment" }),
            Level::Collection => json!({ "level": "collection" }),
            Level::Global => json!({ "level": "global" }),
            Level::Run | Level::Flow | Level::Folder { .. } => {
                json!({ "values": value_facts(&level.values) })
            }
        })
        .collect();
    json!({
        "isBefore": order.moment == ScriptMoment::BeforeRequest,
        "info": {
            "scriptName": order.name,
            "requestId": info.request_id,
            "requestName": info.request_name,
            "environmentName": info.environment_name,
            "location": info.location,
            "iteration": info.iteration,
            "iterations": info.iterations,
        },
        "run": values(|level| *level == Level::Run),
        "environment": values(|level| *level == Level::Environment),
        "collection": values(|level| *level == Level::Collection),
        "global": values(|level| *level == Level::Global),
        "layers": layers,
        "request": request_facts(&order.request),
        "response": order.answer.as_deref().map(|answer| answer_facts(0, answer)),
    })
    .to_string()
}

fn value_facts(values: &BTreeMap<String, ScriptValue>) -> Value {
    values
        .iter()
        .map(|(name, value)| {
            let fact = match value {
                ScriptValue::Text(text) => json!(text),
                ScriptValue::Json(json) => json!({ "json": json }),
            };
            (name.clone(), fact)
        })
        .collect()
}

pub(crate) fn answer_facts(id: usize, answer: &Answer) -> Value {
    json!({
        "id": id,
        "code": answer.status,
        "reason": answer.reason,
        "headers": answer.headers,
        "time": u64::try_from(answer.timings.total.as_millis()).unwrap_or(u64::MAX),
        "size": answer.body_size,
    })
}

fn request_facts(request: &Request) -> Value {
    json!({
        "method": request.method,
        "url": request.url,
        "params": rows(&request.params),
        "pathVariables": rows(&request.path_variables),
        "headers": rows(&request.headers),
        "body": body_facts(&request.body),
    })
}

fn rows(entries: &[HeaderEntry]) -> Vec<Value> {
    entries
        .iter()
        .enumerate()
        .map(|(at, entry)| {
            let mut row = json!({ "at": at, "key": entry.name, "value": entry.value });
            if !entry.enabled {
                row["disabled"] = json!(true);
            }
            row
        })
        .collect()
}

fn body_facts(body: &Body) -> Value {
    match body {
        Body::None { .. } => json!({ "mode": "none" }),
        Body::FormData { rows, .. } => json!({
            "mode": "formdata",
            "rows": rows.iter().enumerate().map(|(at, row)| form_row(at, row)).collect::<Vec<_>>(),
        }),
        Body::Urlencoded { rows: entries, .. } => {
            json!({ "mode": "urlencoded", "rows": rows(entries) })
        }
        Body::Raw { language, text, .. } => json!({
            "mode": "raw",
            "raw": text,
            "options": { "raw": { "language": language } },
        }),
        Body::Binary { file, .. } => json!({ "mode": "file", "file": { "src": file } }),
        Body::GraphQl(graphql) => json!({
            "mode": "graphql",
            "graphql": {
                "query": graphql.query,
                "variables": graphql.variables,
                "operationName": graphql.operation,
            },
        }),
    }
}

fn form_row(at: usize, row: &FormRow) -> Value {
    let mut facts = json!({ "at": at, "key": row.name });
    match &row.value {
        FormValue::Value(value) => {
            facts["type"] = json!("text");
            facts["value"] = json!(value);
        }
        FormValue::Attached(path) => {
            facts["type"] = json!("file");
            facts["src"] = json!(path);
        }
    }
    if !row.content_type.is_empty() {
        facts["contentType"] = json!(row.content_type);
    }
    if !row.enabled {
        facts["disabled"] = json!(true);
    }
    facts
}

#[derive(Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Parts {
    method: Option<String>,
    url: Option<String>,
    params: Option<Vec<Row>>,
    path_variables: Option<Vec<Row>>,
    headers: Option<Vec<Row>>,
    body: Option<NewBody>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Row {
    at: Option<usize>,
    key: String,
    value: String,
    disabled: bool,
    file: Option<String>,
    #[serde(default)]
    content_type: String,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "mode", rename_all = "lowercase")]
enum NewBody {
    None,
    Raw {
        raw: String,
        language: Option<Value>,
    },
    Urlencoded {
        rows: Vec<Row>,
    },
    Formdata {
        rows: Vec<Row>,
    },
    #[serde(rename_all = "camelCase")]
    Graphql {
        query: String,
        variables: String,
        operation_name: String,
    },
    File {
        file: String,
    },
}

pub(crate) fn changed(original: &Request, parts: &str) -> Result<Request, ScriptFault> {
    let parts = read(parts)?;
    let mut request = original.clone();
    if let Some(method) = parts.method {
        request.method = method;
    }
    if let Some(url) = parts.url {
        request.url = url;
    }
    if let Some(rows) = parts.params {
        request.params = entries(&original.params, rows);
    }
    if let Some(rows) = parts.path_variables {
        request.path_variables = entries(&original.path_variables, rows);
    }
    if let Some(rows) = parts.headers {
        request.headers = entries(&original.headers, rows);
    }
    if let Some(body) = parts.body {
        request.body = new_body(&original.body, body)?;
    }
    Ok(request)
}

pub(crate) fn sent_by_script(parts: &str) -> Result<Request, ScriptFault> {
    let no_auth = (AuthKind::FIELD.to_owned(), json!(AuthKind::None.key()));
    let request = Request {
        auth: Some(AuthData(Extra::from([no_auth]))),
        ..Request::default()
    };
    changed(&request, parts)
}

fn read(parts: &str) -> Result<Parts, ScriptFault> {
    serde_json::from_str(parts)
        .map_err(|error| ScriptFault::Thrown(format!("Error: the request cannot be read: {error}")))
}

fn entries(original: &[HeaderEntry], rows: Vec<Row>) -> Vec<HeaderEntry> {
    rows.into_iter()
        .map(|row| {
            let known = row.at.and_then(|at| original.get(at)).cloned();
            HeaderEntry {
                name: row.key,
                value: row.value,
                enabled: !row.disabled,
                ..known.unwrap_or_else(|| HeaderEntry {
                    name: String::new(),
                    value: String::new(),
                    enabled: true,
                    description: String::new(),
                    extra: Extra::new(),
                })
            }
        })
        .collect()
}

fn new_body(original: &Body, body: NewBody) -> Result<Body, ScriptFault> {
    let new_file = || ScriptFault::NotSupported(NEW_FILE.to_owned());
    Ok(match body {
        NewBody::None => Body::default(),
        NewBody::Raw { raw, language } => Body::Raw {
            language: language
                .and_then(|name| serde_json::from_value(name).ok())
                .unwrap_or(RawLanguage::Text),
            text: raw,
            extra: Extra::new(),
        },
        NewBody::Urlencoded { rows } => {
            let known = match original {
                Body::Urlencoded { rows, .. } => rows.as_slice(),
                _ => &[],
            };
            Body::Urlencoded {
                rows: entries(known, rows),
                extra: Extra::new(),
            }
        }
        NewBody::Formdata { rows } => {
            let known = match original {
                Body::FormData { rows, .. } => rows.as_slice(),
                _ => &[],
            };
            let is_chosen = |file: &String| {
                known
                    .iter()
                    .any(|row| matches!(&row.value, FormValue::Attached(path) if path == file))
            };
            if rows
                .iter()
                .filter_map(|row| row.file.as_ref())
                .any(|file| !is_chosen(file))
            {
                return Err(new_file());
            }
            Body::FormData {
                rows: rows
                    .into_iter()
                    .map(|row| new_form_row(known, row))
                    .collect(),
                extra: Extra::new(),
            }
        }
        NewBody::Graphql {
            query,
            variables,
            operation_name,
        } => Body::GraphQl(GraphQl {
            query,
            variables,
            operation: operation_name,
            extra: Extra::new(),
        }),
        NewBody::File { file } => match original {
            Body::Binary { file: chosen, .. } if *chosen == file => original.clone(),
            _ => return Err(new_file()),
        },
    })
}

fn new_form_row(known: &[FormRow], row: Row) -> FormRow {
    let original = row.at.and_then(|at| known.get(at));
    FormRow {
        name: row.key,
        value: row
            .file
            .map_or(FormValue::Value(row.value), FormValue::Attached),
        content_type: row.content_type,
        enabled: !row.disabled,
        description: original.map_or_else(String::new, |row| row.description.clone()),
        extra: original.map_or_else(Extra::new, |row| row.extra.clone()),
    }
}
