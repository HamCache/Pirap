use std::path::Path;

use pirap_domain::{KeptBodies, KeptBody, KeptContent, KeptRow, KeptValue, RedactedText, Redactor};

use crate::ports::{Answer, Part, PartContent, Payload};
use crate::privacy::Privacy;

pub(super) struct Hiding<'a> {
    pub used: Redactor,
    pub privacy: &'a Privacy,
    pub folder: &'a Path,
}

pub(super) struct WhatWasSent<'a> {
    pub headers: &'a [(String, String)],
    pub payload: &'a Payload,
    pub is_graphql: bool,
}

const MOST_KEPT: usize = 1_000_000;
const LEAST_MARGIN: usize = 256 * 1024;
const MARGIN_FOR_EACH_BYTE_OF_A_SECRET: usize = 36;

struct Start {
    text: RedactedText,
    is_cut: bool,
}

const BYTE_ORDER_MARK: char = '\u{feff}';

fn names_a_text(media_type: &str) -> bool {
    let (kind, name) = media_type.split_once('/').unwrap_or_default();
    kind == "text"
        || name.ends_with("+json")
        || name.ends_with("+xml")
        || matches!(
            name,
            "json"
                | "x-ndjson"
                | "ndjson"
                | "jsonl"
                | "x-jsonl"
                | "x-jsonlines"
                | "xml"
                | "html"
                | "javascript"
                | "ecmascript"
                | "x-javascript"
                | "markdown"
                | "graphql"
                | "x-www-form-urlencoded"
        )
}

fn is_a_picture(media_type: &str) -> bool {
    media_type.starts_with("image/") && media_type != "image/svg+xml"
}

fn charset_of(content_type: &str) -> Option<String> {
    let mut parameters = content_type.split(';').skip(1);
    parameters.find_map(|parameter| {
        let (name, value) = parameter.split_once('=')?;
        let value = value.trim().trim_matches(['"', '\'']);
        let is_charset = name.trim().eq_ignore_ascii_case("charset");
        is_charset.then(|| value.to_ascii_lowercase())
    })
}

fn utf_16(bytes: &[u8], unit: impl Fn([u8; 2]) -> u16) -> String {
    let units = bytes.as_chunks().0.iter().map(|pair| unit(*pair));
    char::decode_utf16(units)
        .map(|letter| letter.unwrap_or(char::REPLACEMENT_CHARACTER))
        .collect()
}

fn charset_in_use(content_type: &str, body: &[u8]) -> Option<String> {
    match body {
        [0xff, 0xfe, ..] => Some("utf-16le".to_owned()),
        [0xfe, 0xff, ..] => Some("utf-16be".to_owned()),
        [0xef, 0xbb, 0xbf, ..] => None,
        _ => charset_of(content_type),
    }
}

fn is_utf_8(start: &[u8]) -> bool {
    std::str::from_utf8(start).map_or_else(|error| error.error_len().is_none(), |_| true)
}

fn text_of(content_type: &str, body: &[u8]) -> Option<String> {
    let media_type = content_type.split(';').next().unwrap_or_default();
    let media_type = media_type.trim().to_ascii_lowercase();
    if is_a_picture(&media_type) {
        return None;
    }
    let text = match charset_in_use(content_type, body).as_deref() {
        Some("utf-16le" | "utf-16") => utf_16(body, u16::from_le_bytes),
        Some("utf-16be") => utf_16(body, u16::from_be_bytes),
        _ if body.contains(&0) => return None,
        Some("iso-8859-1" | "latin1") => body.iter().copied().map(char::from).collect(),
        None | Some("utf-8" | "utf8" | "us-ascii") if names_a_text(&media_type) => {
            String::from_utf8_lossy(body).into_owned()
        }
        _ => String::from_utf8(body.to_vec()).ok()?,
    };
    Some(match text.strip_prefix(BYTE_ORDER_MARK) {
        Some(rest) => rest.to_owned(),
        None => text,
    })
}

fn content_type(headers: &[(String, String)]) -> &str {
    let mut named = headers.iter();
    named
        .find(|(name, _)| name.eq_ignore_ascii_case("content-type"))
        .map_or("", |(_, value)| value.as_str())
}

