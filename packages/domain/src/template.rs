use std::ops::Range;

use crate::name::VarName;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Placeholder {
    pub range: Range<usize>,
    pub name: VarName,
}

pub fn placeholders(text: &str) -> Vec<Placeholder> {
    let mut found = Vec::new();
    let mut from = 0;
    while let Some(opened) = text[from..].find("{{") {
        let mut start = from + opened;
        while text[start + 2..].starts_with('{') {
            start += 1;
        }
        let Some(length) = text[start + 2..].find("}}") else {
            break;
        };
        let inside = &text[start + 2..start + 2 + length];
        match VarName::parse(inside.trim()) {
            Ok(name) => {
                let end = start + 4 + length;
                found.push(Placeholder {
                    range: start..end,
                    name,
                });
                from = end;
            }
            Err(_) => from = start + 2,
        }
    }
    found
}

pub fn is_only_a_placeholder(text: &str) -> bool {
    let text = text.trim();
    matches!(placeholders(text).as_slice(), [one] if one.range == (0..text.len()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(text: &str) -> Vec<(&str, String)> {
        let found = placeholders(text).into_iter();
        found
            .map(|one| (&text[one.range], one.name.to_string()))
            .collect()
    }

    #[test]
    fn every_name_between_braces_is_found() {
        let named = |pairs: &[(&'static str, &str)]| -> Vec<(&'static str, String)> {
            let pairs = pairs.iter();
            pairs
                .map(|(text, name)| (*text, (*name).to_owned()))
                .collect()
        };
        for (text, expected) in [
            ("", named(&[])),
            (
                "{{a}}/{{ b c }}",
                named(&[("{{a}}", "a"), ("{{ b c }}", "b c")]),
            ),
            ("{{{a}}}", named(&[("{{a}}", "a")])),
            ("{{}} {{a", named(&[])),
            ("{{ {{ชื่อ}} }}", named(&[("{{ชื่อ}}", "ชื่อ")])),
            ("{\"a\":{\"b\":{{n}}}}", named(&[("{{n}}", "n")])),
        ] {
            assert_eq!(found(text), expected, "{text}");
        }
    }

    #[test]
    fn a_text_around_a_name_is_more_than_the_name() {
        for text in ["{{a}}", " {{a}} "] {
            assert!(is_only_a_placeholder(text), "{text}");
        }
        for text in ["", "a", "{{a}}b", "{{a}}{{b}}", "Bearer {{a}}", "{{}}"] {
            assert!(!is_only_a_placeholder(text), "{text}");
        }
    }
}
