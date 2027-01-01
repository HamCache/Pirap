use std::fmt::Write as _;
use std::ops::Range;

use crate::template::placeholders;

const HEX: &str = "0123456789ABCDEF";
const ESCAPED_IN_A_PARAM_NAME: &[u8] = b"&#+=";
const ESCAPED_IN_A_PARAM_VALUE: &[u8] = b"&#+";
const ESCAPED_IN_A_STEP: &[u8] = b"/?#";

fn with_escapes(text: &str, is_escaped: impl Fn(u8) -> bool) -> String {
    let mut escaped = String::with_capacity(text.len());
    for character in text.chars() {
        let mut bytes = [0; 4];
        let encoded = character.encode_utf8(&mut bytes);
        if encoded.bytes().any(&is_escaped) {
            for byte in encoded.bytes() {
                let _ = write!(escaped, "%{byte:02X}");
            }
        } else {
            escaped.push(character);
        }
    }
    escaped
}

pub fn form_encoded(text: &str) -> String {
    with_escapes(text, |byte| {
        !(byte.is_ascii_alphanumeric() || b"-._~".contains(&byte))
    })
}

pub fn form_decoded(text: &str) -> String {
    let with_spaces = text.replace('+', " ");
    String::from_utf8_lossy(&without_escapes(&with_spaces)).into_owned()
}

pub fn forms_of_an_encoded_text(text: &str) -> Vec<Vec<u8>> {
    if !text.contains('%') {
        return Vec::new();
    }
    let escaped = [
        ESCAPED_IN_A_PARAM_NAME,
        ESCAPED_IN_A_PARAM_VALUE,
        ESCAPED_IN_A_STEP,
    ];
    let as_written = escaped.map(|marks| with_escapes(text, |byte| marks.contains(&byte)));
    let as_written = as_written.map(String::into_bytes);
    as_written
        .into_iter()
        .chain([without_escapes(text)])
        .collect()
}

fn without_escapes(text: &str) -> Vec<u8> {
    let digit = |byte: Option<&u8>| {
        let upper = char::from(*byte?).to_ascii_uppercase();
        u8::try_from(HEX.find(upper)?).ok()
    };
    let bytes = text.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while let Some(byte) = bytes.get(at) {
        let pair = (*byte == b'%').then(|| {
            let (high, low) = (digit(bytes.get(at + 1))?, digit(bytes.get(at + 2))?);
            Some(high << 4 | low)
        });
        if let Some(byte) = pair.flatten() {
            decoded.push(byte);
            at += 3;
        } else {
            decoded.push(*byte);
            at += 1;
        }
    }
    decoded
}

pub fn pairs_in(query: &str) -> Vec<(String, String)> {
    let pairs = query.split('&').filter(|pair| !pair.is_empty());
    pairs
        .map(|pair| {
            let (name, value) = pair.split_once('=').unwrap_or((pair, ""));
            (form_decoded(name), form_decoded(value))
        })
        .collect()
}

pub fn with_scheme(url: &str) -> String {
    let url = url.trim();
    let start = url.split(['/', '?', '#']).next().unwrap_or_default();
    let has_one = start.ends_with(':') && url[start.len()..].starts_with("//");
    if has_one || url.is_empty() {
        url.to_owned()
    } else {
        format!("http://{url}")
    }
}

pub fn with_params(url: &str, params: &[(String, String)], encodes: bool) -> String {
    let (before, fragment) = match url.find('#') {
        Some(at) => url.split_at(at),
        None => (url, ""),
    };
    let mut whole = before.to_owned();
    for (name, value) in params {
        let is_first = !whole.contains('?');
        let is_open = whole.ends_with(['?', '&']);
        if is_first {
            whole.push('?');
        } else if !is_open {
            whole.push('&');
        }
        if encodes {
            whole += &with_escapes(name, |byte| ESCAPED_IN_A_PARAM_NAME.contains(&byte));
            whole.push('=');
            whole += &with_escapes(value, |byte| ESCAPED_IN_A_PARAM_VALUE.contains(&byte));
        } else {
            whole += &format!("{name}={value}");
        }
    }
    whole + fragment
}

