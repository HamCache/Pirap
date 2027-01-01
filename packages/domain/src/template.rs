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
    let mut closed = 0;
    while let Some(opened) = text[from..].find("{{") {
        let mut start = from + opened;
        while text[start + 2..].starts_with('{') {
            start += 1;
        }
        let inside = start + 2;
        if closed < inside {
            let Some(length) = text[inside..].find("}}") else {
                break;
            };
            closed = inside + length;
        }
        from = inside;
        let inside = &text[inside..closed];
        if inside.contains('{') {
            continue;
        }
        if let Ok(name) = VarName::parse(inside.trim()) {
            from = closed + 2;
            found.push(Placeholder {
                range: start..from,
                name,
            });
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

    fn named(pairs: &[(&'static str, &str)]) -> Vec<(&'static str, String)> {
        let pairs = pairs.iter();
        pairs
            .map(|(text, name)| (*text, (*name).to_owned()))
            .collect()
    }

    #[test]
    fn every_name_between_braces_is_found() {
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

    #[test]
    fn very_many_open_names_are_read_in_one_pass() {
        let took = [100, 1024].map(|kilobytes| {
            let text = "{{a ".repeat(kilobytes * 256) + "}}";
            let started = std::time::Instant::now();
            assert_eq!(found(&text), named(&[("{{a }}", "a")]));
            started.elapsed()
        });
        let is_fast = took[1] < std::time::Duration::from_secs(1);
        assert!(is_fast, "100 KB and 1 MB took {took:?}");
    }
}
