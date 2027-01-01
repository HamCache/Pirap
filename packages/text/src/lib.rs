#![forbid(unsafe_code)]

mod dates;
mod numbers;

use std::fmt::Write as _;

use gpui_kit::{App, Global, SharedString};
use pirap_domain::LanguageCode;

pub use dates::{Moment, TimeZone, set_time_zone};
pub use numbers::{digits, duration, megabytes, size};

include!(concat!(env!("OUT_DIR"), "/messages.rs"));

#[derive(Debug, PartialEq, Eq)]
pub struct Language {
    index: usize,
    pub code: &'static str,
    pub short: &'static str,
    pub name: &'static str,
    pub described: &'static str,
}

impl Language {
    pub fn english() -> &'static Self {
        &LANGUAGES[0]
    }

    pub fn of(code: &LanguageCode) -> &'static Self {
        LANGUAGES
            .iter()
            .find(|language| language.code == code.as_str())
            .unwrap_or_else(|| Self::english())
    }

    pub fn to_code(&self) -> LanguageCode {
        LanguageCode::parse(self.code).unwrap_or_default()
    }
}

struct Spoken(&'static Language);

impl Global for Spoken {}

const WORD_END: char = '\u{200b}';

pub fn without_word_ends(text: &SharedString) -> SharedString {
    if text.contains(WORD_END) {
        text.replace(WORD_END, "").into()
    } else {
        text.clone()
    }
}

pub fn language(cx: &App) -> &'static Language {
    cx.try_global::<Spoken>()
        .map_or_else(Language::english, |spoken| spoken.0)
}

pub fn speak(language: &'static Language, cx: &mut App) {
    cx.set_global(Spoken(language));
    cx.refresh_windows();
}

#[derive(Debug, Clone, Copy)]
enum Text {
    Same(&'static str),
    ByCount {
        one: &'static str,
        other: &'static str,
    },
}

struct Values<'a>(Vec<(&'static str, &'a str)>);

impl<'a, const N: usize> From<[(&'static str, &'a str); N]> for Values<'a> {
    fn from(values: [(&'static str, &'a str); N]) -> Self {
        Self(values.into())
    }
}

impl Values<'_> {
    fn get(&self, name: &str) -> &str {
        self.0
            .iter()
            .find_map(|(key, value)| (*key == name).then_some(*value))
            .unwrap_or_default()
    }

    fn fill(&self, template: &str) -> String {
        let mut filled = String::with_capacity(template.len() + 16);
        let mut rest = template;
        while let Some((before, tail)) = rest.split_once('{') {
            filled.push_str(before);
            let (name, after) = tail.split_once('}').unwrap_or((tail, ""));
            filled.push_str(self.get(name));
            rest = after;
        }
        filled.push_str(rest);
        filled
    }
}

struct Wording<'a> {
    text: Text,
    values: Values<'a>,
}

impl Wording<'_> {
    fn template(&self) -> &'static str {
        match self.text {
            Text::Same(text) => text,
            Text::ByCount { one, .. } if self.values.get("count") == "1" => one,
            Text::ByCount { other, .. } => other,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Emphasis {
    Plain,
    Strong,
    Code,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Span {
    pub text: String,
    pub emphasis: Emphasis,
}

const STRONG: &str = "**";
const CODE: &str = "`";

fn spans(template: &'static str) -> Vec<(&'static str, Emphasis)> {
    let mut found = Vec::new();
    let mut rest = template;
    while !rest.is_empty() {
        let mark = [(STRONG, Emphasis::Strong), (CODE, Emphasis::Code)]
            .into_iter()
            .filter_map(|(mark, emphasis)| {
                let start = rest.find(mark)?;
                let inside = &rest[start + mark.len()..];
                let length = inside.find(mark)?;
                Some((start, &inside[..length], emphasis, length + 2 * mark.len()))
            })
            .min_by_key(|(start, ..)| *start);
        let Some((start, inside, emphasis, length)) = mark else {
            found.push((rest, Emphasis::Plain));
            break;
        };
        if start > 0 {
            found.push((&rest[..start], Emphasis::Plain));
        }
        found.push((inside, emphasis));
        rest = &rest[start + length..];
    }
    found
}

impl Msg {
    pub fn text(&self, cx: &App) -> SharedString {
        self.in_language(language(cx))
    }

    pub fn in_language(&self, language: &Language) -> SharedString {
        let wording = wording(self, language.index);
        let template = wording.template();
        let has_marks = template.contains(STRONG) || template.contains(CODE);
        if wording.values.0.is_empty() && !has_marks {
            return SharedString::new_static(template);
        }
        let mut whole = String::new();
        for span in self.spans(language) {
            let _ = whole.write_str(&span.text);
        }
        whole.into()
    }

    pub fn spans(&self, language: &Language) -> Vec<Span> {
        let wording = wording(self, language.index);
        spans(wording.template())
            .into_iter()
            .map(|(text, emphasis)| Span {
                text: wording.values.fill(text),
                emphasis,
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn thai() -> &'static Language {
        Language::of(&LanguageCode::parse("th").unwrap())
    }

    #[test]
    fn an_unknown_language_is_english() {
        assert_eq!(
            Language::of(&LanguageCode::parse("fr").unwrap()),
            Language::english()
        );
        assert_eq!(thai().short, "TH");
        assert_eq!(thai().to_code().as_str(), "th");
    }

    #[test]
    fn a_count_picks_its_form() {
        let entries = |count: &str| Msg::CommonEntries {
            count: count.to_owned(),
        };
        assert_eq!(entries("1").in_language(Language::english()), "1 entry");
        assert_eq!(
            entries("1,284").in_language(Language::english()),
            "1,284 entries"
        );
        assert_eq!(entries("1").in_language(thai()), "1 รายการ");
    }

    #[test]
    fn a_value_with_marks_stays_as_typed() {
        let message = Msg::ExportDone {
            file: "a`b{count}**c".to_owned(),
        };
        assert_eq!(
            message.spans(Language::english()),
            [Span {
                text: "Saved a`b{count}**c".to_owned(),
                emphasis: Emphasis::Strong,
            }]
        );
    }

    #[test]
    fn marks_split_a_sentence() {
        let message = Msg::EnvironmentSecretsAt {
            file: "environments/dev.secret".to_owned(),
        };
        let spans = message.spans(Language::english());
        assert_eq!(
            spans.iter().map(|span| span.emphasis).collect::<Vec<_>>(),
            [Emphasis::Plain, Emphasis::Code, Emphasis::Plain]
        );
        assert_eq!(spans[1].text, "environments/dev.secret");
        assert!(!message.in_language(thai()).contains('`'));
    }
}
