use serde::{Deserialize, Serialize};
use unicode_normalization::UnicodeNormalization;

use crate::text::text_value;

const ROOM_FOR_A_NUMBER: usize = 12;

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum NameError {
    #[error("the name is empty")]
    Empty,
    #[error("the name is longer than {limit} bytes")]
    TooLong { limit: usize },
    #[error("the name has the character {0:?}")]
    Character(char),
    #[error("the name starts with a dot")]
    LeadingDot,
    #[error("the name starts or ends with a space")]
    OuterSpace,
    #[error("the name ends with {0}, which Pirap keeps for its own files")]
    ReservedEnding(&'static str),
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct VarName(String);

text_value!(VarName, NameError);

impl VarName {
    pub const MAX_BYTES: usize = 255;

    pub fn parse(raw: &str) -> Result<Self, NameError> {
        if raw.is_empty() {
            return Err(NameError::Empty);
        }
        if raw.len() > Self::MAX_BYTES {
            return Err(NameError::TooLong {
                limit: Self::MAX_BYTES,
            });
        }
        if raw.trim() != raw {
            return Err(NameError::OuterSpace);
        }
        match raw
            .chars()
            .find(|c| c.is_control() || matches!(c, '{' | '}'))
        {
            Some(character) => Err(NameError::Character(character)),
            None => Ok(Self(raw.to_owned())),
        }
    }

    pub fn numbered(&self) -> impl Iterator<Item = Self> + use<> {
        let longest = Self::MAX_BYTES - ROOM_FOR_A_NUMBER;
        let start = cut_to_bytes(&self.0, longest).to_owned();
        (2_u32..).filter_map(move |n| Self::parse(&format!("{start}_{n}")).ok())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct FileStem(String);

text_value!(FileStem, NameError);

impl FileStem {
    pub const MAX_BYTES: usize = 200;

    const RESERVED_ENDINGS: [&'static str; 3] = [".secret", ".local", ".yaml"];

    pub fn parse(raw: &str) -> Result<Self, NameError> {
        let stem: String = raw.nfc().collect();
        if stem.is_empty() {
            return Err(NameError::Empty);
        }
        if stem.len() > Self::MAX_BYTES {
            return Err(NameError::TooLong {
                limit: Self::MAX_BYTES,
            });
        }
        if let Some(character) = stem.chars().find(|c| is_unsafe_in_a_file_name(*c)) {
            return Err(NameError::Character(character));
        }
        if stem.starts_with('.') {
            return Err(NameError::LeadingDot);
        }
        if stem.trim() != stem {
            return Err(NameError::OuterSpace);
        }
        match reserved_ending(&stem) {
            Some(ending) => Err(NameError::ReservedEnding(ending)),
            None => Ok(Self(stem)),
        }
    }

    pub fn from_name(name: &str) -> Result<Self, NameError> {
        let safe: String = name
            .nfc()
            .map(|c| if is_unsafe_in_a_file_name(c) { '-' } else { c })
            .collect();
        let start = safe.trim_start_matches(|c: char| c == '.' || c.is_whitespace());
        let mut stem = cut_to_bytes(start, Self::MAX_BYTES).trim_end().to_owned();
        while let Some(ending) = reserved_ending(&stem) {
            let dot = stem.len() - ending.len();
            stem.replace_range(dot..=dot, "-");
        }
        Self::parse(&stem)
    }

    pub fn numbered(name: &str) -> Result<impl Iterator<Item = Self> + use<>, NameError> {
        let first = Self::from_name(name)?;
        let longest = Self::MAX_BYTES - ROOM_FOR_A_NUMBER;
        let start = cut_to_bytes(first.as_str(), longest).to_owned();
        let numbered = (2_u32..).filter_map(move |n| Self::from_name(&format!("{start}-{n}")).ok());
        Ok(std::iter::once(first).chain(numbered))
    }

    pub fn clash_key(&self) -> String {
        clash_key(&self.0)
    }
}

pub fn clash_key(file: &str) -> String {
    if file.is_ascii() {
        return file.to_ascii_lowercase();
    }
    file.nfd().flat_map(folded_as_on_a_mac).nfc().collect()
}

fn folded_as_on_a_mac(c: char) -> impl Iterator<Item = char> {
    const DOTLESS_I: char = '\u{131}';

    let folded: Vec<char> = if c == DOTLESS_I {
        vec![c]
    } else {
        c.to_lowercase()
            .flat_map(char::to_uppercase)
            .flat_map(char::to_lowercase)
            .collect()
    };
    folded.into_iter()
}

fn is_unsafe_in_a_file_name(c: char) -> bool {
    c.is_control() || matches!(c, '/' | ':')
}

fn reserved_ending(stem: &str) -> Option<&'static str> {
    let lower = stem.to_ascii_lowercase();
    FileStem::RESERVED_ENDINGS
        .into_iter()
        .find(|ending| lower.ends_with(ending))
}

pub(crate) fn cut_to_bytes(text: &str, limit: usize) -> &str {
    if text.len() <= limit {
        return text;
    }
    let end = (0..=limit)
        .rev()
        .find(|index| text.is_char_boundary(*index))
        .unwrap_or(0);
    &text[..end]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_variable_name_takes_what_env_files_and_postman_use() {
        for name in ["base_url", "api-token", "auth.token", "รหัส", "a/b"] {
            assert_eq!(VarName::parse(name).unwrap().as_str(), name);
        }
    }

    #[test]
    fn a_variable_name_cannot_break_its_own_braces() {
        assert_eq!(VarName::parse(""), Err(NameError::Empty));
        assert_eq!(VarName::parse("a}}"), Err(NameError::Character('}')));
        assert_eq!(VarName::parse("a{b"), Err(NameError::Character('{')));
        assert_eq!(VarName::parse("a\nb"), Err(NameError::Character('\n')));
        assert_eq!(VarName::parse(" a"), Err(NameError::OuterSpace));
        assert_eq!(
            VarName::parse(&"a".repeat(256)),
            Err(NameError::TooLong { limit: 255 })
        );
    }

    #[test]
    fn a_taken_variable_name_gets_a_number_that_still_fits() {
        let choices = |name: &str| -> Vec<String> {
            let choices = VarName::parse(name).unwrap().numbered().take(2);
            choices.map(|name| name.to_string()).collect()
        };
        assert_eq!(choices("key"), ["key_2", "key_3"]);
        assert_eq!(
            choices(&"a".repeat(255))[0],
            format!("{}_2", "a".repeat(243))
        );
    }

    #[test]
    fn a_readable_name_stays_readable_as_a_file() {
        for (name, stem) in [
            ("Create order", "Create order"),
            ("สร้างคำสั่งซื้อ", "สร้างคำสั่งซื้อ"),
            ("GET /orders/:id", "GET -orders--id"),
            ("..hidden", "hidden"),
            (" padded ", "padded"),
            ("a\0b", "a-b"),
            (".env.local", "env-local"),
            ("x.SECRET", "x-SECRET"),
            ("x.yaml", "x-yaml"),
        ] {
            assert_eq!(FileStem::from_name(name).unwrap().as_str(), stem, "{name}");
        }
        assert_eq!(FileStem::from_name(" .. "), Err(NameError::Empty));
    }

    #[test]
    fn a_long_name_is_cut_between_characters() {
        let stem = FileStem::from_name(&"ก".repeat(100)).unwrap();
        assert_eq!(stem.as_str(), "ก".repeat(66));
    }

    #[test]
    fn a_name_that_is_taken_gets_a_number_that_still_fits() {
        let choices = |name: &str| -> Vec<String> {
            let choices = FileStem::numbered(name).unwrap().take(3);
            choices.map(|stem| stem.to_string()).collect()
        };
        assert_eq!(choices("a/b"), ["a-b", "a-b-2", "a-b-3"]);
        assert_eq!(choices(&"ก".repeat(66))[1], format!("{}-2", "ก".repeat(62)));
        assert!(FileStem::numbered("..").is_err());
    }

    #[test]
    fn both_spellings_of_an_accent_are_one_file() {
        let composed = FileStem::parse("caf\u{e9}").unwrap();
        let decomposed = FileStem::parse("cafe\u{301}").unwrap();
        assert_eq!(composed, decomposed);
    }

    #[test]
    fn names_that_differ_only_in_case_clash() {
        let upper = FileStem::parse("Dev").unwrap();
        let lower = FileStem::parse("dev").unwrap();
        assert_ne!(upper, lower);
        assert_eq!(upper.clash_key(), lower.clash_key());
    }

    #[test]
    fn names_that_are_one_file_on_a_mac_clash() {
        let key = |name: &str| FileStem::parse(name).unwrap().clash_key();
        for (one, other) in [
            ("\u{fb02}ow", "flow"),
            ("\u{fb01}x", "FIX"),
            ("stra\u{df}e", "STRASSE"),
            ("stra\u{1e9e}e", "strasse"),
            ("\u{3bf}\u{3c2}", "\u{39f}\u{3a3}"),
            ("\u{3bf}\u{3c2}", "\u{3bf}\u{3c3}"),
            ("te\u{17f}t", "test"),
            ("\u{b5}s", "\u{3bc}s"),
            ("\u{212a}ey", "key"),
            ("\u{130}d", "i\u{307}d"),
            ("\u{390}", "\u{1fd3}"),
            ("\u{3ac}\u{345}\u{301}", "\u{3ac}\u{301}\u{3b9}"),
        ] {
            assert_eq!(key(one), key(other), "{one} {other}");
        }
        for (one, other) in [("\u{131}d", "id"), ("\u{130}d", "id"), ("a", "\u{e0}")] {
            assert_ne!(key(one), key(other), "{one} {other}");
        }
    }

    #[test]
    fn a_stem_that_git_would_ignore_is_refused() {
        assert_eq!(
            FileStem::parse("orders.secret"),
            Err(NameError::ReservedEnding(".secret"))
        );
        assert_eq!(
            FileStem::parse("orders.Local"),
            Err(NameError::ReservedEnding(".local"))
        );
        assert_eq!(FileStem::parse(".git"), Err(NameError::LeadingDot));
        assert_eq!(FileStem::parse("a/b"), Err(NameError::Character('/')));
        assert_eq!(FileStem::parse("a:b"), Err(NameError::Character(':')));
    }
}
