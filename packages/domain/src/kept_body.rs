use serde::{Deserialize, Serialize};

use crate::redact::{RawText, RedactedText, Redactor};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeptBodies<T = RedactedText> {
    #[serde(default = "no_names", skip_serializing_if = "Vec::is_empty")]
    pub written_headers: Vec<T>,
    #[serde(default = "nothing", skip_serializing_if = "Option::is_none")]
    pub request: Option<KeptBody<T>>,
    #[serde(default = "nothing", skip_serializing_if = "Option::is_none")]
    pub answer: Option<KeptBody<T>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeptBody<T = RedactedText> {
    #[serde(default = "nothing", skip_serializing_if = "Option::is_none")]
    pub media_type: Option<T>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub is_cut: bool,
    pub content: KeptContent<T>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum KeptContent<T = RedactedText> {
    Text { text: T },
    GraphQl { text: T },
    Urlencoded { rows: Vec<KeptRow<T>> },
    FormData { rows: Vec<KeptRow<T>> },
    Attached { file: T },
    Binary,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeptRow<T = RedactedText> {
    pub name: T,
    pub value: KeptValue<T>,
    #[serde(default = "nothing", skip_serializing_if = "Option::is_none")]
    pub media_type: Option<T>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum KeptValue<T = RedactedText> {
    Text(T),
    Attached(T),
}

pub type StoredBodies = KeptBodies<RawText>;

fn nothing<T>() -> Option<T> {
    None
}

fn no_names<T>() -> Vec<T> {
    Vec::new()
}

impl<T> KeptContent<T> {
    fn map_text<U>(self, text: &mut dyn FnMut(T) -> U) -> KeptContent<U> {
        let mut rows = |rows: Vec<KeptRow<T>>| {
            let rows = rows.into_iter().map(|row| KeptRow {
                name: text(row.name),
                value: match row.value {
                    KeptValue::Text(value) => KeptValue::Text(text(value)),
                    KeptValue::Attached(file) => KeptValue::Attached(text(file)),
                },
                media_type: row.media_type.map(&mut *text),
            });
            rows.collect::<Vec<_>>()
        };
        match self {
            Self::Urlencoded { rows: list } => KeptContent::Urlencoded { rows: rows(list) },
            Self::FormData { rows: list } => KeptContent::FormData { rows: rows(list) },
            Self::Text { text: written } => KeptContent::Text {
                text: text(written),
            },
            Self::GraphQl { text: written } => KeptContent::GraphQl {
                text: text(written),
            },
            Self::Attached { file } => KeptContent::Attached { file: text(file) },
            Self::Binary => KeptContent::Binary,
        }
    }
}

impl<T> KeptBodies<T> {
    pub fn map_text<U>(self, mut text: impl FnMut(T) -> U) -> KeptBodies<U> {
        let written_headers = self.written_headers.into_iter().map(&mut text).collect();
        let mut body = |body: KeptBody<T>| KeptBody {
            media_type: body.media_type.map(&mut text),
            is_cut: body.is_cut,
            content: body.content.map_text(&mut text),
        };
        KeptBodies {
            written_headers,
            request: self.request.map(&mut body),
            answer: self.answer.map(&mut body),
        }
    }
}

impl StoredBodies {
    pub fn redact(self, redactor: &Redactor) -> KeptBodies {
        self.map_text(|text| redactor.redact_raw(text))
    }
}

impl KeptBodies {
    const LONGEST_NAME: usize = 1_000;
    const AROUND_A_TEXT: usize = 200;

    #[must_use]
    pub fn cut_to_json_bytes(mut self, limit: usize) -> Self {
        let mut room = Room(limit);
        room.take(4 * Self::AROUND_A_TEXT);
        self.written_headers
            .retain(|name| room.holds(name.json_bytes() + 1));
        for body in [&mut self.request, &mut self.answer].into_iter().flatten() {
            body.cut_to(&mut room);
        }
        self
    }
}

struct Room(usize);

impl Room {
    fn take(&mut self, bytes: usize) {
        self.0 = self.0.saturating_sub(bytes);
    }

    fn holds(&mut self, bytes: usize) -> bool {
        let fits = bytes <= self.0;
        if fits {
            self.take(bytes);
        }
        fits
    }

    fn cut(&mut self, text: &mut RedactedText) -> bool {
        let is_cut = text.json_bytes() > self.0;
        if is_cut {
            *text = text.cut_to_json_bytes(self.0);
        }
        self.take(text.json_bytes());
        is_cut
    }

    fn cut_name(&mut self, name: &mut RedactedText) {
        *name = name.cut_to_json_bytes(self.0.min(KeptBodies::LONGEST_NAME));
        self.take(name.json_bytes());
    }
}

impl KeptBody {
    fn cut_to(&mut self, room: &mut Room) {
        if let Some(media_type) = &mut self.media_type {
            room.cut_name(media_type);
        }
        self.is_cut |= match &mut self.content {
            KeptContent::Text { text } | KeptContent::GraphQl { text } => room.cut(text),
            KeptContent::Urlencoded { rows } | KeptContent::FormData { rows } => {
                cut_rows(rows, room)
            }
            KeptContent::Attached { file } => {
                room.cut_name(file);
                false
            }
            KeptContent::Binary => false,
        };
    }
}

fn cut_rows(rows: &mut Vec<KeptRow>, room: &mut Room) -> bool {
    let all = rows.len();
    let mut is_cut = false;
    let mut kept = 0;
    for row in rows.iter_mut() {
        if is_cut || !room.holds(KeptBodies::AROUND_A_TEXT) {
            break;
        }
        kept += 1;
        is_cut |= room.cut(&mut row.name);
        if let Some(media_type) = &mut row.media_type {
            room.cut_name(media_type);
        }
        is_cut |= match &mut row.value {
            KeptValue::Text(value) => room.cut(value),
            KeptValue::Attached(file) => {
                room.cut_name(file);
                false
            }
        };
    }
    rows.truncate(kept);
    is_cut || kept < all
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::secret::SecretValue;

    fn text(value: &str) -> RedactedText {
        Redactor::default().redact(value)
    }

    fn body(content: KeptContent) -> KeptBody {
        KeptBody {
            media_type: Some(text("application/json")),
            is_cut: false,
            content,
        }
    }

    fn rows(count: usize, value: &str) -> Vec<KeptRow> {
        let row = |number| KeptRow {
            name: text(&format!("field {number}")),
            value: KeptValue::Text(text(value)),
            media_type: Some(text("text/plain")),
        };
        (0..count).map(row).collect()
    }

    fn sent(request: KeptContent, answer: KeptContent) -> KeptBodies {
        KeptBodies {
            written_headers: vec![text("X-Trace")],
            request: Some(body(request)),
            answer: Some(body(answer)),
        }
    }

    fn written(text_of: &str) -> KeptContent {
        KeptContent::Text {
            text: text(text_of),
        }
    }

    fn every_content() -> Vec<KeptContent> {
        let mut form = rows(2, "a");
        form[1].value = KeptValue::Attached(text("receipt.pdf"));
        vec![
            written("{}"),
            KeptContent::GraphQl {
                text: text(r#"{"query":"{a}"}"#),
            },
            KeptContent::Urlencoded {
                rows: rows(2, "b c"),
            },
            KeptContent::FormData { rows: form },
            KeptContent::Attached {
                file: text("files/receipt.pdf"),
            },
            KeptContent::Binary,
        ]
    }

    #[test]
    fn every_kind_of_body_reads_back_as_it_was_written() {
        for content in every_content() {
            let mut bodies = sent(content.clone(), content);
            bodies.request.as_mut().unwrap().is_cut = true;
            let line = serde_json::to_string(&bodies).unwrap();
            let read: StoredBodies = serde_json::from_str(&line).unwrap();
            assert_eq!(read.redact(&Redactor::default()), bodies, "{line}");
        }
    }

    #[test]
    fn a_value_labelled_secret_later_is_hidden_when_a_body_is_read() {
        let in_a_form = KeptContent::Urlencoded {
            rows: rows(1, "hunter2"),
        };
        let bodies = sent(in_a_form, written("old hunter2"));
        let line = serde_json::to_string(&bodies).unwrap();
        let read: StoredBodies = serde_json::from_str(&line).unwrap();
        assert!(!format!("{read:?}").contains("hunter2"));
        let shown = read.redact(&Redactor::new([&SecretValue::new("hunter2")]));
        assert!(!format!("{shown:?}").contains("hunter2"));
        assert_eq!(shown.answer, Some(body(written("old ***"))));
    }

    #[test]
    fn the_request_gets_the_room_first_and_what_is_cut_says_so() {
        let bodies = sent(written(&"r".repeat(3_000)), written(&"a".repeat(3_000)));
        let cut = bodies.clone().cut_to_json_bytes(5_000);
        assert_eq!(cut.request, bodies.request);
        let answer = cut.answer.unwrap();
        assert!(answer.is_cut);
        let KeptContent::Text { text } = answer.content else {
            panic!("the answer stays a text");
        };
        assert!((500..3_000).contains(&text.as_str().len()), "{text}");
        assert_eq!(bodies.clone().cut_to_json_bytes(10_000), bodies);
    }

    #[test]
    fn a_cut_body_fits_whatever_its_letters_cost_in_json() {
        let of_ten = "\u{1}\"ก\\\n".repeat(10);
        let costly = of_ten.repeat(200);
        let many = || rows(300, &of_ten);
        let contents = [
            written(&costly),
            KeptContent::Urlencoded { rows: many() },
            KeptContent::FormData { rows: many() },
            KeptContent::Attached {
                file: text(&costly),
            },
        ];
        for content in contents {
            for limit in [1_000, 2_500, 20_000] {
                let cut = sent(content.clone(), written(&costly)).cut_to_json_bytes(limit);
                let line = serde_json::to_string(&cut).unwrap();
                assert!(line.len() <= limit, "{} for {limit}", line.len());
                assert!(cut.answer.unwrap().is_cut || limit == 20_000);
            }
        }
    }

    #[test]
    fn a_cut_never_leaves_a_piece_of_the_three_stars() {
        let hidden = Redactor::new([&SecretValue::new("hunter2")]).redact("abc hunter2 def");
        for limit in 4..7 {
            assert_eq!(hidden.cut_to_json_bytes(limit).as_str(), "abc ");
        }
        assert_eq!(hidden.cut_to_json_bytes(7).as_str(), "abc ***");
    }
}