impl Hiding<'_> {
    pub(super) fn text(&self, name: Option<&str>, text: &str) -> RedactedText {
        self.privacy.hide(name, self.used.redact(text).as_str())
    }

    fn margin(&self) -> usize {
        let longest = self.used.longest_secret();
        let longest = longest.max(self.privacy.known.longest_secret());
        let margin = longest.saturating_mul(MARGIN_FOR_EACH_BYTE_OF_A_SECRET);
        margin.max(LEAST_MARGIN)
    }

    fn start_of(&self, name: Option<&str>, text: &str) -> Start {
        let hide = |text: &str| {
            let hidden = self.used.redact(text);
            let hidden = match name {
                Some(_) => self.privacy.hide(name, hidden.as_str()),
                None => hidden,
            };
            self.privacy.hide_body(hidden.as_str())
        };
        let margin = self.margin();
        let looked_at = text.floor_char_boundary(MOST_KEPT.saturating_add(margin));
        if looked_at == text.len() {
            return Start {
                text: hide(text),
                is_cut: false,
            };
        }
        Start {
            text: hide(&text[..looked_at]).without_the_last(margin),
            is_cut: true,
        }
    }

    fn file(&self, file: &Path) -> RedactedText {
        let here = file.strip_prefix(self.folder).ok();
        let shown = here.or_else(|| file.file_name().map(Path::new));
        self.text(None, &shown.unwrap_or(Path::new("")).to_string_lossy())
    }

    fn media_type(&self, content_type: &str) -> Option<RedactedText> {
        (!content_type.is_empty()).then(|| self.text(None, content_type))
    }

    fn row(&self, name: &str, value: &str, is_cut: &mut bool) -> KeptRow {
        let value = self.start_of(Some(name), value);
        *is_cut |= value.is_cut;
        KeptRow {
            name: self.text(None, name),
            value: KeptValue::Text(value.text),
            media_type: None,
        }
    }

    fn part(&self, part: &Part, is_cut: &mut bool) -> KeptRow {
        let row = match &part.content {
            PartContent::Text(text) => self.row(&part.name, text, is_cut),
            PartContent::Attached(file) => KeptRow {
                name: self.text(None, &part.name),
                value: KeptValue::Attached(self.file(file)),
                media_type: None,
            },
        };
        let media_type = part.content_type.as_deref().unwrap_or_default();
        KeptRow {
            media_type: self.media_type(media_type),
            ..row
        }
    }

    fn finds_a_secret_in(&self, text: &str) -> bool {
        self.used.finds_a_secret_in(text)
            || self.privacy.known.finds_a_secret_in(text)
            || !self.privacy.finder.parts_in_a_body(text).is_empty()
    }

    fn hides_every_secret_in_utf_8(&self, latin_1: &str) -> bool {
        let hidden = self.used.redact(latin_1);
        let hidden = self.privacy.known.redact(hidden.as_str());
        let letters = hidden.as_str().chars();
        let bytes: Vec<u8> = letters.filter_map(|one| u8::try_from(one).ok()).collect();
        let as_utf_8 = String::from_utf8_lossy(&bytes);
        !self.used.finds_a_secret_in(&as_utf_8) && !self.privacy.known.finds_a_secret_in(&as_utf_8)
    }

    fn text_that_fits(&self, content_type: &str, body: &[u8]) -> Option<String> {
        let named = text_of(content_type, body)?;
        let other_order: Option<fn([u8; 2]) -> u16> =
            match charset_in_use(content_type, body).as_deref() {
                Some("utf-16le" | "utf-16") => Some(u16::from_be_bytes),
                Some("utf-16be") => Some(u16::from_le_bytes),
                Some("iso-8859-1" | "latin1") => None,
                _ => return Some(named),
            };
        let most_kept = MOST_KEPT.saturating_add(self.margin());
        let start = &body[..body.len().min(most_kept.saturating_mul(2))];
        let start_as_named = &named[..named.floor_char_boundary(most_kept)];
        let is_found_as_named = self.finds_a_secret_in(start_as_named);
        let is_found_as_utf_8 = self.finds_a_secret_in(&String::from_utf8_lossy(start));
        if is_found_as_utf_8 && (is_utf_8(start) || !is_found_as_named) {
            return (!body.contains(&0)).then(|| String::from_utf8_lossy(body).into_owned());
        }
        let is_latin_1 = other_order.is_none();
        if is_found_as_utf_8 && is_latin_1 && !self.hides_every_secret_in_utf_8(start_as_named) {
            return None;
        }
        let is_found_turned =
            || other_order.is_some_and(|unit| self.finds_a_secret_in(&utf_16(start, unit)));
        (is_found_as_named || !is_found_turned()).then_some(named)
    }

    fn bytes(&self, content_type: &str, bytes: &[u8], is_graphql: bool) -> Option<KeptBody> {
        if bytes.is_empty() {
            return None;
        }
        let text = self.text_that_fits(content_type, bytes);
        let start = text.map(|text| self.start_of(None, &text));
        let is_cut = start.as_ref().is_some_and(|start| start.is_cut);
        let content = match start {
            None => KeptContent::Binary,
            Some(Start { text, .. }) if is_graphql => KeptContent::GraphQl { text },
            Some(Start { text, .. }) => KeptContent::Text { text },
        };
        Some(KeptBody {
            media_type: self.media_type(content_type),
            is_cut,
            content,
        })
    }

    fn request(&self, sent: &WhatWasSent<'_>) -> Option<KeptBody> {
        let typed = content_type(sent.headers);
        let mut is_cut = false;
        let content = match sent.payload {
            Payload::Empty => return None,
            Payload::Bytes {
                content_type,
                bytes,
            } => {
                let added = content_type.as_deref().unwrap_or_default();
                let named = if typed.is_empty() { added } else { typed };
                return self.bytes(named, bytes, sent.is_graphql);
            }
            Payload::Form(rows) => {
                let rows = rows.iter();
                let row = |(name, value): &(String, String)| self.row(name, value, &mut is_cut);
                KeptContent::Urlencoded {
                    rows: rows.map(row).collect(),
                }
            }
            Payload::Multipart(parts) => {
                let parts = parts.iter().map(|part| self.part(part, &mut is_cut));
                KeptContent::FormData {
                    rows: parts.collect(),
                }
            }
            Payload::Attached(file) => KeptContent::Attached {
                file: self.file(file),
            },
        };
        Some(KeptBody {
            media_type: self.media_type(typed),
            is_cut,
            content,
        })
    }

    pub(super) fn bodies(&self, sent: &WhatWasSent<'_>, answer: Option<&Answer>) -> KeptBodies {
        let names = sent.headers.iter().map(|(name, _)| self.text(None, name));
        let answer = answer.and_then(|answer| {
            let body = self.bytes(content_type(&answer.headers), &answer.body, false)?;
            Some(KeptBody {
                is_cut: body.is_cut || answer.is_body_cut,
                ..body
            })
        });
        KeptBodies {
            written_headers: names.collect(),
            request: self.request(sent),
            answer,
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use pirap_domain::SecretValue;

    use super::*;

    #[test]
    fn only_a_body_that_reads_as_text_is_kept_as_text() {
        let kept = |content_type, body: &[u8]| text_of(content_type, body);
        let some = |text: &str| Some(text.to_owned());
        assert_eq!(kept("application/problem+json", b"{}"), some("{}"));
        assert_eq!(kept("", b"plain"), some("plain"));
        assert_eq!(kept("", &[255, 1]), None);
        assert_eq!(kept("application/octet-stream", &[b'a', 0]), None);
        assert_eq!(kept("text/plain", &[b'a', 0]), None);
        assert_eq!(kept("image/png", b"not really"), None);
        assert_eq!(kept("image/svg+xml", b"<svg/>"), some("<svg/>"));
        assert_eq!(kept("text/plain", &[b'a', 255]), some("a\u{fffd}"));
        assert_eq!(kept("text/plain", b"\xef\xbb\xbfa"), some("a"));
        let latin = "text/plain; Charset=\"ISO-8859-1\"";
        assert_eq!(kept(latin, &[b'c', 0xe9]), some("cé"));
        assert_eq!(kept("text/plain; charset=utf-16", b"a\0b\0"), some("ab"));
        assert_eq!(kept("text/plain", b"\xfe\xff\0a"), some("a"));
        assert_eq!(kept("text/plain; charset=tis-620", &[0xa1]), None);
    }

    #[test]
    fn a_long_text_is_hidden_first_and_its_end_is_not_looked_at() {
        let secret = SecretValue::new("blue-horse-7");
        let privacy = Privacy {
            finder: Arc::default(),
            known: Arc::new(Redactor::new([&secret])),
            secret_names: Arc::default(),
            knows_every_secret: true,
        };
        let of_the_send = SecretValue::new("old-owl");
        let hiding = Hiding {
            used: Redactor::new([&of_the_send]),
            privacy: &privacy,
            folder: Path::new("/work/shop"),
        };
        let edge = MOST_KEPT + LEAST_MARGIN;
        for before in [MOST_KEPT - 6, edge - 6, edge - 12, edge] {
            let text = format!("{}blue-horse-7{}", "-".repeat(before), " ".repeat(edge));
            let start = hiding.start_of(None, &text);
            assert!(start.is_cut);
            assert!(!start.text.as_str().contains('b'), "{before}");
            assert!(start.text.as_str().len() <= MOST_KEPT);
            assert!(start.text.as_str().len() > MOST_KEPT - 20);
        }
        let login = format!(r#"{{"access_token":"{}"}}"#, "green ".repeat(edge));
        let start = hiding.start_of(None, &login);
        assert!(!start.text.as_str().contains("green"));
        let short = |name, text| {
            let start = hiding.start_of(name, text);
            assert!(!start.is_cut);
            start.text.to_string()
        };
        assert_eq!(short(None, "blue-horse-7 and old-owl"), "*** and ***");
        assert_eq!(short(Some("client_secret"), "green field"), "***");
        assert_eq!(short(Some("page"), "green field"), "green field");
    }
}
