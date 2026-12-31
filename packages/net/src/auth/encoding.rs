use std::fmt::Write;

use openssl::base64::{decode_block, encode_block};

pub fn hex(bytes: &[u8]) -> String {
    let mut text = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        let _ = write!(text, "{byte:02x}");
    }
    text
}

pub fn base64(bytes: &[u8]) -> String {
    encode_block(bytes)
}

pub fn base64_url(bytes: &[u8]) -> String {
    let text = encode_block(bytes).replace('+', "-").replace('/', "_");
    text.trim_end_matches('=').to_owned()
}

pub fn from_base64(text: &str) -> Option<Vec<u8>> {
    let mut plain: String = text
        .trim_end()
        .trim_end_matches('=')
        .chars()
        .filter(|letter| !letter.is_ascii_whitespace())
        .map(|letter| match letter {
            '-' => '+',
            '_' => '/',
            other => other,
        })
        .collect();
    let is_known = |letter: char| letter.is_ascii_alphanumeric() || matches!(letter, '+' | '/');
    if !plain.chars().all(is_known) {
        return None;
    }
    if plain.len() % 4 == 1 {
        return None;
    }
    while !plain.len().is_multiple_of(4) {
        plain.push('=');
    }
    decode_block(&plain).ok()
}

pub fn percent(text: &str) -> String {
    percent_except(text, "")
}

pub fn percent_except(text: &str, kept: &str) -> String {
    let mut encoded = String::with_capacity(text.len());
    for byte in text.bytes() {
        let letter = char::from(byte);
        if letter.is_ascii_alphanumeric() || "-._~".contains(letter) || kept.contains(letter) {
            encoded.push(letter);
        } else {
            let _ = write!(encoded, "%{byte:02X}");
        }
    }
    encoded
}

pub fn from_percent(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut plain = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        let digits = text.get(at + 1..at + 3);
        let is_hex = |digits: &&str| digits.bytes().all(|digit| digit.is_ascii_hexdigit());
        let code = digits
            .filter(is_hex)
            .and_then(|digits| u8::from_str_radix(digits, 16).ok());
        match code {
            Some(byte) if bytes[at] == b'%' => {
                plain.push(byte);
                at += 3;
            }
            _ => {
                plain.push(bytes[at]);
                at += 1;
            }
        }
    }
    String::from_utf8_lossy(&plain).into_owned()
}

pub fn form_pairs(text: &str) -> Vec<(String, String)> {
    let plain = |part: &str| from_percent(&part.replace('+', " "));
    text.split('&')
        .filter(|pair| !pair.is_empty())
        .map(|pair| pair.split_once('=').unwrap_or((pair, "")))
        .map(|(name, value)| (plain(name), plain(value)))
        .collect()
}

pub fn quoted(text: &str) -> String {
    format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\""))
}

pub fn single_spaces(text: &str) -> String {
    text.split_ascii_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_is_read_in_both_alphabets_with_or_without_padding() {
        for text in ["-_8", "+/8=", "-_8=", " +/\n8"] {
            assert_eq!(from_base64(text), Some(vec![0xfb, 0xff]), "{text}");
        }
        assert_eq!(from_base64(""), Some(Vec::new()));
        for text in ["a", "a*bc", "ab=c"] {
            assert_eq!(from_base64(text), None, "{text}");
        }
        assert_eq!(base64_url(&[0xfb, 0xff]), "-_8");
    }

    #[test]
    fn percent_encoding_reads_back_and_leaves_a_broken_code_alone() {
        let text = "a b/ส้ม~100%";
        assert_eq!(from_percent(&percent(text)), text);
        assert_eq!(from_percent("%4x%2"), "%4x%2");
        assert_eq!(from_percent("%+1é"), "%+1é");
        assert_eq!(
            form_pairs("a=1+2&b&c=%2B&&"),
            [("a", "1 2"), ("b", ""), ("c", "+")].map(|(n, v)| (n.to_owned(), v.to_owned()))
        );
    }
}