pub fn cut_by_the_fragment<'a>(url: &str, value: &'a str) -> Option<(&'a str, &'a str)> {
    let cut = value.find('#').filter(|cut| *cut > 0)?;
    let start = url.find('#')?.checked_sub(cut)?;
    let is_there = url.get(start..)?.starts_with(value);
    is_there.then(|| value.split_at(cut))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UrlPart<'a> {
    Text(&'a str),
    PathVariable(&'a str),
}

pub fn parts_of(url: &str) -> Vec<UrlPart<'_>> {
    let names: Vec<Range<usize>> = placeholders(url).into_iter().map(|one| one.range).collect();
    let is_in_a_name = |at: usize| names.iter().any(|name| name.contains(&at));
    let outside = |marks: &'static [char]| {
        let found = url.match_indices(marks).map(|(at, _)| at);
        found.filter(|at| !is_in_a_name(*at))
    };
    let end = outside(&['?', '#']).next().unwrap_or(url.len());
    let slashes: Vec<usize> = outside(&['/']).filter(|at| *at < end).collect();
    let mut parts = Vec::new();
    let mut done = 0;
    for (index, slash) in slashes.iter().enumerate() {
        let (from, to) = (slash + 1, slashes.get(index + 1).copied().unwrap_or(end));
        let name = url[from..to].strip_prefix(':');
        if let Some(name) = name.filter(|name| !name.is_empty() && !name.contains(['{', ':'])) {
            parts.push(UrlPart::Text(&url[done..from]));
            parts.push(UrlPart::PathVariable(name));
            done = to;
        }
    }
    parts.push(UrlPart::Text(&url[done..]));
    parts
}

pub fn path_value(text: &str, encodes: bool) -> String {
    if encodes {
        with_escapes(text, |byte| ESCAPED_IN_A_STEP.contains(&byte))
    } else {
        text.to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_form_text_comes_back_from_its_encoded_form() {
        for text in ["", "a b+c&d=e%/ก?", "%zz%4", "-._~"] {
            assert_eq!(form_decoded(&form_encoded(text)), text);
        }
        assert_eq!(form_encoded("a b&ก"), "a%20b%26%E0%B8%81");
        assert_eq!(form_decoded("a+b%2Bc%4"), "a b+c%4");
        let pairs = [("a", "1 2"), ("b", ""), ("c", "=")];
        let pairs = pairs.map(|(name, value)| (name.to_owned(), value.to_owned()));
        assert_eq!(pairs_in("a=1+2&&b&c=="), pairs);
    }

    #[test]
    fn a_url_without_a_scheme_goes_over_http() {
        for (typed, url) in [
            (
                "localhost:3000/a?b=c://d",
                "http://localhost:3000/a?b=c://d",
            ),
            (" https://a.test ", "https://a.test"),
            ("HTTP://a.test", "HTTP://a.test"),
            ("a.test//b", "http://a.test//b"),
            ("", ""),
        ] {
            assert_eq!(with_scheme(typed), url);
        }
    }

    #[test]
    fn params_go_after_the_query_and_before_the_fragment() {
        let params = [("a&=".to_owned(), "1=2+3#4&5 ก%2F".to_owned())];
        for (url, whole) in [
            (
                "http://a.test",
                "http://a.test?a%26%3D=1=2%2B3%234%265 ก%2F",
            ),
            (
                "http://a.test?",
                "http://a.test?a%26%3D=1=2%2B3%234%265 ก%2F",
            ),
            (
                "http://a.test?x#y?",
                "http://a.test?x&a%26%3D=1=2%2B3%234%265 ก%2F#y?",
            ),
        ] {
            assert_eq!(with_params(url, &params, true), whole);
        }
        assert_eq!(
            with_params("u?x=1", &params, false),
            "u?x=1&a&==1=2+3#4&5 ก%2F"
        );
        assert_eq!(with_params("u#f", &[], true), "u#f");
    }

    #[test]
    fn a_value_is_cut_only_where_its_hash_starts_the_fragment() {
        let cut = |url: &str, value| cut_by_the_fragment(url, value);
        let url = "http://a.test/ab#c#d";
        assert_eq!(cut(url, "ab#c"), Some(("ab", "#c")));
        assert_eq!(cut(url, "b#c#d"), Some(("b", "#c#d")));
        for value in [
            "ab#x",
            "#c",
            "c#d",
            "ab",
            "",
            "far-too-long-http://a.test/ab#c",
        ] {
            assert_eq!(cut(url, value), None, "{value}");
        }
        assert_eq!(cut("http://a.test/ab%23c", "ab#c"), None);
        assert_eq!(cut("ก#c", "x#c"), None);
    }

    #[test]
    fn a_whole_step_that_starts_with_a_colon_is_a_path_variable() {
        let shown = |url: &str| {
            let parts = parts_of(url).into_iter().map(|part| match part {
                UrlPart::Text(text) => text.to_owned(),
                UrlPart::PathVariable(name) => format!("<{name}>"),
            });
            parts.collect::<String>()
        };
        for (url, parts) in [
            (
                "{{base}}/orders/:id/:line?x=/:no#/:no",
                "{{base}}/orders/<id>/<line>?x=/:no#/:no",
            ),
            ("http://a.test:80/:id", "http://a.test:80/<id>"),
            (
                "http://a.test/things:batch/:/{{a/:b}}",
                "http://a.test/things:batch/:/{{a/:b}}",
            ),
            ("a/:{{x}}", "a/:{{x}}"),
            ("", ""),
        ] {
            assert_eq!(shown(url), parts);
        }
        assert_eq!(path_value("a/b?c#d e%2F", true), "a%2Fb%3Fc%23d e%2F");
        assert_eq!(path_value("a/b", false), "a/b");
    }
}
