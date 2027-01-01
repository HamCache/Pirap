use pirap_domain::history::HeaderLine;
use pirap_domain::request::{Body, FormRow, FormValue, GraphQl, RawLanguage, Request};
use pirap_domain::secret::HIDDEN;
use pirap_domain::{
    DocPath, Event, Extra, HeaderEntry, KeptBodies, KeptBody, KeptContent, KeptRow, KeptValue,
    LoggedEntry, LoggedEvent, RedactedText,
};

use super::{SessionError, WorkspaceSession};
use crate::ports::HistoryCursor;
use crate::sending::graphql_as_sent;

const ADDED_BY_PIRAP: [&str; 6] = [
    "host",
    "user-agent",
    "accept",
    "accept-encoding",
    "connection",
    "transfer-encoding",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeptOfTheBody {
    Whole,
    FirstPart,
    Nothing,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reopened {
    pub path: DocPath,
    pub home: Option<DocPath>,
    pub body: KeptOfTheBody,
}

fn without_stars(text: &RedactedText) -> String {
    text.as_str().replace(HIDDEN, "")
}

fn rows_of(
    headers: &[HeaderLine<RedactedText>],
    written: Option<&[RedactedText]>,
) -> Vec<HeaderEntry> {
    let was_written = |name: &str| match written {
        Some(written) => written
            .iter()
            .any(|one| one.as_str().eq_ignore_ascii_case(name)),
        None => {
            let name = name.to_ascii_lowercase();
            !name.starts_with("content-") && !ADDED_BY_PIRAP.contains(&name.as_str())
        }
    };
    let row = |header: &HeaderLine<RedactedText>| {
        let name = header.name.as_str();
        let is_hidden = header.value.as_str().contains(HIDDEN);
        let is_kept = is_hidden || was_written(name);
        if !is_kept || name.eq_ignore_ascii_case("cookie") {
            return None;
        }
        let value = if is_hidden { "" } else { header.value.as_str() };
        Some(HeaderEntry {
            enabled: !is_hidden,
            ..HeaderEntry::new(name, value)
        })
    };
    headers.iter().filter_map(row).collect()
}

fn language_of(media_type: Option<&RedactedText>) -> RawLanguage {
    let media_type = media_type.map_or("", RedactedText::as_str);
    let essence = media_type.split(';').next().unwrap_or_default().trim();
    let essence = essence.to_ascii_lowercase();
    if essence.ends_with("json") {
        RawLanguage::Json
    } else if essence.ends_with("xml") {
        RawLanguage::Xml
    } else if essence.ends_with("html") {
        RawLanguage::Html
    } else if essence.ends_with("javascript") {
        RawLanguage::Javascript
    } else {
        RawLanguage::Text
    }
}

fn graphql_of(text: &str) -> Option<Body> {
    let sent = graphql_as_sent(&GraphQl::default(), text.as_bytes())?;
    Some(Body::GraphQl(GraphQl {
        query: sent.query.replace(HIDDEN, ""),
        variables: sent.variables.replace(HIDDEN, ""),
        operation: sent.operation.replace(HIDDEN, ""),
        extra: sent.extra,
    }))
}

fn body_of(kept: &KeptBody) -> Body {
    let raw = |language: RawLanguage, text: &RedactedText| Body::Raw {
        language,
        text: without_stars(text),
        extra: Extra::new(),
    };
    match &kept.content {
        KeptContent::Text { text } => raw(language_of(kept.media_type.as_ref()), text),
        KeptContent::GraphQl { text } => {
            graphql_of(text.as_str()).unwrap_or_else(|| raw(RawLanguage::Json, text))
        }
        KeptContent::Urlencoded { rows } => {
            let row = |row: &KeptRow<RedactedText>| {
                let (KeptValue::Text(value) | KeptValue::Attached(value)) = &row.value;
                HeaderEntry::new(without_stars(&row.name), without_stars(value))
            };
            Body::Urlencoded {
                rows: rows.iter().map(row).collect(),
                extra: Extra::new(),
            }
        }
        KeptContent::FormData { rows } => {
            let row = |row: &KeptRow<RedactedText>| FormRow {
                name: without_stars(&row.name),
                value: match &row.value {
                    KeptValue::Text(text) => FormValue::Value(without_stars(text)),
                    KeptValue::Attached(file) => FormValue::Attached(without_stars(file)),
                },
                content_type: row
                    .media_type
                    .as_ref()
                    .map(without_stars)
                    .unwrap_or_default(),
                enabled: true,
                description: String::new(),
                extra: Extra::new(),
            };
            Body::FormData {
                rows: rows.iter().map(row).collect(),
                extra: Extra::new(),
            }
        }
        KeptContent::Attached { file } => Body::Binary {
            file: without_stars(file),
            extra: Extra::new(),
        },
        KeptContent::Binary => Body::default(),
    }
}

fn kept_of(body: Option<&KeptBody>, body_bytes: u64) -> KeptOfTheBody {
    match body {
        Some(body) if matches!(body.content, KeptContent::Binary) => KeptOfTheBody::Nothing,
        Some(body) if body.is_cut => KeptOfTheBody::FirstPart,
        None if body_bytes > 0 => KeptOfTheBody::Nothing,
        Some(_) | None => KeptOfTheBody::Whole,
    }
}

impl WorkspaceSession {
    pub fn reopen(
        &self,
        entry: &LoggedEntry<RedactedText>,
    ) -> Result<Option<Reopened>, SessionError> {
        let LoggedEvent::Known(Event::RequestSent {
            document,
            method,
            url,
            headers,
            body_bytes,
            ..
        }) = &entry.event
        else {
            return Ok(None);
        };
        let bodies = self.history_bodies(HistoryCursor {
            at: entry.stamp.at,
            id: entry.stamp.id,
        })?;
        let written = bodies.as_ref().map(|kept| kept.written_headers.as_slice());
        let body = bodies
            .as_ref()
            .and_then(|KeptBodies { request, .. }| request.as_ref());
        let request = Request {
            method: without_stars(method),
            url: without_stars(url),
            headers: rows_of(headers, written),
            body: body.map(body_of).unwrap_or_default(),
            ..Request::default()
        };
        let home = self.request_item(document).and(document.enclosing_group());
        Ok(Some(Reopened {
            path: self.start_with(request),
            home,
            body: kept_of(body, *body_bytes),
        }))
    }
}
