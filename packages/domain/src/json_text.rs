use std::ops::Range;

use crate::template::placeholders;

pub fn without_comments(text: &str) -> String {
    let mut names = placeholders(text).into_iter().peekable();
    let mut clean = String::with_capacity(text.len());
    let mut is_in_a_string = false;
    let mut at = 0;
    while let Some(character) = text[at..].chars().next() {
        while names.next_if(|name| name.range.end <= at).is_some() {}
        if let Some(name) = names.next_if(|name| name.range.start == at) {
            clean.push_str(&text[name.range.clone()]);
            at = name.range.end;
            continue;
        }
        if !is_in_a_string && let Some(comment) = comment_at(text, at) {
            at = comment.end;
            continue;
        }
        match character {
            '"' => is_in_a_string = !is_in_a_string,
            '\\' if is_in_a_string => {
                clean.push(character);
                at += 1;
                let Some(escaped) = text[at..].chars().next() else {
                    break;
                };
                clean.push(escaped);
                at += escaped.len_utf8();
                continue;
            }
            _ => {}
        }
        clean.push(character);
        at += character.len_utf8();
    }
    clean
}

fn comment_at(text: &str, at: usize) -> Option<Range<usize>> {
    let rest = &text[at..];
    let length = if rest.starts_with("//") {
        rest.find(['\n', '\r']).unwrap_or(rest.len())
    } else {
        let inside = rest.strip_prefix("/*")?;
        inside.find("*/").map_or(rest.len(), |end| end + 4)
    };
    Some(at..at + length)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn comments_go_and_strings_stay() {
        for (text, clean) in [
            ("{\"a\": 1} // end", "{\"a\": 1} "),
            ("{ // a \"b\n\"c\": /* d */ 2 }", "{ \n\"c\":  2 }"),
            (r#"{"u":"http://a/*b*/"}"#, r#"{"u":"http://a/*b*/"}"#),
            (r#"{"q":"\"//","r":"\\"}//x"#, r#"{"q":"\"//","r":"\\"}"#),
            ("[1, /* open", "[1, "),
            ("{{a//b}} // {{c}}", "{{a//b}} "),
            ("{\"ก\": \"//ข\"} /*ค*/", "{\"ก\": \"//ข\"} "),
            ("\"\\", "\"\\"),
            ("/", "/"),
        ] {
            assert_eq!(without_comments(text), clean, "{text}");
        }
    }
}
